import json
import sys

from ba_dashboard import _alerts, _hour_findings
from tests.test_idle_week import EMPTY_SUPPLY, MONDAY, TUESDAY, WAGES, WEDNESDAY, business, gym


def fixture(kind: str = "") -> dict:
    grid = (gym([MONDAY, TUESDAY], boards=4, on={MONDAY: 2, TUESDAY: 4}) if kind == "mixed"
            else gym([MONDAY, TUESDAY, WEDNESDAY], boards=4,
                     on={MONDAY: 2, TUESDAY: 3, WEDNESDAY: 4}) if kind == "many"
            else gym([MONDAY, TUESDAY, WEDNESDAY]))
    findings = _hour_findings([grid], [business()], WAGES)
    result = _alerts([business()], EMPTY_SUPPLY, [], [], [], findings, [], 20, 0.0)
    [row] = [a for a in result["lines"] + result["minor"]["rows"] if a["group"] == "idlestaff"]
    return {"grid": grid, "findings": findings, "row": row}


if __name__ == "__main__":
    sys.stdout.write(json.dumps(fixture(sys.argv[1] if len(sys.argv) > 1 else "")))
