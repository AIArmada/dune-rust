import json
from pathlib import Path
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
root = Path(__file__).resolve().parent
source = root / "billing/src/lib.rs"
original = source.read_text()

def invoke(*args, expected=0):
    result = subprocess.run([str(binary), *args], cwd=root, capture_output=True, text=True)
    assert result.returncode == expected, (args, result.returncode, result.stdout, result.stderr)
    return json.loads(result.stdout)

try:
    source.write_text(original + '\nfn invalid_native_type() -> u32 { "wrong" }\n')
    report = invoke("diagnose", "--json", "--feature=billing", expected=2)
    assert report["status"] == "blocked", report
    assert "architecture" not in report["checks"] and "clippy" in report["checks"], report
    assert any(b["check"] == "architecture" and "generated Cargo output" in b["message"] for b in report["blockers"]), report
    unfiltered = invoke("diagnose", "--json", expected=2)
    assert any(f["rule"] == "source-safety" and "generated Cargo output" in f["message"] for f in unfiltered["findings"]), unfiltered
    errors = [finding for finding in report["findings"] if finding["rule"] == "E0308"]
    assert errors, report
    finding = errors[0]
    assert finding["feature"] == "billing::billing", finding
    assert finding["manifest"] == "billing/Cargo.toml", finding
    assert finding["file"] == "billing/src/lib.rs", finding
    assert finding["correct_example"] and finding["incorrect_example"], finding
    explained = invoke("explain", finding["id"], expected=2)
    assert explained["findings"] == [finding], explained
finally:
    source.write_text(original)
assert invoke("diagnose")["status"] in {"clean","unknown"}
