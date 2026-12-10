from pathlib import Path
import os
import sys

if sys.argv[1] == "adapter":
    assert os.environ["DUNE_EVALUATION_PROMPT"]
    Path("result.txt").write_text(Path("input.txt").read_text().upper())
elif sys.argv[1] == "oracle":
    assert Path("result.txt").read_text() == "FIXTURE\n"
else:
    raise SystemExit("unknown mode")
