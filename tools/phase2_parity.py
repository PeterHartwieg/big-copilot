from __future__ import annotations

import argparse
import json
import multiprocessing
import os
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ProcessPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TESTS = os.path.join(ROOT, "tests")
sys.path[:0] = [ROOT, TESTS]

import ba_dashboard
import test_payload_snapshot as snapshot
from ba_save import Names, load_save
from check_saves import find_saves

_WORKER_LOCALE: dict[str, str] = {}
_WORKER_BINARY = ""
_WORKER_DATA_DIR = ""
_WORKER_PROC: subprocess.Popen | None = None


def _init_worker(locale: dict[str, str], binary: str, data_dir: str) -> None:
    global _WORKER_LOCALE, _WORKER_BINARY, _WORKER_DATA_DIR, _WORKER_PROC
    _WORKER_LOCALE = locale
    _WORKER_BINARY = binary
    _WORKER_DATA_DIR = data_dir
    _WORKER_PROC = subprocess.Popen(
        [binary, "--phase2-batch", "--data-dir", data_dir],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )


def _rust_call(request: dict) -> dict:
    assert _WORKER_PROC is not None and _WORKER_PROC.stdin and _WORKER_PROC.stdout
    _WORKER_PROC.stdin.write(json.dumps(request) + "\n")
    _WORKER_PROC.stdin.flush()
    line = _WORKER_PROC.stdout.readline()
    if not line:
        err = _WORKER_PROC.stderr.read() if _WORKER_PROC.stderr else ""
        raise RuntimeError(f"ba-cli exited unexpectedly: {err}")
    return json.loads(line)


def _compare_one(args: tuple[str, str | None, str | None, str | None]) -> dict:
    path, locale_path, history_path, facts_path = args
    t0 = time.perf_counter()
    py_err = None
    py_text = None
    try:
        locale = dict(_WORKER_LOCALE)
        if locale_path:
            with open(locale_path, encoding="utf-8") as fh:
                locale = json.load(fh)
        save = load_save(path, facts_path=facts_path) if facts_path else load_save(path)
        payload = ba_dashboard.safe_extract(save, Names(locale), history_path)
        payload = json.loads(json.dumps(payload, ensure_ascii=False))
        py_text = snapshot.dump(payload)
    except Exception as exc:
        py_err = f"{type(exc).__name__}: {exc}"
    py_s = time.perf_counter() - t0

    t1 = time.perf_counter()
    resp = _rust_call({
        "path": path,
        "localePath": locale_path,
        "factsPath": facts_path,
        "historyPath": history_path,
    })
    rs_s = time.perf_counter() - t1

    if py_err is not None:
        if resp.get("ok"):
            return {"path": path, "ok": False, "detail": f"py failed ({py_err}) but rust succeeded", "pyS": py_s, "rsS": rs_s}
        return {"path": path, "ok": True, "bothErr": True, "pyS": py_s, "rsS": rs_s}

    if not resp.get("ok"):
        return {"path": path, "ok": False, "detail": f"rust failed: {resp.get('error')}", "pyS": py_s, "rsS": rs_s}

    rs_text = snapshot.dump(resp["payload"])
    if py_text != rs_text:
        return {"path": path, "ok": False, "detail": snapshot.diff(py_text, rs_text), "pyS": py_s, "rsS": rs_s}
    return {"path": path, "ok": True, "pyS": py_s, "rsS": rs_s}


def _run_snapshots(binary: str, data_dir: str) -> list[dict]:
    from tests import es3_fixture, save_fixtures

    results = []
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, snapshot.SAVE_NAME)
        locale_empty = os.path.join(tmp, "empty.json")
        with open(locale_empty, "w", encoding="utf-8") as fh:
            json.dump({}, fh)
        es3_fixture.write_link_save(path)
        py_expected = snapshot.read("link")
        proc = subprocess.run(
            [binary, "--extract", path, "--data-dir", data_dir, "--locale", locale_empty],
            capture_output=True, text=True, check=False,
        )
        if proc.returncode != 0:
            results.append({"case": "link", "ok": False, "detail": proc.stderr.strip()})
        else:
            rs_text = snapshot.dump(json.loads(proc.stdout))
            ok = rs_text == py_expected
            results.append({"case": "link", "ok": ok, "detail": "" if ok else snapshot.diff(py_expected, rs_text)})

        locale_data = os.path.join(tmp, "data_names.json")
        with open(locale_data, "w", encoding="utf-8") as fh:
            json.dump(save_fixtures.data_names(), fh)
        history = os.path.join(tmp, "history.json")
        for day, case in ((save_fixtures.DAY, "data_day40"),
                          (save_fixtures.DAY + 7, "data_day47_history")):
            save_fixtures.write_data_save(path, day)
            py_expected = snapshot.read(case)
            proc = subprocess.run(
                [binary, "--extract", path, "--data-dir", data_dir,
                 "--locale", locale_data, "--history", history],
                capture_output=True, text=True, check=False,
            )
            if proc.returncode != 0:
                results.append({"case": case, "ok": False, "detail": proc.stderr.strip()})
            else:
                rs_text = snapshot.dump(json.loads(proc.stdout))
                ok = rs_text == py_expected
                results.append({"case": case, "ok": ok, "detail": "" if ok else snapshot.diff(py_expected, rs_text)})
    return results


