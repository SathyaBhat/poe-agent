---
name: release
description: Release a new PoE Agent version. Writes the CHANGELOG.md entry, bumps the version, commits, tags, pushes to origin and builds the desktop app in release mode locally. Use when the user asks to release, cut a version or ship.
disable-model-invocation: true
---

# Release PoE Agent

Run every command from the repository root. Git here is 2.19, so use
`git rev-parse --abbrev-ref HEAD` instead of `git branch --show-current`.

Arguments after the command can name the bump (`patch`, `minor`, `major`) or an exact version.

## 1. Check the starting point

1. `git rev-parse --abbrev-ref HEAD` must be `main`. Stop and ask if it isn't.
2. `git fetch origin` then `git status -sb`. Stop and ask if `main` is behind `origin/main`.
3. Read the last tag with `git describe --tags --abbrev=0` and the current version from
   `[workspace.package]` in `Cargo.toml`. They should match (`v0.1.1` and `0.1.1`).

## 2. Commit pending work

If `git status --short` shows changes, read the diff and commit them before the version
commit, one commit per unrelated change. Write messages in the repo's style
(`Area: what changed`, see `git log --oneline -15`). Don't commit `.env`, keys or files
under `target/`. Ask if a change looks unfinished or unrelated to the release.

## 3. Write the changelog entry

1. List what changed since the last tag: `git log --oneline <last-tag>..HEAD` and, where a
   subject is unclear, `git show --stat <sha>`. Also read any entries already under
   `## [Unreleased]` in `CHANGELOG.md`.
2. Leave out changes a user can't see: `PLAN.md`, CI, tests, refactors and `.pi/` files.
3. Write entries under `### Added`, `### Changed`, `### Fixed` or `### Removed`, in that
   order, following the existing entries: plain sentences that say what the user sees,
   wrapped at 95 columns, with no commit hashes or PLAN item numbers.
4. Pick the version unless the user gave one. The project is pre-1.0, so `Added` or a
   behaviour change in `Changed` means a minor bump (0.1.1 to 0.2.0), and only `Fixed` means
   a patch bump (0.1.1 to 0.1.2).
5. Move the entries to a new `## [<version>] - <YYYY-MM-DD>` heading (today's date) under an
   empty `## [Unreleased]`. Keep `## [Unreleased]`: a test needs it.
6. Update the links at the bottom: `[Unreleased]` compares `v<version>...HEAD`, and add
   `[<version>]: https://github.com/SathyaBhat/poe-agent/compare/v<last>...v<version>`.

If there is nothing user-visible to release, stop and say so.

## 4. Bump the version

1. Set `version` in `[workspace.package]` in `Cargo.toml`.
2. Set `Current version: **<version>**` in `README.md`.
3. Run `cargo check --workspace` so `Cargo.lock` picks up the new version.

## 5. Validate

Run what CI runs and fix any failure before going on:

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

## 6. Commit, tag and push

Don't ask for confirmation: running this skill is the user's approval to push. Go straight
from validation to pushing. Only stop for the problems named in the other steps (wrong
branch, behind origin, unfinished changes, failing checks, a failed push).

```text
git add CHANGELOG.md Cargo.toml Cargo.lock README.md
git commit -m "Version <version>: <short summary>"
git tag -a v<version> -m "Version <version>: <short summary>"
git push origin main
git push origin v<version>
```

Never force push or move an existing tag. If a push fails, stop and report the error.

## 7. Build the release locally

```text
cargo build --release -p poe-agent-desktop --locked
```

Check that `target/release/poe-agent-desktop.exe` exists and its modified time is from this
build.

## 8. Report

Give the version, the changelog entry, the tag, the pushed commits and the path to the
`.exe`, in a few lines.
