"""Sign the builds of every platform, write latest.json for the updater and draft the GitHub release.

Usage: python scripts/release.py <folder with the builds> --notes <notes.md> --key <private key> [--draft]

The private key stays on this computer: never in git, never on GitHub. If it is lost, installed
copies cannot receive updates any more. KEYUP_UPDATE_KEY can name it instead of --key.
Without --draft, everything happens on this computer and nothing is uploaded.
--partial signs only the platforms that are there; the others get their update once they are added.
"""

import argparse
import datetime
import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "owenliu0924/KeyUp"
# Platform names in latest.json, and the file downloaded for each update
UPDATES = {
    "windows-x86_64": "karaoke-{v}-windows-x64-setup.exe",
    "darwin-aarch64": "karaoke-{v}-macos-arm64.app.tar.gz",
    "linux-x86_64": "karaoke-{v}-linux-x64.AppImage",
}


def sign(file: Path, key: Path, version: str) -> str:
    cli = ROOT / "apps/desktop/node_modules/@tauri-apps/cli/tauri.js"
    # The signature includes the version number, so an old installer cannot pose as a new one
    subprocess.run(
        [
            "node",
            str(cli),
            "signer",
            "sign",
            "-f",
            str(key),
            "-p",
            "",
            "--app-version",
            version,
            str(file),
        ],
        check=True,
        capture_output=True,
    )
    sig = file.with_name(file.name + ".sig")
    text = sig.read_text().strip()
    sig.unlink()
    return text


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("dist", type=Path)
    p.add_argument("--notes", type=Path, required=True)
    key = os.environ.get("KEYUP_UPDATE_KEY")
    p.add_argument("--key", type=Path, default=key, required=not key)
    p.add_argument(
        "--draft", action="store_true", help="create a draft of the GitHub release and upload"
    )
    p.add_argument(
        "--partial", action="store_true", help="allow missing platforms, at least one is needed"
    )
    a = p.parse_args()
    version = json.loads(
        (ROOT / "apps/desktop/src-tauri/tauri.conf.json").read_text(encoding="utf-8")
    )["version"]
    files = sorted(
        f for f in a.dist.iterdir() if f.name.startswith("karaoke-") and f"-{version}-" in f.name
    )
    missing = [
        n for n in (t.format(v=version) for t in UPDATES.values()) if not (a.dist / n).is_file()
    ]
    if len(missing) == len(UPDATES) or missing and not a.partial:
        sys.exit("Missing: " + ", ".join(missing))
    base = f"https://github.com/{REPO}/releases/download/v{version}"
    platforms = {
        k: {
            "signature": sign(a.dist / t.format(v=version), a.key, version),
            "url": f"{base}/{t.format(v=version)}",
        }
        for k, t in UPDATES.items()
        if t.format(v=version) not in missing
    }
    latest = a.dist / "latest.json"
    latest.write_text(
        json.dumps(
            {
                "version": version,
                "pub_date": datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
                "platforms": platforms,
            },
            indent=2,
        ),
        encoding="utf-8",
    )
    sums = a.dist / "SHA256SUMS.txt"
    sums.write_text(
        "".join(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n" for f in files),
        encoding="utf-8",
        newline="\n",
    )
    for f in files:
        print(f"{f.stat().st_size / 1e6:8.1f} MB  {f.name}")
    if a.draft:
        subprocess.run(
            [
                "gh",
                "release",
                "create",
                f"v{version}",
                "-R",
                REPO,
                "--draft",
                "--title",
                f"KeyUp {version}",
                "--notes-file",
                str(a.notes),
                *map(str, [*files, latest, sums]),
            ],
            check=True,
        )


if __name__ == "__main__":
    main()
