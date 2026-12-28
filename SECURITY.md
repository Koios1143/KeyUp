# Security

## Supported versions

Only the latest release gets fixes.

## Reporting a vulnerability

Please do not open a public issue. Use [Report a vulnerability](https://github.com/owenliu0924/KeyUp/security/advisories/new) instead, which only the maintainer can read. Describe what an attacker can do, how to reproduce it and which version you used. You can expect a first answer within a week.

Of special interest: anything that lets a guest act as a member or the owner, reach files outside the library, run code through a song file (`.kara`) or a skin (`.kuskin`), or get past the room code from the internet.

The design is described in [docs/CONTRACTS.md](docs/CONTRACTS.md) under "Origins, accounts and permissions".
