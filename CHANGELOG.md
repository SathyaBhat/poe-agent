# Changelog

All notable changes to PoE Agent are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). The desktop app and the server
share one version number, set in the workspace `Cargo.toml`.

## [Unreleased]

## [0.5.0] - 2026-12-23

### Added

- Server: an MCP endpoint at `/mcp` (streamable HTTP, no auth) exposes the patch data to any
  MCP client. Tools: `get_status`, `list_patches`, `get_patch`, `list_patch_runs`,
  `search_patch_lines` and `run_patches`. `run_patches` fetches the latest posts and calls
  the model on new or changed ones. Keep the server on a network only you can reach, since
  the endpoint has no token.

## [0.4.0] - 2026-12-23

### Added

- The chat can answer questions about patch history, such as "when was Comet buffed?" or
  "what did the last hotfix change?". Two new agent tools, `list_patches` and
  `search_patch_notes`, read every stored patch-notes and hotfix post from the server and
  cite the patch and date. They need a connected server.
- Server: `GET /api/v1/patches/lines` searches every change line of every stored post, by
  text, post, direction, area and date. Posts over the extraction line limit are searchable
  by their raw lines.

### Changed

- Server: each run now fetches the whole patch-notes history (paging 40 posts at a time)
  instead of the latest 10, so older posts are stored too. Unchanged posts still make no
  model calls.

### Fixed

- Desktop: a console window no longer flashes up the first time a chat message is sent.
  The AWS `credential_process` now runs with no window.

## [0.3.0] - 2026-12-21

### Added

- Update button on a PoB build's page. Paste a newer Path of Building code or pobb.in link
  and it replaces the build in place, so an updated build no longer has to be removed and
  added again. The chat sees the new gear with the next message.

## [0.2.0] - 2026-12-21

### Changed

- Chat answers about resistances say how much each element goes up or down, such as
  "Lightning +22% (now 64%, 11 short of the cap)", and leave out elements that don't change.
  They no longer explain how the act and endgame resistance penalties were worked out.

## [0.1.1] - 2026-12-21

### Fixed

- Resistance totals from a PoB code were too low. The Build page and the chat now use the
  totals Path of Building saved with the build, which include the passive tree and the act's
  resistance penalty, and say which penalty that is. Item lines such as
  `+(21-25)% to Cold Resistance` now show the rolled value, such as `+24%`.

## [0.1.0] - 2026-12-21

First version.

### Added

- Desktop app with a sidebar for patch notes, characters and their builds, chat and settings,
  plus an app icon.
- Add a build from a Path of Building code, a pobb.in link or a PoE2 Build Planner `.build`
  file. Builds are grouped by character and saved in `characters.json`.
- Gear page for a PoB build: weak items, resistance totals and affixes to look for.
- Guide page for a `.build` file, compared side by side with the character's gear.
- Patch notes page: posts newest first, each summary grouped by area with buffs, nerfs and
  reworks, raw lines and `L<n>` references, and a button to check for new posts.
- Welcome screen and Settings page for the server address and token. The token is kept in
  the system credential store.
- Chat about the selected character. The agent sees the character's gear, skills,
  resistances and guide, and can look up gems, items and mechanics on poe2wiki.net and exact
  numbers on poe2db.tw.
- Chat shows a one-line summary of each tool result, with the full output behind an arrow.
- New chat button that starts a new conversation. The old conversation is not saved yet.
- Version number and this changelog in the app.
- Server that fetches patch notes, summarises them with Haiku and stores them in Postgres,
  with authenticated endpoints and a check for new posts every 6 hours.

### Fixed

- Patch summaries counted a fix the extractor marked as a buff or nerf twice, so a hotfix
  could show "7 buffs" with none listed.

[Unreleased]: https://github.com/SathyaBhat/poe-agent/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/SathyaBhat/poe-agent/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/SathyaBhat/poe-agent/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/SathyaBhat/poe-agent/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/SathyaBhat/poe-agent/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/SathyaBhat/poe-agent/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/SathyaBhat/poe-agent/releases/tag/v0.1.0
