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
    assert report["schema"] == 2
    assert report["selected_findings"] == len(report["findings"])
    return report

def ownership(resource, classification, report):
    findings = [f for f in report["findings"] if f.get("resource") == resource and f["classification"] == classification]
    assert findings, report
    finding = findings[0]
    assert finding["auto_fixable"] is False and finding["forbidden"] and finding["verify"], finding
    return finding

try:
    subprocess.run([str(binary), "install"], cwd=root, check=True)
    initial = invoke("diagnose", "--json")
    assert initial["status"] == "unknown" and initial["total_violations"] == 0 and initial["total_unknown"] > 0
    assert {"catalog", "architecture", "doctor", "clippy"} <= set(initial["checks"]), initial
    actions.write_text(original_actions.replace("INSERT INTO invoices (cents)", "INSERT INTO accounts (cents)"))
    foreign = invoke("diagnose", "--architecture-only", "--rule=write-owner", "--feature=billing", expected=1)
    finding = ownership("table:accounts", "violation", foreign)
    assert finding["feature"] == "dune-postgres-fixture::billing"
    assert finding["manifest"] == "Cargo.toml"
    assert finding["file"] == "src/features/billing/actions.rs"
    assert finding["resources"][0]["owner"]["feature"] == "accounts"
    assert finding["resources"][0]["owner"]["manifest"] == "Cargo.toml"
    explained = invoke("explain", finding["id"], "--architecture-only", expected=1)
    assert explained["findings"] == [finding], explained
    filtered = invoke("diagnose", "--architecture-only", "--rule=does-not-exist", expected=1)
    assert filtered["total_violations"] > 0 and filtered["selected_findings"] == 0
    actions.write_text(original_actions.replace("INSERT INTO invoices (cents)", "INSERT INTO unowned (cents)"))
    unknown = invoke("diagnose", "--architecture-only")
    finding = ownership("table:unowned", "unknown", unknown)
    assert finding["resources"][0]["owner"] is None
    assert unknown["status"] == "unknown" and unknown["total_violations"] == 0
    actions.write_text(original_actions + '''
async fn selected_connection_probe() -> laravel::Result<()> {
    db::connection("other")?.table("accounts").delete().await?;
    db::connection("other")?.query("DELETE FROM accounts").delete().await?;
    db::using_connection("other", async {
        db::table("invoices").delete().await?;
        Ok::<_, laravel::Error>(())
    }).await?;
    Ok(())
}
''')
    selected = invoke("architecture")
    candidates = [f for f in selected["findings"] if f.get("resource") in {"table:accounts", "table:invoices"} and f["classification"] == "unknown"]
    assert len(candidates) == 3 and len({(f["line"], f["column"]) for f in candidates}) == 3, selected
    assert all(f["domain"] is None and f["resources"][0]["owner"] is None for f in candidates), selected
    actions.write_text(original_actions)
    actions.write_text(original_actions + '\nasync fn foreign_redis() { laravel::redis::set("accounts:1", "value").await; }\n')
    manifest.write_text(original_manifest.replace('owns = ["table:accounts"]', 'owns = ["table:accounts", "redis-prefix:accounts"]'))
    redis = invoke("architecture", expected=1)
    finding = ownership("redis-prefix:accounts", "violation", redis)
    assert finding["resources"][0]["owner"]["feature"] == "accounts"
    actions.write_text(original_actions)
    manifest.write_text(original_manifest)
    lib.write_text(original_lib + '\npub async fn outside() -> laravel::Result<()> { laravel::db::table("invoices").delete().await?; Ok(()) }\n')
    outside = invoke("diagnose", "--architecture-only", expected=1)
    finding = ownership("table:invoices", "violation", outside)
    assert finding["feature"] is None
    lib.write_text(original_lib)
    stale = invoke("explain", finding["id"], "--architecture-only", expected=2)
    assert stale["selected_findings"] == 0 and stale["explanation"]
    lib.write_text(original_lib + '\nuse crate::features::billing::actions::issue;\n')
    outside_boundary = invoke("diagnose", "--architecture-only", expected=1)
    assert any(f["rule"] == "module-boundary" and f["file"] == "src/lib.rs" and f["resources"] == [] for f in outside_boundary["findings"]), outside_boundary
    lib.write_text(original_lib)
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
        assert invoke("diagnose", env=env)["status"] == "unknown"
        error_record = {"reason": "compiler-message", "package_id": package, "message": {"level": "error", "message": "fixture error", "code": {"code": "E0308"}, "spans": [{"is_primary": True, "file_name": "src/lib.rs", "line_start": 1}]}}
        error_record["target"] = {"name": "app", "kind": ["lib"]}
        second_target = json.loads(json.dumps(error_record))
        second_target["target"] = {"name": "other", "kind": ["bin"]}
        second_span = json.loads(json.dumps(error_record))
        second_span["message"]["spans"][0]["column_start"] = 8
        report_file.write_bytes(cargo_stream([error_record, second_target, error_record, second_span, {"reason": "build-finished", "success": False}]))
        distinct = invoke("diagnose", expected=1, env=dict(env, DUNE_TEST_EXIT="101"))
        compiler_rows = [f for f in distinct["findings"] if f["engine"] == "clippy"]
        assert len(compiler_rows) == 3 and len({f["id"] for f in compiler_rows}) == 3, distinct
        assert {f["native"]["target"]["name"] for f in compiler_rows} == {"app", "other"}
        absolute = json.loads(json.dumps(error_record))
        absolute["target"]["src_path"] = str(root / "src/lib.rs")
        absolute["message"]["spans"][0]["file_name"] = str(root / "src/lib.rs")
        absolute["message"]["spans"][0]["expansion"] = {"span": {"file_name": str(root / "src/features/billing/actions.rs")}}
        absolute["message"]["children"] = [{"spans": [{"file_name": str(root / "src/lib.rs")}]}]
        report_file.write_bytes(cargo_stream([absolute, {"reason": "build-finished", "success": False}]))
        normalized = invoke("diagnose", expected=1, env=dict(env, DUNE_TEST_EXIT="101"))
        native = next(f["native"] for f in normalized["findings"] if f["engine"] == "clippy")
        assert native["target"]["src_path"] == "src/lib.rs", native
        assert native["message"]["spans"][0]["file_name"] == "src/lib.rs", native
        assert native["message"]["spans"][0]["expansion"]["span"]["file_name"] == "src/features/billing/actions.rs", native
        assert native["message"]["children"][0]["spans"][0]["file_name"] == "src/lib.rs", native
        external = json.loads(json.dumps(error_record))
        external["message"]["spans"][0]["file_name"] = str(Path(temporary) / "generated.rs")
        report_file.write_bytes(cargo_stream([external, {"reason": "build-finished", "success": False}]))
        external_report = invoke("diagnose", expected=1, env=dict(env, DUNE_TEST_EXIT="101"))
        external_finding = next(f for f in external_report["findings"] if f["engine"] == "clippy")
        assert external_finding["file"] == str(Path(temporary) / "generated.rs") and external_finding["line"] == 1
        invalid_span = json.loads(json.dumps(error_record))
        invalid_span["message"]["spans"].append({"is_primary": False, "file_name": "src/lib.rs", "line_start": 0})
        missing_code = json.loads(json.dumps(error_record))
        del missing_code["message"]["code"]
        missing_target = json.loads(json.dumps(error_record))
        del missing_target["target"]
        empty_kind = json.loads(json.dumps(error_record))
        empty_kind["target"]["kind"] = [""]
        empty_artifact_kind = json.loads(json.dumps(artifact))
        empty_artifact_kind["target"]["kind"] = [""]
        for data in [b"invalid JSON\n", b"\xff\n", cargo_stream([artifact]), cargo_stream([artifact, finished, artifact]), cargo_stream([invalid_span, finished]), cargo_stream([missing_code, finished]), cargo_stream([missing_target, finished]), cargo_stream([empty_kind, finished]), cargo_stream([empty_artifact_kind, finished])]:
            report_file.write_bytes(data)
            result = invoke("diagnose", expected=2, env=env)
            assert result["status"] == "blocked" and "clippy" not in result["checks"], result
    assert invoke("diagnose")["status"] == "unknown"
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
