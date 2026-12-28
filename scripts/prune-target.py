"""Deletes superseded build outputs of this workspace: keeps the newest two per name (one for test programs), never anything younger than 20 minutes."""

import re
import time
from collections import defaultdict
from pathlib import Path

root = Path(__file__).resolve().parent.parent / "target" / "debug"
groups, freed, kept = defaultdict(list), 0, 0
local = {p.name.replace("-", "_") for p in (root.parent.parent / "crates").iterdir()} | {
    "karaoke_server"
}
tests = {p.stem for p in (root.parent.parent / "crates").glob("*/tests/*.rs")} | {
    p.stem for p in (root.parent.parent / "crates").glob("*/examples/*.rs")
}
for d in ("deps", "examples"):
    for f in (root / d).glob("*"):
        m = re.fullmatch(r"(?:lib)?(.+)-([0-9a-f]{16})(\..+)", f.name)
        if m and m[1] in local | tests:
            groups[d, m[1], m[3]].append(f)
for fs in groups.values():
    fs.sort(key=lambda f: f.stat().st_mtime, reverse=True)
    for f in fs[1 if fs[0].suffix in (".exe", ".pdb", ".ilk") else 2 :]:
        st = f.stat()
        if time.time() - st.st_mtime < 1200:
            continue
        try:
            f.unlink()
            freed += st.st_size
        except OSError:
            kept += 1
print(f"freed {freed / 1e9:.2f} GB, {kept} in use")