def _run_field_removals(binary: str, data_dir: str) -> tuple[int, list[dict]]:
    import copy
    from tests import es3_fixture, save_fixtures

    base = save_fixtures.data_company()
    names = save_fixtures.data_names()

    def fields_of(obj):
        if isinstance(obj, es3_fixture.Instance):
            return obj.fields
        if isinstance(obj, es3_fixture.Shared):
            return fields_of(obj.value)
        if isinstance(obj, dict):
            return obj
        return None

    def collect_paths(obj, prefix=(), seen=None, out=None):
        if seen is None:
            seen = set()
        if out is None:
            out = []
        if id(obj) in seen:
            return out
        seen.add(id(obj))
        d = fields_of(obj)
        if d is not None:
            for k, v in d.items():
                out.append((prefix, k))
                collect_paths(v, prefix + (k,), seen, out)
        elif isinstance(obj, list):
            for idx, item in enumerate(obj):
                if fields_of(item) is not None:
                    collect_paths(item, prefix + (idx,), seen, out)
        return out

    seen_shapes = set()
    dedup = []
    for prefix, key in collect_paths(base):
        shape = tuple("*" if isinstance(p, int) else p for p in prefix) + (key,)
        if shape not in seen_shapes:
            seen_shapes.add(shape)
            dedup.append((prefix, key, ".".join(str(x) for x in shape)))

    mismatches = []
    with tempfile.TemporaryDirectory() as tmp:
        loc_path = os.path.join(tmp, "names.json")
        with open(loc_path, "w", encoding="utf-8") as fh:
            json.dump(names, fh)
        proc = subprocess.Popen(
            [binary, "--phase2-batch", "--data-dir", data_dir],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        assert proc.stdin is not None and proc.stdout is not None
        try:
            for i, (prefix, key, label) in enumerate(dedup):
                doc = copy.deepcopy(base)
                cur = doc
                for p in prefix:
                    d = fields_of(cur)
                    cur = d[p] if d is not None else cur[p]
                del fields_of(cur)[key]
                hsg = os.path.join(tmp, f"f{i}.hsg")
                with open(hsg, "wb") as fh:
                    fh.write(es3_fixture.encode(doc))
                py_err = None
                try:
                    ba_dashboard.safe_extract(load_save(hsg), Names(dict(names)), None)
                except Exception as exc:
                    py_err = f"{type(exc).__name__}: {exc}"
                proc.stdin.write(json.dumps({
                    "path": hsg,
                    "localePath": loc_path,
                    "factsPath": None,
                    "historyPath": None,
                }) + "\n")
                proc.stdin.flush()
                line = proc.stdout.readline()
                if not line:
                    err = proc.stderr.read() if proc.stderr else ""
                    raise RuntimeError(f"ba-cli exited unexpectedly: {err}")
                rs = json.loads(line)
                if py_err is not None and rs.get("ok"):
                    mismatches.append({"field": label, "detail": f"python rejected ({py_err}) but rust accepted"})
                elif py_err is None and not rs.get("ok"):
                    mismatches.append({"field": label, "detail": f"python accepted but rust rejected ({rs.get('error')})"})
            extra_cases = [
                ("Loans=[None]", lambda d: d.__setitem__("Loans", [None])),
                ("BuildingRegistrations=[None]", lambda d: d.__setitem__("BuildingRegistrations", [None])),
                ("financialSummaries=[{}]", lambda d: d.__setitem__("financialSummaries", [{}])),
                ("Minute=NaN", lambda d: d.__setitem__("Minute", float("nan"))),
                ("Hour=invalid", lambda d: d.__setitem__("Hour", "invalid")),
                ("inactive_market_event_no_type", lambda d: d.__setitem__("marketEvents", [{"stopped": True, "startDay": 1, "durationInDays": 5}])),
                ("active_float_market_event_no_type", lambda d: d.__setitem__("marketEvents", [{"stopped": False, "startDay": float(d["Day"]), "durationInDays": 5}])),
                ("invalid_string_market_event_timing", lambda d: d.__setitem__("marketEvents", [{"stopped": False, "startDay": "invalid", "durationInDays": 5}])),
            ]
            for j, (label, mutate) in enumerate(extra_cases):
                doc = es3_fixture.link_company()
                mutate(doc)
                hsg = os.path.join(tmp, f"e{j}.hsg")
                with open(hsg, "wb") as fh:
                    fh.write(es3_fixture.encode(doc))
                py_err = None
                try:
                    ba_dashboard.safe_extract(load_save(hsg), Names({}), None)
                except Exception as exc:
                    py_err = f"{type(exc).__name__}: {exc}"
                proc.stdin.write(json.dumps({
                    "path": hsg,
                    "localePath": None,
                    "factsPath": None,
                    "historyPath": None,
                }) + "\n")
                proc.stdin.flush()
                line = proc.stdout.readline()
                if not line:
                    err = proc.stderr.read() if proc.stderr else ""
                    raise RuntimeError(f"ba-cli exited unexpectedly: {err}")
                rs = json.loads(line)
                if py_err is not None and rs.get("ok"):
                    mismatches.append({"field": label, "detail": f"python rejected ({py_err}) but rust accepted"})
                elif py_err is None and not rs.get("ok"):
                    mismatches.append({"field": label, "detail": f"python accepted but rust rejected ({rs.get('error')})"})
        finally:
            proc.stdin.close()
            proc.wait()
    return len(dedup) + len(extra_cases), mismatches


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True)
    parser.add_argument("--data-dir", default=ROOT)
    parser.add_argument("--locale")
    parser.add_argument("--saves-root")
    parser.add_argument("--limit", type=int, default=0)
    parser.add_argument("--workers", type=int, default=6)
    parser.add_argument("--snapshots-only", action="store_true")
    parser.add_argument("--field-removals", action="store_true")
    args = parser.parse_args(argv)

    os.environ["PYTHONHASHSEED"] = "0"
    snap_results = _run_snapshots(args.binary, args.data_dir)
    failures = [r for r in snap_results if not r["ok"]]
    for r in snap_results:
        status = "OK" if r["ok"] else "DIFF"
        print(f"snapshot {r['case']}: {status}")
        if not r["ok"]:
            print(r["detail"])

    field_mismatches = []
    if args.field_removals:
        checked, field_mismatches = _run_field_removals(args.binary, args.data_dir)
        print(f"field-removals: checked={checked} mismatches={len(field_mismatches)}")
        for m in field_mismatches[:20]:
            print(f"  {m['field']}: {m['detail']}")

    if args.snapshots_only or not args.saves_root:
        return 1 if (failures or field_mismatches) else 0

    locale_path = args.locale
    if locale_path and os.path.isfile(locale_path):
        with open(locale_path, encoding="utf-8") as fh:
            locale = json.load(fh)
    else:
        _src, locale = ba_dashboard.game_text()
        locale_path = None

    saves = sorted(find_saves(args.saves_root))
    if args.limit > 0:
        if len(saves) > args.limit:
            step = len(saves) / args.limit
            saves = [saves[int(i * step)] for i in range(args.limit)]

    tasks = [(p, locale_path, None, None) for p in saves]
    py_cpu = 0.0
    rs_cpu = 0.0
    matched = 0
    both_errored = 0
    save_failures = []
    t_wall = time.perf_counter()
    with ProcessPoolExecutor(
        max_workers=args.workers,
        mp_context=multiprocessing.get_context("spawn"),
        initializer=_init_worker,
        initargs=(locale, args.binary, args.data_dir),
    ) as pool:
        for res in pool.map(_compare_one, tasks):
            py_cpu += res["pyS"]
            rs_cpu += res["rsS"]
            if not res["ok"]:
                save_failures.append(res)
                if len(save_failures) <= 20:
                    print(f"DIFF {res['path']}:\n{res['detail']}")
            elif res.get("bothErr"):
                both_errored += 1
            else:
                matched += 1

    wall = time.perf_counter() - t_wall
    summary = {
        "snapshots": len(snap_results),
        "snapshotFailures": len(failures),
        "fieldRemovalFailures": len(field_mismatches),
        "realSaves": len(saves),
        "matched": matched,
        "bothErrored": both_errored,
        "realSaveFailures": len(save_failures),
        "wallSeconds": round(wall, 2),
        "pythonCpuSeconds": round(py_cpu, 3),
        "rustCpuSeconds": round(rs_cpu, 3),
        "speedup": round(py_cpu / rs_cpu, 2) if rs_cpu > 0 else None,
    }
    print(json.dumps(summary, indent=2))
    return 1 if (failures or field_mismatches or save_failures) else 0


if __name__ == "__main__":
    sys.exit(main())
