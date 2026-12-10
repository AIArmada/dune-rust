import json
from pathlib import Path
import sys

registry = json.loads((Path(__file__).resolve().parents[1] / "resources/rules.json").read_text())
mode = sys.argv[1]
if mode not in {"core", "postgres"}:
    raise SystemExit("expected core or postgres")
inventory = {line.removesuffix(": test") for line in sys.stdin.read().splitlines() if line.endswith(": test")}
expected = set()
for rule in registry["rules"]:
    for reference in rule["fixtures"]:
        if reference.startswith("fixtures/postgres/tests/ownership.rs:"):
            if mode == "postgres":
                expected.add(reference.rsplit(":", 1)[1])
        elif reference.startswith("fixtures/"):
            raise SystemExit(f"unrecognized fixture suite: {reference}")
        elif mode == "core":
            expected.add(reference)
missing = sorted(expected - inventory)
if not expected or missing:
    raise SystemExit(f"{mode}: missing rule evidence: {missing}")
print(f"{mode}: verified {len(expected)} rule fixture identities against native libtest inventory")
