"""Draft a GitHub release on GitHub Actions, then sign and publish it from the maintainer's computer.

    python scripts/release.py check [tag]           the version, the changelog and the tag agree
    python scripts/release.py draft <folder>        create the draft from the builds (run by build.yml)
    python scripts/release.py publish --key <key>   sign the updates of the draft and publish it

The private key stays on the maintainer's computer: never in git, never on GitHub. If it is lost,
installed copies cannot receive updates any more. KEYUP_UPDATE_KEY can name it instead of --key.
publish --dry-run signs, but changes nothing on GitHub; the files are left in .cache/release.
"""

import argparse
import base64
import datetime
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "owenliu0924/KeyUp"
CONF = json.loads((ROOT / "apps/desktop/src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
VERSION = CONF["version"]
TAG = f"v{VERSION}"
# Platform names in latest.json, and the file downloaded for each update
UPDATES = {
    "windows-x86_64": f"karaoke-{VERSION}-windows-x64-setup.exe",
    "darwin-aarch64": f"karaoke-{VERSION}-macos-arm64.app.tar.gz",
    "linux-x86_64": f"karaoke-{VERSION}-linux-x64.AppImage",
}
SUMS = "SHA256SUMS.txt"


def gh(*args: str) -> str:
    cmd = ["gh", "release", args[0], TAG, "-R", REPO, *args[1:]]
    r = subprocess.run(cmd, stdout=subprocess.PIPE, text=True, encoding="utf-8")
    if r.returncode:
        sys.exit(f"gh release {args[0]} failed")
    return r.stdout


def is_draft() -> bool | None:
    """None when there is no release for this version."""
    cmd = ["gh", "release", "view", TAG, "-R", REPO, "--json", "isDraft"]
    r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")
    if r.returncode and "release not found" not in r.stderr:
        sys.exit(r.stderr)
    return None if r.returncode else json.loads(r.stdout)["isDraft"]


def changelog() -> str:
    """The section of this version, with the link targets it uses."""
    text = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    m = re.search(rf"^## \[{re.escape(VERSION)}\].*?\n(.*?)(?=^## |^\[|\Z)", text, re.M | re.S)
    if not m or not m[1].strip():
        sys.exit(f"CHANGELOG.md has nothing about {VERSION}")
    links = [
        line for line in re.findall(r"^\[.+?\]: .+$", text, re.M) if line.split("]: ")[0] in m[1]
    ]
    return "\n".join([m[1].strip(), "", *links]).strip() + "\n"


def check(tag: str | None) -> None:
    changelog()
    if tag and tag != TAG:
        sys.exit(f"The tag is {tag}, but tauri.conf.json says {VERSION}")


def digest(file: Path) -> str:
    with file.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def draft(dist: Path) -> None:
    files = sorted(
        f
        for f in dist.iterdir()
        if f.is_file() and f.name.startswith("karaoke-") and f"-{VERSION}-" in f.name
    )
    if missing := set(UPDATES.values()) - {f.name for f in files}:
        sys.exit("Missing: " + ", ".join(sorted(missing)))
    sums = dist / SUMS
    sums.write_text(
        "".join(f"{digest(f)}  {f.name}\n" for f in files), encoding="utf-8", newline="\n"
    )
    for f in files:
        print(f"{f.stat().st_size / 1e6:8.1f} MB  {f.name}")
    state = is_draft()
    if state is False:
        sys.exit(f"{TAG} is already published")
    if state is None:
        notes = dist / "notes.md"
        notes.write_text(changelog(), encoding="utf-8", newline="\n")
        title = f"KeyUp {VERSION}"
        gh("create", "--draft", "--verify-tag", "--title", title, "--notes-file", str(notes))
    # Also replaces the files when the workflow runs again for the same tag
    gh("upload", "--clobber", *map(str, [*files, sums]))


def sign(file: Path, key: Path) -> str:
    cli = ROOT / "apps/desktop/node_modules/@tauri-apps/cli/tauri.js"
    # The signature includes the version number, so an old installer cannot pose as a new one
    args = ["-f", str(key), "-p", "", "--app-version", VERSION, str(file)]
    subprocess.run(["node", str(cli), "signer", "sign", *args], check=True, capture_output=True)
    sig = file.with_name(file.name + ".sig")
    text = sig.read_text().strip()
    sig.unlink()
    # Bytes 2 to 10 identify the key. Installed copies reject every other key.
    ours, theirs = (
        base64.b64decode(base64.b64decode(t).decode().splitlines()[1])[2:10]
        for t in (text, CONF["plugins"]["updater"]["pubkey"])
    )
    if ours != theirs:
        sys.exit("This is not the key that installed copies expect")
    return text


def publish(key: Path, notes: Path | None, dry_run: bool) -> None:
    state = is_draft()
    if state is None:
        sys.exit(f"There is no draft for {TAG}. Push the tag and wait for the build workflow.")
    if not state and not dry_run:
        sys.exit(f"{TAG} is already published")
    folder = ROOT / ".cache/release" / VERSION
    folder.mkdir(parents=True, exist_ok=True)
    names = [SUMS, *UPDATES.values()]
    gh("download", "--clobber", "--dir", str(folder), *(x for n in names for x in ("-p", n)))
    sums = dict(
        reversed(line.split("  ", 1))
        for line in (folder / SUMS).read_text(encoding="utf-8").splitlines()
    )
    for n in UPDATES.values():
        if sums.get(n) != digest(folder / n):
            sys.exit(f"{n} does not match {SUMS}")
    base = f"https://github.com/{REPO}/releases/download/{TAG}"
    latest = folder / "latest.json"
    latest.write_text(
        json.dumps(
            {
                "version": VERSION,
                "pub_date": datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
                "platforms": {
                    k: {"signature": sign(folder / n, key), "url": f"{base}/{n}"}
                    for k, n in UPDATES.items()
                },
            },
            indent=2,
        ),
        encoding="utf-8",
    )
    print(f"Signed {', '.join(UPDATES)}: {latest}")
    if dry_run:
        return
    # Installed copies look for latest.json in the latest release, so it goes there first
    gh("upload", "--clobber", str(latest))
    if notes:
        gh("edit", "--notes-file", str(notes))
    print(gh("edit", "--draft=false", "--latest").strip())


def main() -> None:
    p = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    sub = p.add_subparsers(dest="command", required=True)
    c = sub.add_parser("check")
    c.add_argument("tag", nargs="?")
    d = sub.add_parser("draft")
    d.add_argument("dist", type=Path)
    u = sub.add_parser("publish")
    key = os.environ.get("KEYUP_UPDATE_KEY")
    u.add_argument("--key", type=Path, default=key, required=not key)
    u.add_argument("--notes", type=Path, help="replace the notes of the draft")
    u.add_argument("--dry-run", action="store_true", help="sign, but change nothing on GitHub")
    a = p.parse_args()
    if a.command == "check":
        check(a.tag)
    elif a.command == "draft":
        draft(a.dist)
    else:
        publish(a.key, a.notes, a.dry_run)


if __name__ == "__main__":
    main()
