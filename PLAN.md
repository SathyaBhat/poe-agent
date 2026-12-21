---
title: PoE Agent — implementation plan
created: 2026-12-12
updated: 2026-12-19
type: concept
tags: [gaming, engineering, planning]
sources: []
confidence: medium
status: planned
---

# PoE Agent — implementation plan

Design and decisions: [[poe-agent]]. Copy this file into the `poe-agent` repo as `PLAN.md` once the repo exists. From then on, the repo copy is the one to update.

## Task tracking rules (for the coding agent)

Every task below is a todo item. The coding agent owns its status and must keep this file current as it works.

**Statuses** (Obsidian Tasks syntax, so this file renders correctly in the vault):

| Marker | Status | Meaning |
|---|---|---|
| `- [ ]` | todo | Not started |
| `- [/]` | in-progress | Being worked on now |
| `- [x]` | complete | Done, and its acceptance check passed |
| `- [-]` | cancelled | Will not be done. Must include a reason. |

**Rules:**
1. Before starting a task, mark it `[/]` in-progress. Have at most one task in progress at a time unless tasks are explicitly being run in parallel.
2. Mark a task `[x]` complete only after its **Done when** check has actually passed (build, test, or observed behaviour). Append the evidence: `✅ YYYY-MM-DD — <commit/PR or test output>`.
3. Mark a task `[-]` cancelled instead of deleting it, and append `❌ YYYY-MM-DD — <reason>`. Never delete tasks.
4. If a task turns out to be bigger than expected, split it into new sub-tasks under it with the next free IDs (e.g. `P1.4a`), and keep the parent in-progress until all its children are complete or cancelled.
5. New work found along the way goes in as a new `[ ]` task in the right phase, never done silently.
6. If a task is blocked, leave it `[/]` and add `⛔ blocked: <reason>`, then raise it with Sathya.
7. Mirror the current phase into the coding agent's own todo tool at the start of each session, and write status changes back to this file before ending the session.
8. Commit the status update in the same commit as the work it describes.

Task format: `- [ ] **ID** Title — Done when: <check>`

## Current track: patch-notes server

Decided 2026-12-14, after P0.4: build the server for patch notes now. The server runs the patch pipeline and stores the results, and the client reads patch news from the server instead of running the pipeline itself. Work the tasks in this order; the rest of each phase waits.

1. **P1.4**: server skeleton with its own Postgres in the repo's `docker-compose.yml` (approved by Sathya 2026-12-15), registered and deployed through the Dokploy API. Server development continues on Wraeclast from 2026-12-15.
2. **P2.10**: server runs the patch pipeline, stores posts and summaries, and serves them over authenticated endpoints.
3. **P2.6**: scheduled check every 6 hours and on-demand trigger.
4. **P1.7**, **P1.8**: server image in GHCR and the Dokploy deploy on Wraeclast (needs the network path and a `DOKPLOY_API_KEY`).
5. **P1.13**: patch news view in the client, reading from the server.

After this track: builds (P1.1 to P1.3, P1.5, P1.12, P1.9), then P2.4. P2.5 (Discord) still waits for the webhook URL.

### Paused track: Windows client

Decided 2026-12-14, paused the same day after P0.4. Its remaining tasks moved into the current track above.

### Paused track: patch agent first

Decided 2026-12-13, paused 2026-12-14 after P2.9. Its server tasks are now in the current track.

---

## Phase 0 — Spikes (prove the risky parts)

