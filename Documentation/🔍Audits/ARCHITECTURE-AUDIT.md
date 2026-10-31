# 🔍 Architecture audit — PLUGIN.MILAN (2026-10-30)

Audited against the APK.audio multi-repo architecture standard: coupling, boundaries, duplication, contracts.
← [Audits](INDEX.md) · Improvements: [🛣Roadmap/IMPROVEMENTS.md](../%F0%9F%9B%A3Roadmap/IMPROVEMENTS.md)

## Bounded context
AVB / Milan AVDECC discovery at Layer 2 (AF_PACKET): ADP advertisements and AECP queries/identify, published under bus token `avb`. Rust, ~2.6 k lines; three binaries (`apk-milan` agent, standalone `avdecc-probe` and `avdecc-identify`). Sampled: `Cargo.toml`, `config.ini`, compose, CI, `lib.rs`, `capture.rs`/`adp.rs`/`aecp.rs` headers, both CLI bins, `self_test.rs`, test inventory.

## Context map
| Talks to | How (topic / endpoint / file / import) | Relationship |
|---|---|---|
| APK.plugin.SDK | `apk-plugin-runner`, `apkaudio-contracts` at `tag = "sdk-v0.5"`; `main!(token = "avb", …)` | Customer of a versioned Shared Kernel |
| LIB.MAC_LOOKUP | `apkaudio-maclookup` git dep pinned by `rev` | Customer (versioned) |
| Bus | `APK.audio/System/Protocols/avb/Device/{entity_segment}` QoS 0, not retained, restated (`device_topic`, contract `topics::protocols`); presence via `apk_plugin_runner::presence` | Published Language |
| DISCOVERY.Engine | compose `extends: ../../../DISCOVERY.Engine/Docker/plugin-base.yml`; built in the Engine's `plugins` image | Customer, by sibling path |
| Network | raw Ethernet, `CAP_NET_RAW` (`capture.rs`) | infrastructure |

## Scorecard
| Category | Score (0–3) | Finding |
|---|---|---|
| Coupling & Cohesion | 2 | Code depends only on tagged/pinned git crates; deployment depends on a sibling repo's compose file and Dockerfile. |
| Boundary Integrity | 3 | Wire parsing (`adp.rs`, `aecp.rs`) and socket (`capture.rs`) are separate modules; the MQTT client and every publish come from the runner (`Session`, `unkept::say`). |
| Duplication Control | 3 | No local client, `say` or state helpers (runner's); MAC spelling from LIB.MAC_LOOKUP; the CLI tools share `join_capture`/`listen_for`; volumes from `plugin-volumes.yml`. |
| Testing & Contracts | 3 | 29 tests incl. a golden `avb/Device` document vector (`SRC/vectors/device_document.json`) and the self-test round-trip; CI pinned to `plugin-ci.yml@sdk-v0.5`. |
| Change management | 2 | Deps and CI pinned (`sdk-v0.5`, MAC_LOOKUP `rev`); the document carries a `schema_version` in its golden vector; no release tags (publishing needs the owner). |
Score key: 3 meets the standard · 2 minor gaps · 1 significant gaps · 0 absent / violated.

## Findings
1. **Good — identity is the entity id, never IP.** Device topics are keyed by the AVDECC entity id (EUI-64) segment (`lib.rs:134` `device_topic()`; test topic `…/avb/Device/00_0A_92_FF_FE_01_56_A3`).
2. **Good — deliberate retention policy.** `say()` (`lib.rs:128`) publishes QoS 0, not retained, and `restate()` re-says known entities, so an unracked device is not asserted by a stale retained copy; `config.ini` `presence_inactive_after_s = 186` is a tunable, not code.
3. **Good — layer separation in the protocol.** `adp.rs` and `aecp.rs` are pure parsers with their own tests; `capture.rs` owns the AF_PACKET socket.
4. **Open — no release tags.** The crate is `0.1.0` with no git tags. **Needs owner:** tag and push releases (agents may not publish tags).

- **Needs owner — `maclookup-v0.2.0`.** `apkaudio-maclookup` stays on `rev = "7ba39dd…"` until the owner pushes LIB.MAC_LOOKUP and publishes that tag; then repin (W03 handoff). Workspace builds get the new `Mac` API through the engine `[patch]` today.

Delivered items are recorded in [🌍Publishing/DELIVERY.md](../%F0%9F%8C%8DPublishing/DELIVERY.md#delivered-from-the-2026-10-30-audit).
