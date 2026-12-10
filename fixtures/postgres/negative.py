import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve(strict=True)
source = Path(__file__).resolve().parent
with tempfile.TemporaryDirectory(prefix="dune-postgres-negative-") as directory:
    root = Path(directory) / "app"
    shutil.copytree(source, root, ignore=shutil.ignore_patterns("target", ".git"))
    manifest = root / "Cargo.toml"
    # Preserve the original development-only path dependency when relocating the fixture.
    manifest.write_text(manifest.read_text().replace('path = "../.."', f"path = {json.dumps(str(source.parent.parent))}"))
    subprocess.run([str(binary), "check"], cwd=root, check=True)
    actions = root / "src/features/billing/actions.rs"
    original = actions.read_text()
    for replacement, rule in (
        ('db::query!("INSERT INTO accounts (cents) VALUES ({cents})")', "write-owner"),
        ('db::connection("archive")', "schema-sql"),
    ):
        if rule == "write-owner":
            actions.write_text(original.replace('db::query!("INSERT INTO invoices (cents) VALUES ({cents})")', replacement))
        else:
            actions.write_text(original.replace("let invoice = create!", f"let _other = {replacement};\n        let invoice = create!"))
        result = subprocess.run([str(binary), "check", "--json"], cwd=root, capture_output=True, text=True)
        assert result.returncode != 0, result.stdout
        assert result.stdout.strip(), result.stderr
        findings = json.loads(result.stdout)["diagnostics"]
        assert any(f["rule"] == rule for f in findings), findings
    keys = root / "src/features/billing/keys.rs"
    original_keys = keys.read_text()
    keys.write_text(original_keys.replace('Ok("billing-local")', 'Ok("accounts")'))
    result = subprocess.run([str(binary), "check", "--json"], cwd=root, capture_output=True, text=True)
    assert result.returncode != 0, result.stdout
    assert result.stdout.strip(), result.stderr
    assert any(f["rule"] == "write-owner" for f in json.loads(result.stdout)["diagnostics"])
    keys.write_text(original_keys)
    actions.write_text(original)
    subprocess.run([str(binary), "check"], cwd=root, check=True)

    actions.write_text(original.replace("reserve_key(&key).await", 'reserve_key("foreign:1").await'))
    result = subprocess.run([str(binary), "check", "--json"], cwd=root, capture_output=True, text=True)
    assert result.returncode != 0, result.stdout
    assert any(f["rule"] == "write-owner" for f in json.loads(result.stdout)["diagnostics"])
    actions.write_text(original)
    subprocess.run([str(binary), "check"], cwd=root, check=True)

    original_manifest = manifest.read_text()
    revoked = original_manifest.replace(', "src/features/billing/actions.rs#remove"', '')
    assert revoked != original_manifest
    manifest.write_text(revoked)
    result = subprocess.run([str(binary), "check", "--json"], cwd=root, capture_output=True, text=True)
    assert result.returncode != 0, result.stdout
    assert any(f["rule"] == "write-owner" for f in json.loads(result.stdout)["diagnostics"])
    manifest.write_text(original_manifest)
    subprocess.run([str(binary), "check"], cwd=root, check=True)

    revoked = original_manifest.replace('"table:invoice_links" = ["src/features/billing/actions.rs#link", "src/features/billing/actions.rs#unlink", "src/features/billing/actions.rs#create_linked"]', '"table:invoice_links" = ["src/features/billing/actions.rs#link", "src/features/billing/actions.rs#unlink"]')
    assert revoked != original_manifest
    manifest.write_text(revoked)
    result = subprocess.run([str(binary), "check", "--json"], cwd=root, capture_output=True, text=True)
    assert result.returncode != 0, result.stdout
    assert any(f["rule"] == "write-owner" and "table:invoice_links" in f["message"] for f in json.loads(result.stdout)["diagnostics"])
    manifest.write_text(original_manifest)
    subprocess.run([str(binary), "check"], cwd=root, check=True)

    migrations = root / "database/migrations"
    custom = root / "database/custom"
    migrations.rename(custom)
    app = root / "src/lib.rs"
    app.write_text(app.read_text().replace("database/migrations", "database/custom"))
    subprocess.run([str(binary), "check"], cwd=root, check=True)
    migration = next(custom.glob("*create_accounts.rs"))
    migration.write_text(migration.read_text().replace('"accounts"', '"foreign_table"'))
    result = subprocess.run([str(binary), "check", "--json"], cwd=root, capture_output=True, text=True)
    assert result.returncode != 0, result.stdout
    assert result.stdout.strip(), result.stderr
    assert any(f["rule"] == "migration-owner" for f in json.loads(result.stdout)["diagnostics"])