- [x] **P0.1** Create the `poe-agent` GitHub repo and a Cargo workspace with the crates and apps from [[poe-agent#Workspace layout]], CI (fmt, clippy, test) on Windows and Linux — Done when: CI is green on an empty workspace. ✅ 2026-12-13 — CI green on 858c4aa (run 49085076720, fmt + clippy/test on ubuntu-latest and windows-latest)
- [x] **P0.2** Set up Bedrock access: an IAM role per host via IAM Roles Anywhere with only `bedrock:InvokeModel*` on the chosen Sonnet and Haiku inference profiles in ap-southeast-2, plus an AWS Budgets alert — Done when: a CLI call from each host succeeds and a call to a different model is denied. ✅ 2026-12-13 — infra/aws/setup.sh; from both hosts, au. Sonnet 5.5 and Haiku 5.5 return "ok", while global. Sonnet 5.5 and au. Sonnet 4.6 get AccessDeniedException; $20 budget with 80% actual and 100% forecast alerts
- [x] **P0.3** Spike: Strands Rust agent with one `#[tool]` streaming from Bedrock in a console app — Done when: a streamed answer calls the tool, with token metrics logged. ✅ 2026-12-13 — 9ce28a3, CI run 49095409723; `cargo run -p agent --example chat_spike -- --demo` on au. Sonnet 5.5 streamed a reply after 3 `check_resistance` calls, logging input 6, output 261, cache read 630, cache write 998 tokens over 2 model calls; Haiku 5.5 also works. Ignored live tests pass with `AWS_BEARER_TOKEN_BEDROCK` and `AWS_PROFILE=bedrock` set, and `global.` Sonnet is denied
- [x] **P0.4** Spike: GPUI window on Windows with a chat input and a streaming, markdown-rendered reply from the P0.3 agent — Done when: a multi-turn chat works without UI freezes. ✅ 2026-12-14 — 0cd75e8, CI run 49262228654; `cargo run -p poe-agent-desktop` on gpui-kit 0.13.0, with the agent on its own tokio thread. A three-turn chat on Sonnet 5.5 rendered tables, headings, lists, a code block and checkboxes. The follow-up turn used the first turn's context. While a 1,420-token reply streamed for 12.2 s, the UI thread answered about 440 `WM_NULL` probes, the slowest in 17 ms, with no timeouts
- [ ] **P0.5** Spike: headless PoB2 calc. Load a PoB2 build XML, swap one item, and read DPS/EHP/resistances — on Windows (local PoB install) and on Linux in a spike container on Wraeclast, deployed through Dokploy or as a one-off `docker run` on the host — Done when: the numbers match the PoB2 GUI for a fixture build on both platforms, or the Linux path is documented as not viable.
- [ ] **P0.6** Spike: a GPUI transparent, always-on-top, click-through window over the game — Done when: it is shown to work or not; the result decides whether the overlay stays deferred.
- [ ] **P0.7** Write up spike results and update [[poe-agent]] decisions — Done when: each spike has a go/no-go note and the open questions are updated.

## Phase 1 — Foundation

- [ ] **P1.1** `poe-core`: `Game`, `League`, `Character`, `BuildSnapshot` and item/mod types with serde — Done when: unit tests round-trip each type.
- [/] **P1.2** `pob`: decode a PoB code (URL-safe base64 → zlib → XML) and parse stats, skills and gear — Done when: tests pass against fixture builds from real PoB2 exports, covering at least two different classes. Partly done 2026-12-16: `crates/pob` decodes a share code (base64, zlib, XML) and parses gear, skills and item sets, ported from the `pobb-gear` Go CLI, plus a heuristic gear review. Also parses PoE2 Build Planner `.build` files. Unit tests use hand-written XML, so the Done-when check against real PoB2 exports of two classes is still open. Checked on 2026-12-16 against one real PoB2 export (a level 44 Lich, from poe.ninja via pobb.in) and a real guide `.build` file: it exposed that PoB2 files have no `gameId` and that the game names slots `Helm1` and `BodyArmour1`, both fixed. That is one class, not the two the Done-when check needs. Stats are not parsed yet
- [ ] **P1.3** `pob`: extract entities (gems, supports, keystones, notables, ascendancy nodes, uniques, key mod families) — Done when: fixture builds produce the expected entity sets.
- [x] **P1.4** Server skeleton: axum, Postgres via sqlx migrations, health endpoint, bearer-token auth, `docker-compose.yml` in the repo for Dokploy, with Postgres as a compose service reachable only on the poe-agent compose network (no host or LAN port) — Done when: the compose app is registered and deployed through the Dokploy API on Wraeclast, the deploy reaches `done`, migrations apply, `/health` answers 200, an authenticated route rejects a missing or wrong token, and Postgres is not reachable from `dokploy-network` or the host. (Changed 2026-12-15: Postgres stays inside the compose stack, so `cargo run` from the desktop can't reach it, and Wraeclast apps are managed only through Dokploy. Registration moves here from P1.8; the domain and network path stay in P1.8.) Code done in c5054ed: a manual `docker compose up` of a throwaway project on Wraeclast passed the checks, but that bypassed Dokploy, so it doesn't count. ✅ 2026-12-15 — 29a3788, 15a5244; Dokploy project `poe-agent`, compose `qvFdGOTr7kg0Q3Qm9oS2W` (appName `compose-hack-neural-hard-drive-cwh728`), deploys OFgRssN2IsLqBt8O_SlGF (manual, 343a185), txuGHwI-jpxNYZ8SiG2NV and _dVacPHjXjwE5yR5iJFzL (push-triggered) all `done`. Both containers healthy, server log shows `migrations applied`; `/health` 200; `/api/v1/status` 401 with no token and a wrong token, 200 with the right one (`"migration":20261215000000`). Postgres is only on the internal `db` network, not on `dokploy-network`; `pg_isready` gets no response from `dokploy-network`, the server's default network and the host bridge, and a TCP connect from the host shell fails. Fixes found on the first deploy: the host could reach Postgres through the internal bridge's gateway, so the `db` network now uses `gateway_mode_ipv4: isolated`; the server crash-looped once because `pg_isready` passed on the initdb Unix socket before TCP was up, so the check now uses `-h 127.0.0.1` with a 180 s start period
- [ ] **P1.5** Server: character and snapshot CRUD with versioned snapshots — Done when: integration tests create a character, add two snapshots, and diff them.
- [ ] **P1.6** Server: MCP endpoint (rmcp) exposing `list_characters`, `get_character`, `get_snapshot`, `diff_snapshots` — Done when: an MCP client lists and calls these tools.
- [x] **P1.7** CI: build and push the server image to GHCR on `main` — Done when: the image is in GHCR with the commit SHA tag. ✅ 2026-12-15 — 3901962, workflow `.github/workflows/image.yml` run 49515204729: pushed `ghcr.io/sathyabhat/poe-agent-server:3901962233f17e3e23a7d2bf611410977ecbbf1d` (index digest sha256:4889ee85…a586) and `:latest`. Wraeclast pulled it without logging in, since the package is public like the repo. The OCI revision label matches the SHA, the binary starts (and exits on the missing `API_TOKEN`), and `/bin/sh` is there for `credential_process`. Dokploy still builds from source; switching the compose file to the GHCR image is part of P1.8
- [/] **P1.8** Deploy to Wraeclast: register the compose app in Dokploy pointing at the `poe-agent` repo, with env vars (DB, Bedrock, auth token, Discord webhook) — Done when: the health endpoint returns 200 from the desktop over the chosen network path. Decided 2026-12-15 by Sathya: Tailscale only for now, at `https://wraeclast.bishop-bass.ts.net/poe-agent/` through Traefik (router on `websecure`, Tailscale cert resolver, `stripprefix`). Registration, env and the Bedrock mounts were done in P1.4, P2.10 and P2.6. Deployed in a0f7d66 (Dokploy deploy 3YJ5teLIEqPucyn80y8Qd). From Wraeclast, `/health` returns 200; `/api/v1/status` returns 401 with no token or a wrong one and 200 with the right one; `/api/v1/patches` lists the stored posts. Postgres stays off `dokploy-network` and still gets no response from it. ⛔ waiting: Sathya to run the desktop check from hellforge (no SSH from Wraeclast): `curl.exe -s -w "%{http_code}" https://wraeclast.bishop-bass.ts.net/poe-agent/health`. Compose still builds from source rather than pulling the GHCR image; see P1.8a
- [ ] **P1.8a** Deploy the GHCR image instead of building on Wraeclast (`image: ghcr.io/sathyabhat/poe-agent-server:${IMAGE_TAG}`, deployed once the image workflow has pushed that SHA, for example by having the workflow call `compose.deploy`) — Done when: a push deploys the image tagged with its commit SHA without a build on Wraeclast.
- [ ] **P1.9** Desktop: PoB2 builds-folder watcher that uploads a snapshot on save, plus pasting a PoB code in chat — Done when: saving in PoB2 creates a new snapshot version on the server.
- [ ] **P1.10** Desktop: chat UI on the GPUI spike, with the orchestrator connected to the server's MCP tools and one Strands session per character — Done when: asking to summarise a tracked build returns stats read from its latest snapshot.
- [/] **P1.11** Desktop: character list and switching, with active/retired status — Done when: switching characters changes the chat session and its context. Partly done 2026-12-16: the sidebar lists characters with several builds each, and switching opens the build. Characters are saved locally in `characters.json`. Active/retired status and the per-character chat session are not built, so the Done-when check is still open. 2026-12-19: switching characters now changes the chat's context. The first message after a switch carries the character's gear, skills, resistances and guide advice. It is still one chat session for all characters. The sidebar shows `<character> (<guide>)`, and the first PoB added to a character named after its guide's class renames it to the PoB's ascendancy, since guide files can carry a placeholder such as `Witch3`
- [ ] **P1.12** Server: authenticated endpoint that adds or updates a character from a pasted PoB code and stores a snapshot — Done when: posting a PoB code creates the character and a snapshot with its entities.
- [/] **P1.13** Desktop: patch news view listing recent patch posts, newest first, with each post's summary (areas, buffs, nerfs, reworks, fixes, `[L<n>]` links to raw lines) and parse report, read from the server so the client never calls the model for patch notes (changed 2026-12-14 from a client-side cache) — Done when: the client lists the 1.0.0 hotfix posts and opening one shows its full summary with every line covered. Partly done 2026-12-16: the Patches page lists posts newest first, shows each summary grouped by area with the raw line and `L<n>`, and checks for new posts through `POST /patches/run`. The server address and token come from a welcome screen and a Settings page, with the token in the system credential store. The parse report is not shown, so the Done-when check is still open. 2026-12-19: seen listing the live server's 1.0.0 hotfix posts. That exposed a counting bug: a fix the extractor marked as a buff counted as a buff too, so Hotfix 4 showed 7 buffs and listed none. Buffs and nerfs are now counted by group on the server and the client (dd03919). Notices can be dismissed, and a count of one reads "1 Nerf"
- [/] **P1.14** Chat: look up game facts the model may not know, so it answers about new gems and items instead of saying it doesn't recognise them — Done when: asking about Soulrend and Soul Extraction on the Lich build answers from looked-up data, with the tool calls shown.
  - [/] **P1.14a** `lookup_wiki` tool on poe2wiki.net's MediaWiki API — Done when: a lookup by in-game name returns the page's description and infobox, with mocked tests and a live check. Partly done 2026-12-19 (f907f2f): `poe-sources::wiki` tries the exact title, then without spaces, then sentence case, then search, so "Soul Rend" finds "Soulrend". The live check passes. Not yet seen answering in the app's chat
  - [/] **P1.14b** `lookup_poe2db` tool on poe2db.tw for exact numbers: per-level gem stats, cast time, requirements, base type stats. poe2db has no API, so it scrapes the page's stats block; `robots.txt` allows these pages and its content is CC BY-NC-SA — Done when: looking up Soulrend returns its tags, cast time and level 1 to 20 damage, with tests against a saved page and a live check. Partly done 2026-12-19: `poe-sources::poe2db` parses the item popup and the level table with `scraper`, tested against trimmed saved pages for a gem (Soulrend), a base type (Rending Staff) and a unique (Kalandra's Touch). The live check passes. A page with no item popup is an error, so a poe2db layout change fails loudly. Soulrend's full result is about 3 KB. Not yet seen answering in the app's chat
- [ ] **P1.15** Desktop chat layout: cut the wasted whitespace. In a maximised window (screenshot 2026-12-19), the message column is about a third of the window width, centred between wide empty margins, and the top of the latest user message is clipped under the header — Done when: on a maximised window the message column grows with the window up to a readable line length, and no message is clipped under the header.
- [ ] **P1.16** Chat: start a new conversation, so the context doesn't keep growing across turns — Done when: after starting a new conversation, the next turn sends none of the earlier history (input and cache tokens drop back to a first-turn level) and still carries the active character's context.
- [ ] **P1.17** Chat: show a summary of each tool call's result. Tool lines currently read only `Tool lookup_wiki {"name":"Soulrend"}: ok` — Done when: each tool line shows a one-line summary of what came back (for example the matched page title, or the error for a failed lookup), with the full output available on demand.
- [ ] **P1.18** Chat: improve the agent's system prompt (`SYSTEM_PROMPT` in `apps/desktop/src/worker.rs`) so answers to build questions are better — Done when: a fixed set of sample questions on the Lich build (for example single-target damage, Soulrend vs Soul Extraction, resistances, a gear upgrade) is answered with the old and new prompts, and Sathya rates the new answers better.

## Phase 2 — Patch impact

- [x] **P2.1** `poe-sources`: patch-notes and hotfix fetcher using the pathofexile2.com community posts JSON API (`/internal-api/community/posts?sort=new&tags[]=patch-notes`, then `/posts/{id}`), deduped by post id and content hash, behind a trait, failing loudly on an unexpected response shape — Done when: it finds the last three patch posts and doesn't re-fetch unchanged ones. ✅ 2026-12-13 — 5401f45, CI run 49086573096; live test found Hotfix 7, 6 and 5, and a second fetch classified all three as unchanged
- [x] **P2.2** Section splitter over the post's ProseMirror document (headings → sections, list items → change lines), with a parse report (sections read, nodes skipped) — Done when: running it on the last major patch gives a parse report that accounts for every section. ✅ 2026-12-13 — d712657, CI run 49087128054; 1.0.0 notes: 67 sections, 2007 change lines, 34 notes, 13 skipped (11 image, 2 empty), all accounted for
- [x] **P2.3** Change extraction with Haiku structured output into `PatchChange` — Done when: a hand-labelled sample of 30 lines extracts with ≥90% correct entity and direction. ✅ 2026-12-13 — 63d6ebf, CI run 49098374250; labels reviewed by Sathya; 5 live runs scored 30, 28, 29, 29 and 30 of 30 (`cargo test -p agent --test patch_extract_eval -- --ignored`). The prompt was tuned on this sample
- [ ] **P2.4** Match changes to the entities of each active build, if any are defined, then write impact notes with Sonnet — Done when: a known nerf to a gem in one fixture build is flagged for that build only, and a run with no builds produces the summary alone without errors.
- [ ] **P2.5** Discord webhook notifier: one message per patch with the change summary and parse report, plus per-build impact when builds are defined — Done when: a test patch posts to the dedicated channel, both with no builds and with one.
- [/] **P2.6** Scheduler: check once every 6h (changed 2026-12-15 by Sathya from 24h), plus an on-demand trigger (authenticated server endpoint), and run the pipeline on new posts — Done when: two scheduled runs and one on-demand run on Wraeclast produce no duplicate notifications. ⛔ waiting: code deployed in d2d5d04 (Dokploy deploy SynkzoSWubktZGGAxv7cY). Scheduled run 1 at 2026-12-15 09:31:47 UTC and manual run 2 at 09:32:39 UTC each fetched 10 unchanged posts with 0 model calls and 0 notifications. With the 6 h interval the second scheduled run is due 2026-12-15 15:31 UTC; check `GET /api/v1/patches/runs` and `patch_notifications` for duplicates after it. Posts processed before P2.6 (the 12 from P2.10) have no outbox rows, so they won't be notified when P2.5 lands
- [ ] **P2.7** (if P0.5 succeeds) Before/after PoB diff on PoB version bumps, added to impact notes — Done when: an impact note includes a numeric DPS/EHP change.
- [ ] **P2.8** MCP tool `get_patch_changes(character?)` and asking about it in chat — Done when: "how did the last patch affect me?" answers from stored notes.
- [x] **P2.9** Patch summary: group the extracted changes by area (skills, supports, ascendancies, items, mechanics), with buffs, nerfs and reworks called out, and include the parse report. It needs no builds — Done when: the summaries of the eight 1.0.0 hotfix posts cover every section the parse report read, and each listed change links back to its raw line. (Changed 2026-12-14 from the 1.0.0 notes, which are too large to run routinely.) ✅ 2026-12-14 — 52d33a7, CI run 49246916659; live run on the eight 1.0.0 hotfix posts: 33 of 33 lines summarised, every section covered, each item tagged with its line number and listed with its raw line; about 14 s for all eight posts with Haiku at low effort

- [x] **P2.10** Server: run the patch pipeline (fetch, split, extract, summarise) and store each post, its changes, its summary and its parse report in Postgres, keyed by post id and content hash so unchanged posts aren't re-extracted. Authenticated endpoints list posts newest first and return one post's summary — Done when: after a run on the 1.0.0 hotfix posts, the list endpoint returns them, each summary covers every line, and a second run makes no model calls. ✅ 2026-12-15 — d332fa8, Dokploy deploy hxei4X4dpw_Z7bkeUyc3G; live run on Wraeclast (`POST /api/v1/patches/run?limit=12`, Haiku at low effort with credentials from the read-only mounted IAM Roles Anywhere helper, cert and key): 12 posts fetched and summarised in 36 s with 13 model calls, including all eight 1.0.0 hotfix posts (33 of 33 lines). `GET /api/v1/patches` lists them newest first; for each hotfix post `GET /api/v1/patches/{id}` shows complete coverage, an `[L<n>]` reference and a raw line for every change line. A second run fetched 12, found 12 unchanged and made 0 model calls. The ignored live-Postgres test (`live_patch_run_stores_lists_and_skips_unchanged_posts`, on a throwaway postgres:18) also covers re-extracting an edited post and retrying an incomplete one

## Phase 3 — Market and loot filter

- [ ] **P3.1** poe.ninja PoE 2 price collector (hourly) into `PriceSnapshot` — Done when: 24h of snapshots are stored for the current league.
- [ ] **P3.2** Price movers and watchlist job, filtered by farming strategy, with a daily Discord digest — Done when: the digest lists the top movers with their price change.
- [ ] **P3.3** Trade API client: rate-limit-aware (`X-Rate-Limit-*`), identifying User-Agent, cached — Done when: a burst test never goes over the limit and backs off on 429.
- [ ] **P3.4** Desktop: Ctrl+C item hotkey that parses item text, price-checks it, and says if it upgrades a tracked character — Done when: copying a rare in game shows a price range and an upgrade verdict.
- [ ] **P3.5** `filter`: parse a NeverSink/FilterBlade `.filter` and prepend agent rule blocks — Done when: the merged filter loads in game with no errors and agent rules take precedence.
- [ ] **P3.6** Desktop: watch the FilterBlade export, fall back to NeverSink's GitHub release, and write `NeverSink+Agent.filter` to `Documents\My Games\Path of Exile 2\` — Done when: a new FilterBlade export produces an updated merged file automatically.
- [ ] **P3.7** Agent rules: generate them from each character's upgrade bases, craft targets, and watchlist items — Done when: a watchlist item that NeverSink hides is shown by the merged filter.

## Phase 4 — Upgrades and crafting

- [ ] **P4.1** Game-data refresh from the PoB2 repo data (mods, bases, tiers, weights), versioned by patch — Done when: mod lookup for a given base and item level matches poe2db for a sample of 10 bases.
- [ ] **P4.2** Weak-slot detection per snapshot (low tiers, low item level, uncapped resistances after −60%, mixed life/ES) — Done when: the fixture builds produce the expected weak slots.
- [ ] **P4.3** Upgrade search: build a trade query per weak slot within a budget — Done when: it returns candidate items for a chosen slot.
- [ ] **P4.4** Rank candidates by headless PoB change per Divine (depends on P0.5) — Done when: the ranked list shows the DPS/EHP change and price for each item.
- [ ] **P4.5** Crafting calculator: mod probabilities and expected cost from live prices — Done when: the expected cost for a sample craft is within the range of a manual calculation.
- [ ] **P4.6** CraftAdvisor and BuildAdvisor split into agents-as-tools, if the single orchestrator's prompt has grown too large — Done when: routing tests send each query type to the right specialist.

## Backlog (blocked or deferred)

- [ ] **B1** Stash scanning — ⛔ blocked: needs GGG OAuth (registration closed).
- [ ] **B2** Online item-filter sync via `account:item_filter` — ⛔ blocked: needs GGG OAuth.
- [ ] **B3** Discord chat bot.
- [ ] **B4** PoE 1 support.
- [ ] **B5** In-game overlay (depends on P0.6).
