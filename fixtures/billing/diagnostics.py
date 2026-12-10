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

import shutil
import tempfile

with tempfile.TemporaryDirectory(prefix="dune-native-domains-") as temp:
    workspace = Path(temp) / "workspace"
    shutil.copytree(root, workspace, ignore=shutil.ignore_patterns("target", ".dune", ".agents", "AGENTS.md"))
    shutil.copytree(workspace / "app", workspace / "second")
    second = workspace / "second/Cargo.toml"
    second.write_text(second.read_text().replace('name = "billing-app"', 'name = "second-app"', 1))
    manifest = workspace / "Cargo.toml"
    original_workspace = manifest.read_text().replace('"reporting"]', '"reporting", "second"]')
    manifest.write_text(original_workspace + '\n[workspace.metadata.dune.domains]\nfirst = ["app", "billing", "billing-api", "reporting"]\nsecond = ["second", "billing", "billing-api", "reporting"]\n')
    subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=workspace, check=True, capture_output=True)
    def in_workspace(*args, expected=0):
        result = subprocess.run([str(binary), *args], cwd=workspace, capture_output=True, text=True)
        assert result.returncode == expected, (args, result.returncode, result.stdout, result.stderr)
        return json.loads(result.stdout)
    report = in_workspace("architecture")
    assert report["total_violations"] == 0 and not report["blockers"], report
    resources = in_workspace("inventory", "table:receipts")["owners"]
    assert {(owner["domain"], owner["package"]) for owner in resources} == {("first", "billing-app"), ("second", "second-app")}, resources
    context = in_workspace("feature:context", "second/src/features/receipts")
    assert context["package"] == "second-app" and context["domains"] == ["second"], context
    reporting = workspace / "reporting/src/lib.rs"
    source = workspace / "app/src/features/receipts/api.rs"
    original_source = source.read_text()
    source.write_text(original_source + "\nfn forbidden_boundary() { let _ = reporting::features::reports::private::probe; }\n")
    reports_mod = workspace / "reporting/src/features/reports/mod.rs"
    reports_mod.write_text(reports_mod.read_text() + "\npub mod private;\n")
    (reports_mod.parent / "private.rs").write_text("pub fn probe() {}\n")
    reporting.write_text(reporting.read_text().replace("mod features;", "pub mod features;"))
    features_mod = workspace / "reporting/src/features/mod.rs"
    features_mod.write_text(features_mod.read_text().replace("pub(crate) mod reports;", "pub mod reports;").replace("pub(super) mod reports;", "pub mod reports;"))
    source.write_text(source.read_text().replace("fn forbidden_boundary", "pub fn forbidden_boundary"))
    denied = in_workspace("architecture", expected=1)
    assert any(f["rule"] == "module-boundary" and f["classification"] == "violation" for f in denied["findings"]), denied
    source.write_text(original_source)
    manifest.write_text(original_workspace + '\n[workspace.metadata.dune.domains]\nfirst = ["app", "second", "billing", "billing-api", "reporting"]\n')
    duplicate = in_workspace("architecture", expected=2)
    assert any("resource-owner:" in row["message"] for row in duplicate["blockers"]), duplicate
