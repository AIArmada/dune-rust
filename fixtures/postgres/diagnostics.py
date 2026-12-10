import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve(strict=True)
root = Path(__file__).resolve().parent
manifest = root / "Cargo.toml"
actions = root / "src/features/billing/actions.rs"
lib = root / "src/lib.rs"
original_manifest = manifest.read_text()
original_actions = actions.read_text()
original_lib = lib.read_text()
skill = root / ".agents/skills/dune-development/SKILL.md"
original_skill = None

def invoke(*args, expected=0, env=None):
    result = subprocess.run([str(binary), *args], cwd=root, env=env, capture_output=True, text=True)
    assert result.returncode == expected, (args, result.returncode, result.stdout, result.stderr)
    report = json.loads(result.stdout)
    assert report["schema"] == 1
    assert report["selected_findings"] == len(report["findings"])
    return report

def ownership(resource, relationship, resolution, report):
    findings = [f for f in report["findings"] if f["rule"] == "write-owner" and any(r["resource"] == resource for r in f["resources"])]
    assert len(findings) == 1, findings
    finding = findings[0]
    row = finding["resources"][0]
    assert row["relationship"] == relationship, finding
    assert finding["resolution"] == resolution, finding
    assert finding["auto_fixable"] is False and finding["forbidden"] and finding["verify"], finding
    return finding

