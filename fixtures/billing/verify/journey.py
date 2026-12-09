from pathlib import Path
import json
import subprocess
import sys

stage, name = sys.argv[1:]
state = Path("target") / f"journey-{name}"
evidence = Path("verify/evidence") / name / "result.json"
if stage == "launch":
    state.mkdir(parents=True, exist_ok=False)
elif stage == "doctor":
    assert state.is_dir()
elif stage == "drive":
    result = subprocess.run(["cargo", "run", "--locked", "-p", "billing-app", "--", "route:list", "--json"], check=True, capture_output=True, text=True)
    routes = json.loads(result.stdout)
    assert any("invoice" in str(route) for route in routes)
    (state / "result.json").write_text(json.dumps(routes))
elif stage == "fail":
    raise SystemExit(7)
elif stage == "evidence":
    evidence.parent.mkdir(parents=True, exist_ok=True)
    evidence.write_bytes((state / "result.json").read_bytes())
elif stage == "cleanup":
    if (state / "result.json").exists():
        (state / "result.json").unlink()
    state.rmdir()
    (Path("target") / f"journey-{name}-cleaned").write_text("cleaned")
else:
    raise SystemExit("unknown stage")
