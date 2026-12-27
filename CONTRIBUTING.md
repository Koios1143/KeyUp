# Contributing to KeyUp

Bug reports, fixes, translations and skins are all welcome.

## Reporting a problem

Open an [issue](https://github.com/owenliu0924/KeyUp/issues/new/choose) with the version (Settings > About), your system, and the steps that lead to the problem. Logs are in the `logs` folder of the data folder. Read them before you attach them: they can contain file names and song titles. For security problems, see [SECURITY.md](SECURITY.md).

Issues can be in English, Chinese or Japanese.

## Setting up

You need Rust 1.92, Node.js 22.12 and pnpm 11 or newer. On Windows, install the Visual Studio Build Tools too. The packages for other systems are in [docs/INSTALL.md](docs/INSTALL.md#building-from-source).

```powershell
./scripts/dev.ps1 -Demo   # server and web app with synthetic demo songs, no models needed
cd web; pnpm mock         # web app alone, with made-up data
```

The README of each crate explains how it works, and [docs/CONTRACTS.md](docs/CONTRACTS.md) describes the files and APIs between them.

## Before you open a pull request

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd web && pnpm format && pnpm check && pnpm test
```

For Python, run `ruff format .` and `ruff check .` in the repository, and `pytest` in `workers/ml`.

- For anything larger than a fix, open an issue first, so that nobody works in vain.
- One change per pull request. Say what changes for the person who uses KeyUp, and add a screenshot when something looks different.
- Add a test when the behavior can be tested.
- Code, comments and commit messages are in English. Commit messages look like `feat(stage): skip the parts nobody sings`, with `feat`, `fix`, `docs`, `style`, `refactor`, `test` or `chore`.
- Interface texts exist in four languages, in `web/src/lib/i18n`. If you cannot write one of them, use English there and say so.
- [DESIGN.md](DESIGN.md) has the rules for the interface.
- Do not add recordings, lyrics or covers that you may not share.

Contributions are licensed under [MIT](LICENSE-MIT) and [Apache-2.0](LICENSE-APACHE), like the project.