try:
    subprocess.run([str(binary), "install"], cwd=root, check=True)
    clean = invoke("diagnose", "--json")
    assert clean["status"] == "clean" and {"catalog", "architecture", "doctor", "clippy"} <= set(clean["checks"]), clean
    actions.write_text(original_actions.replace("INSERT INTO invoices (cents)", "INSERT INTO accounts (cents)"))
    foreign = invoke("diagnose", "--architecture-only", "--rule=write-owner", "--feature=billing", expected=1)
    finding = ownership("table:accounts", "foreign_feature", "delegate_via_public_api", foreign)
    assert finding["feature"] == "dune-postgres-fixture::billing"
    assert finding["manifest"] == "Cargo.toml"
    assert finding["file"] == "src/features/billing/actions.rs"
    assert finding["resources"][0]["owner"]["feature"] == "accounts"
    assert finding["resources"][0]["owner"]["manifest"] == "Cargo.toml"
    explained = invoke("explain", finding["id"], "--architecture-only", expected=1)
    assert explained["findings"] == [finding], explained
    filtered = invoke("diagnose", "--architecture-only", "--rule=does-not-exist", expected=1)
    assert filtered["total_findings"] > 0 and filtered["selected_findings"] == 0
    actions.write_text(original_actions.replace("INSERT INTO invoices (cents)", "INSERT INTO unowned (cents)"))
    unknown = invoke("diagnose", "--architecture-only", expected=1)
    finding = ownership("table:unowned", "unresolved", "ownership_proof_required", unknown)
    assert finding["resources"][0]["owner"] is None
    actions.write_text(original_actions)
    manifest.write_text(original_manifest.replace(', "src/features/billing/actions.rs#remove"', ""))
    same = invoke("diagnose", "--architecture-only", expected=1)
    finding = ownership("table:invoices", "same_feature", "use_declared_writer", same)
    assert finding["resources"][0]["owner"]["writers"]
    manifest.write_text(original_manifest)
    keys = root / "src/features/billing/keys.rs"
    original_keys = keys.read_text()
    try:
        keys.write_text(original_keys.replace('Ok("billing-local")', 'Ok("foreign")'))
        redis = invoke("diagnose", "--architecture-only", expected=1)
        finding = ownership("redis-prefix:foreign", "unresolved", "ownership_proof_required", redis)
        assert finding["resources"][0]["owner"] is None
    finally:
        keys.write_text(original_keys)
    lib.write_text(original_lib + '\npub async fn outside() -> laravel::Result<()> { laravel::db::table("invoices").delete().await?; Ok(()) }\n')
    outside = invoke("diagnose", "--architecture-only", expected=1)
    finding = ownership("table:invoices", "outside_feature", "delegate_via_public_api", outside)
    assert finding["feature"] is None
    lib.write_text(original_lib)
    stale = invoke("explain", finding["id"], "--architecture-only", expected=2)
    assert stale["selected_findings"] == 0 and stale["explanation"]
    manifest.write_text(original_manifest.replace('owns = ["table:accounts"]', 'owns = ["table:invoices"]'))
    blocked = invoke("diagnose", "--architecture-only", expected=2)
    assert blocked["status"] == "blocked" and any(b["check"] == "catalog" for b in blocked["blockers"])
    assert not blocked["findings"] and "architecture" not in blocked["checks"]
    manifest.write_text(original_manifest)
    original_skill = skill.read_text()
    skill.write_text(original_skill + "\nmanual drift\n")
    drift = invoke("diagnose", expected=2)
    assert drift["status"] == "blocked" and "clippy" not in drift["checks"] and any(b["check"] == "doctor" for b in drift["blockers"])
    skill.write_text(original_skill)
    lib.write_text(original_lib + '\npub fn invalid_native_type() -> u32 { "wrong" }\n')
    compiler = invoke("diagnose", expected=1)
    errors = [f for f in compiler["findings"] if f["engine"] == "clippy"]
    assert errors and any(f["rule"] == "E0308" and f["line"] > 0 and f["file"] == "src/lib.rs" and f["correct_example"] and f["incorrect_example"] for f in errors), compiler
    lib.write_text(original_lib)
    real_cargo = shutil.which("cargo")
    assert real_cargo
    with tempfile.TemporaryDirectory(prefix="dune-cargo-report-") as temporary:
        wrapper = Path(temporary) / "cargo"
        wrapper.write_text("#!/bin/sh\nif [ \"$1\" = clippy ]; then printf '%s\\n' 'invalid report'; printf '%s\\n' 'simulated cargo crash' >&2; exit 42; fi\nexec " + "'" + real_cargo.replace("'", "'\\''") + "'" + ' "$@"\n')
        wrapper.chmod(0o755)
        env = dict(os.environ, PATH=temporary + os.pathsep + os.environ["PATH"])
        abnormal = invoke("diagnose", expected=2, env=env)
        assert abnormal["status"] == "blocked" and "clippy" not in abnormal["checks"]
        assert any("42" in b["message"] and "simulated cargo crash" in b["message"] for b in abnormal["blockers"]), abnormal
    metadata = json.loads(subprocess.check_output([real_cargo, "metadata", "--locked", "--all-features", "--format-version", "1"], cwd=root))
    package = metadata["workspace_members"][0]
    artifact = {"reason": "compiler-artifact", "package_id": package, "target": {"name": "app", "kind": ["lib"]}, "filenames": []}
    finished = {"reason": "build-finished", "success": True}
    def cargo_stream(records):
        return ("\n".join(json.dumps(record) for record in records) + "\n").encode()
    with tempfile.TemporaryDirectory(prefix="dune-cargo-protocol-") as temporary:
        wrapper = Path(temporary) / "cargo"
        report_file = Path(temporary) / "report"
        wrapper.write_text("#!/bin/sh\nif [ \"$1\" = clippy ]; then cat \"$DUNE_TEST_REPORT\"; exit \"$DUNE_TEST_EXIT\"; fi\nexec " + "'" + real_cargo.replace("'", "'\\''") + "'" + ' "$@"\n')
        wrapper.chmod(0o755)
        env = dict(os.environ, PATH=temporary + os.pathsep + os.environ["PATH"], DUNE_TEST_REPORT=str(report_file), DUNE_TEST_EXIT="0")
        report_file.write_bytes(cargo_stream([artifact, finished]))
        assert invoke("diagnose", env=env)["status"] == "clean"
        error_record = {"reason": "compiler-message", "package_id": package, "message": {"level": "error", "message": "fixture error", "code": {"code": "E0308"}, "spans": [{"is_primary": True, "file_name": "src/lib.rs", "line_start": 1}]}}
        external = json.loads(json.dumps(error_record))
        external["message"]["spans"][0]["file_name"] = str(Path(temporary) / "generated.rs")
        report_file.write_bytes(cargo_stream([external, {"reason": "build-finished", "success": False}]))
        external_report = invoke("diagnose", expected=1, env=dict(env, DUNE_TEST_EXIT="101"))
        external_finding = external_report["findings"][0]
        assert external_finding["file"] == str(Path(temporary) / "generated.rs") and external_finding["line"] == 1
        invalid_span = json.loads(json.dumps(error_record))
        invalid_span["message"]["spans"].append({"is_primary": False, "file_name": "src/lib.rs", "line_start": 0})
        missing_code = json.loads(json.dumps(error_record))
        del missing_code["message"]["code"]
        for data in [b"invalid JSON\n", b"\xff\n", cargo_stream([artifact]), cargo_stream([artifact, finished, artifact]), cargo_stream([invalid_span, finished]), cargo_stream([missing_code, finished])]:
            report_file.write_bytes(data)
            result = invoke("diagnose", expected=2, env=env)
            assert result["status"] == "blocked" and "clippy" not in result["checks"], result
    assert invoke("diagnose")["status"] == "clean"
    with tempfile.TemporaryDirectory(prefix="dune-map-") as temporary:
        verify = root / "verify"
        verify.mkdir()
        maps = verify / "feature-map"
        try:
            maps.symlink_to(temporary, target_is_directory=True)
            blocked_map = invoke("diagnose", "--architecture-only", expected=2)
            assert blocked_map["status"] == "blocked" and "feature-map" not in blocked_map["checks"]
            assert any(b["check"] == "feature-map" for b in blocked_map["blockers"])
            maps.unlink()
            maps.mkdir()
            document = maps / "billing.md"
            document.write_text("# Billing")
            invalid_map = invoke("diagnose", "--architecture-only", expected=1)
            assert invalid_map["status"] == "violations" and "feature-map" in invalid_map["checks"]
            assert any(f["rule"] == "feature-map" for f in invalid_map["findings"])
            later = maps / "zzz.md"
            later.symlink_to(document)
            blocked_after_content = invoke("diagnose", "--architecture-only", expected=2)
            assert "feature-map" not in blocked_after_content["checks"]
            assert any(b["check"] == "feature-map" for b in blocked_after_content["blockers"])
            later.unlink()
            later.write_text("# Invalid second map")
            multiple = invoke("diagnose", "--architecture-only", expected=1)
            assert len([f for f in multiple["findings"] if f["rule"] == "feature-map"]) == 2, multiple
            later.unlink()
            document.write_text("# Billing\n## Sub-features\nIssue invoice\n## How to get to it (user POV)\nOpen billing\n## Driving it with Browser\nPreconditions:\nStart app\n## Gotchas\nUse a test account\n")
            assert "feature-map" in invoke("diagnose", "--architecture-only")["checks"]
        finally:
            if maps.is_symlink():
                maps.unlink()
            shutil.rmtree(verify)
    missing = invoke("diagnose", "--manifest-path", "missing.toml", expected=2)
    assert missing["status"] == "blocked" and missing["blockers"][0]["check"] == "catalog"
finally:
    if original_skill is not None:
        skill.write_text(original_skill)
    manifest.write_text(original_manifest)
    actions.write_text(original_actions)
    lib.write_text(original_lib)
