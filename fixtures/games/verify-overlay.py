import json
import sys
from pathlib import Path

report = json.loads(Path(sys.argv[1]).read_text())
assert not report["blockers"], report
assert report["total_violations"] == 0, report
assert report["total_unknown"] > 0, report
assert all(f["classification"] == "unknown" for f in report["findings"]), report
assert any(f["rule"] == "ownership-unknown" and "src/features/rooms/" in (f["file"] or "") for f in report["findings"]), report
print(json.dumps(report, indent=2))
