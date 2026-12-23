# PoE Agent

A Path of Exile 2 assistant: a Windows desktop app for tracking characters and their builds and
chatting about them, and a server that reads patch notes and summarises them.

Current version: **0.4.0**. See [CHANGELOG.md](CHANGELOG.md) for what changed in each version.
The app shows the same changelog: click the version under "PoE Agent" in the sidebar.

## Layout

| Path | What it is |
| --- | --- |
| `apps/desktop` | GPUI desktop app |
| `apps/server` | axum server with Postgres, deployed with `docker-compose.yml` |
| `crates/agent` | Strands agents, prompts and tools on Bedrock |
| `crates/pob` | Path of Building code and build-file parsing |
| `crates/poe-sources` | Patch notes, wiki and poe2db clients |
| `crates/poe-core`, `crates/filter` | Shared game types and the item filter (not built yet) |

## Running

```text
cargo run -p poe-agent-desktop -- [--model sonnet|haiku]
DATABASE_URL=postgres://... API_TOKEN=... cargo run -p poe-agent-server
```

Both use the `poe-agent` AWS profile for Bedrock. `PLAN.md` tracks the work.

## Versioning

Versions follow [Semantic Versioning](https://semver.org/). The desktop app and the server
share one version, set in `[workspace.package]` in `Cargo.toml`. For a release:

1. Move the entries under `## [Unreleased]` in `CHANGELOG.md` to a new version heading with
   today's date, and update the links at the bottom.
2. Set the same version in `Cargo.toml` and in this README.
3. Tag the commit `v<version>`.

A test in the desktop app fails if `CHANGELOG.md` has no heading for the version in
`Cargo.toml`.

## License

MIT
