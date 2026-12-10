import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve(strict=True)


def invoke(args, root, check=True):
    return subprocess.run(args, cwd=root, capture_output=True, text=True, check=check)


def make_workspace(root, count):
    names = [f"member_{index:03}" for index in range(count)]
    (root / "Cargo.toml").write_text(
        '[workspace]\nresolver = "3"\nmembers = ' + json.dumps(names) + "\n"
    )
    for index, name in enumerate(names):
        package = root / name
        feature = package / "src/features/billing"
        feature.mkdir(parents=True)
        dependency = (
            f'\n[dependencies]\n{names[index - 1]} = {{ path = "../{names[index - 1]}" }}\n'
            if index
            else ""
        )
        (package / "Cargo.toml").write_text(
            f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2024"\n'
            + dependency
            + '\n[package.metadata.dune]\nschema = 2\nrole = "package"\n'
            + f'\n[package.metadata.dune.features.billing]\nowns = ["table:{name}"]\n'
        )
        (package / "src/lib.rs").write_text("mod features;\n")
        (feature.parent / "mod.rs").write_text("pub(crate) mod billing;\n")
        (feature / "mod.rs").write_text("pub(crate) mod api;\n")
        (feature / "api.rs").write_text("pub fn total(value: u64) -> u64 { value }\n")
    invoke(["cargo", "generate-lockfile", "--offline"], root)
    return names


with tempfile.TemporaryDirectory(prefix="dune-scale-") as temporary:
    results = []
    for count in (1, 16, 64, 128):
        root = Path(temporary) / str(count)
        root.mkdir()
        names = make_workspace(root, count)
        run = invoke([str(binary), "benchmark", "5"], root)
        result = json.loads(run.stdout)
        samples = result["samples"]
        assert len(samples) == 5
        assert all(s["packages"] == count and s["findings"] == 0 for s in samples)
        if count > 1:
            manifest = root / names[-1] / "Cargo.toml"
            original = manifest.read_text()
            manifest.write_text(original.replace(f"table:{names[-1]}", f"table:{names[0]}"))
            invalid = invoke([str(binary), "architecture", "--json"], root, check=False)
            assert invalid.returncode != 0
            report = json.loads(invalid.stdout)
            assert any("resource-owner:" in b["message"] for b in report["blockers"])
            manifest.write_text(original)
            restored = invoke([str(binary), "architecture", "--json"], root)
            assert json.loads(restored.stdout)["findings"] == []
        results.append({"members": count, "samples": samples})
    print(json.dumps({"revision": os.environ.get("GITHUB_SHA"), "scope": "synthetic local Cargo workspace; fresh source tree then repeated full checks; OS caches not controlled", "results": results}, indent=2))
