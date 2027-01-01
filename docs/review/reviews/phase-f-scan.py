"""Run with Python 3 from the review baseline root. Textual leads only."""
import csv
import re
import subprocess
from pathlib import Path

paths = subprocess.check_output(["git", "ls-files", "*.rs"], text=True).splitlines()
patterns = {
    "unsafe": r"\bunsafe\s+(?:\{|impl|extern|fn)",
    "unwrap": r"\.unwrap\(",
    "expect": r"\.expect\(",
    "panics": r"\b(?:panic|assert|assert_eq|assert_ne|unreachable|todo|unimplemented)!",
    "discard": r"\blet _ =",
    "conditional": r"#\[cfg\(",
    "drive": r"\b(?:Drive\w*|drive)\b",
}
with Path(__file__).with_suffix(".csv").open("w") as f:
    writer = csv.writer(f, lineterminator="\n")
    writer.writerow(["path", "lines", "first_cfg_test", *patterns])
    for path in paths:
        lines = Path(path).read_text().splitlines()
        code = [(i, s.split("//")[0]) for i, s in enumerate(lines, 1)]
        test = next((i for i, s in code if "#[cfg(test)]" in s), "")
        hits = [" ".join(str(i) for i, s in code if re.search(pat, s))
                for pat in patterns.values()]
        writer.writerow([path, len(lines), test, *hits])
