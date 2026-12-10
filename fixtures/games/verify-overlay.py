import json
import sys
from pathlib import Path

data = json.loads(Path(sys.argv[1]).read_text())
findings = data["diagnostics"]
pairs = [(item["rule"], item["message"]) for item in findings]
for rule, fragment in [
    ("module-boundary", "src/features/catalog/api.rs"),
    ("module-boundary", "src/features/rooms/api.rs"),
    ("migration-owner", "migration targets unowned table users"),
    ("migration-owner", "migration targets unowned table cache"),
    ("migration-owner", "migration targets unowned table jobs"),
    ("model-owner", "declare an explicit literal table"),
    ("redis-owner", "src/features/rooms/storage.rs: unresolved Redis script key"),
    ("redis-owner", "src/features/rooms/stream.rs: unresolved Redis script key"),
]:
    assert any(r == rule and fragment in message for r, message in pairs), (rule, fragment, pairs)
for fragment in [
    "generated Cargo output",
    "undeclared generated Rust output",
    "migration file must contain one migrate function",
    "missing native migrate function",
    "native schema dump requires separate physical schema proof",
    "durable module glob imports obscure target resolution",
    "default, dynamic or unsupported durable operation",
]:
    assert not any(fragment in message for _, message in pairs), (fragment, pairs)
assert not any(rule == "manifest" for rule, _ in pairs), pairs
print(json.dumps(data, indent=2))
