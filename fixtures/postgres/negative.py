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
        assert result.returncode != 0
        findings = json.loads(result.stdout)["diagnostics"]
        assert any(f["rule"] == rule for f in findings), findings
    actions.write_text(original)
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
    assert result.returncode != 0
    assert any(f["rule"] == "migration-owner" for f in json.loads(result.stdout)["diagnostics"])
