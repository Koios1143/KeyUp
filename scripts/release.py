"""把各平台的成品簽章，產生自動更新用的 latest.json，並建立 GitHub Release 的草稿。

用法：python scripts/release.py <成品資料夾> --notes <說明.md> [--key <私鑰>] [--draft]

私鑰只留在這台電腦，不放進 git，也不上傳到 GitHub。遺失後，已經安裝的程式就收不到之後的更新。
沒有 --draft 時只在本機簽章，不會連線。
急著發佈時用 --partial：只簽已經有的平台，其他平台暫時不會收到更新，之後再補上。
"""

import argparse, datetime, hashlib, json, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "owenliu0924/KeyUp"
# latest.json 裡的平台名稱，以及更新時下載的檔案
UPDATES = {
    "windows-x86_64": "karaoke-{v}-windows-x64-setup.exe",
    "darwin-aarch64": "karaoke-{v}-macos-arm64.app.tar.gz",
    "linux-x86_64": "karaoke-{v}-linux-x64.AppImage",
}


def sign(file: Path, key: Path, version: str) -> str:
    cli = ROOT / "apps/desktop/node_modules/@tauri-apps/cli/tauri.js"
    # 簽章含版本號，舊版的安裝檔不能冒充新版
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
    p.add_argument("--key", type=Path, default=ROOT.parent / "KaraokeDev-env/updater/keyup.key")
    p.add_argument("--draft", action="store_true", help="建立 GitHub Release 的草稿並上傳")
    p.add_argument("--partial", action="store_true", help="允許缺少平台，至少要有一個")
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
        sys.exit("缺少：" + "、".join(missing))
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
