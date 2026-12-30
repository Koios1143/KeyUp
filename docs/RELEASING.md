# Releasing

For maintainers. A release is one commit on `main` with builds for Windows, macOS and Linux.

1. Set the version in `Cargo.toml`, `apps/desktop/src-tauri/Cargo.toml`, `apps/desktop/src-tauri/tauri.conf.json`, `apps/desktop/package.json`, `web/package.json` and `packaging/arch/PKGBUILD`, and update both `Cargo.lock` files. Move "Unreleased" in [CHANGELOG.md](../CHANGELOG.md) to the new version.
2. Push `main`, then push the tag: `git tag v0.4.0 && git push origin v0.4.0`. The `build` workflow tests, builds every platform and creates a draft release with all files, the checksums and the changelog. It takes about half an hour. If something fails, fix it, delete the tag and push it again; an existing draft gets the new files.
3. Try the Windows build from the draft, including an update from the previous version with existing songs and accounts.
4. Run `python scripts/release.py publish --key <private key> --notes <notes.md>`. It signs the updates, adds `latest.json`, which installed copies look for, and publishes the release as the latest one. Without `--notes`, the text of the draft stays. `--dry-run` signs, but changes nothing on GitHub. The private key never leaves the maintainer's computer.
5. Publishing the release starts the `docker` workflow, which builds, tests and pushes `ghcr.io/owenliu0924/keyup`. Check that `docker pull` works without signing in.

To try the installers without a release, run the `build` workflow by hand and download its files.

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
