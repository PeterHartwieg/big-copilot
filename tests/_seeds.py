import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def under_seeds(script, seeds=("0", "12345"), unset=()):
    env = {key: value for key, value in os.environ.items() if key not in unset}
    printed = []
    for seed in seeds:
        env["PYTHONHASHSEED"] = seed
        run = subprocess.run([sys.executable, "-c", script], cwd=ROOT, env=env,
                             capture_output=True, text=True)
        if run.returncode:
            raise AssertionError(f"PYTHONHASHSEED={seed} failed:\n{run.stderr}")
        printed.append(run.stdout)
    return printed
