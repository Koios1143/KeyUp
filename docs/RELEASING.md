# Releasing

For maintainers. A release is one commit on `main` with builds for Windows, macOS and Linux.

1. Set the version in `Cargo.toml`, `apps/desktop/src-tauri/Cargo.toml`, `apps/desktop/src-tauri/tauri.conf.json`, `apps/desktop/package.json`, `web/package.json` and `packaging/arch/PKGBUILD`, and update both `Cargo.lock` files. Move "Unreleased" in [CHANGELOG.md](../CHANGELOG.md) to the new version.
2. Push, wait for the tests, then run the `build` workflow by hand. It builds every platform.
3. Put all files in one folder and run `python scripts/release.py <folder> --notes <notes.md> --key <private key>`. It signs the updates and writes `latest.json` and `SHA256SUMS.txt`. The private key never leaves the maintainer's computer.
4. Try the Windows build, including an update from the previous version with existing songs and accounts.
5. Create the GitHub release with all files. Publish it as "latest" only when they are all there: installed copies look for `latest.json` there.
6. Publishing the release starts the `docker` workflow, which builds, tests and pushes `ghcr.io/owenliu0924/keyup`. Check that `docker pull` works without signing in.

## Release notes

People read the notes to decide whether to update. Write for somebody who sings, not for somebody who reads the code.

- Start with one or two sentences: what is this release about?
- A larger release has two to four **highlights**, each with a short text and, if something looks different, a picture. A release with only fixes has none.
- Then **Added**, **Improved** and **Fixed**, one line per change. Leave out empty sections. Say what the person notices, not what was changed in the code. A fix describes the problem that is gone.
- Name the pull request and its author at the end of the line.
- **Known issues** and changes that need an action come before the downloads.
- The Traditional Chinese version is in a `<details>` block with the same content.
- Leave out refactoring, tests and dependencies. They are in the full changelog.

```markdown
One or two sentences about this release.

## Highlights

### Name of the feature

What it lets you do, in two or three sentences.

## Added

- Short sentence ([#14](https://github.com/owenliu0924/KeyUp/pull/14), thanks @author).

## Improved

## Fixed

- Microphones stayed silent after a pause.

## Known issues

## Download

| System | Download |
| --- | --- |
| Windows 10 or 11 | [Installer](…) · [Portable](…) |
| macOS 12 or later, Apple silicon | [Disk image](…) |
| Linux, x64 | [AppImage](…) · [Debian package](…) |
| Server only | [Windows](…) · [macOS](…) · [Linux](…) |

<details>
<summary><b>繁體中文</b></summary>
…
</details>

**Full changelog**: https://github.com/owenliu0924/KeyUp/compare/v0.3.0...v0.3.1
```
