# PLUGIN.MILAN delivery

← [Publishing](INDEX.md) · [Repo README](../../README.md)

## Built

No Dockerfile here. `apk-milan` is one binary in the shared plugin image `apk-plugins:local`, built
from the `DISCOVERY.Engine/SRC` Cargo workspace (this crate is a member, `apkaudio-milan`):

```sh
docker build -f PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile --target plugins -t apk-plugins:local .
```

That stage runs `setcap cap_net_raw+eip /usr/local/bin/apk-milan`. `avdecc-probe` and
`avdecc-identify` ship in the same image without the capability.

## Tested

By hand: `cd PODS/POD.THICK/DISCOVERY.Engine/SRC && cargo test -p apkaudio-milan` (29 tests,
including `nothing_this_agent_publishes_is_kept` and the golden `the_device_document_is_golden`),
or `cargo test` in `SRC/` (its `.cargo/config.toml` patches the local runner, contracts and MAC_LOOKUP).
`COMPOSE_PROFILES=l2 docker compose -f PODS/POD.THICK/PLUGINS/PLUGIN.MILAN/Docker/docker-compose.yml config -q`
checks the compose. On push, `.github/workflows/ci.yml` runs the SDK's `plugin-ci.yml@sdk-v0.9`. At run time the runner answers
`outgoing/selftest_run` for module `avb`.

## Shipped

`Docker/docker-compose.yml` `extends:` `plugin-host` in `DISCOVERY.Engine/Docker/plugin-base.yml`
and is `include:`d by `DISCOVERY.Engine/Docker/docker-compose.yml` into compose project `apk-audio`.
It starts on any node whose `COMPOSE_PROFILES` (or DockTor's `APKAUDIO_PLUGIN_ROLES`) names `l2`,
as container `Plugin-MILAN` with host networking. DockTor's
`PODS/POD.manager/MANAGER.Docktor/K8/up-stack.sh` rebuilds one stack.

It lands on the node's broker, not on a website: there is no live URL. Its entities show in the
web UI's Discovered view and its hunter under Protocols.

## Not automated

* No CI builds or tests this crate — the root `.github/workflows/ci.yml` only FTPS-deploys the site.
* The image is built locally on each node; nothing publishes `apk-plugins` to a registry.
* Commits here are pushed by `.apk.scripts/deploy_all.py` with every other submodule; no release tags.

## Delivered from the 2026-10-30 audit
- **Release tag `milan-v0.1.0`** — pushed 2026-10-31 with the owner's go-ahead.

The crate ships as `apk-milan` in the shared plugin image `apk-plugins:local` (DISCOVERY.Engine), container `Plugin-MILAN`.

- **One bus-client constructor, no local say** — `run_listen_agent`'s hand-built `MqttOptions` + credentials + `broker_backoff::drain` became `apk_plugin_runner::session::Session::new("avb", "listen").capacity(32).spawn_drained()`; the local `say` / `publications_of` / `report` / `restate_state` are deleted in favour of `apk_plugin_runner::unkept::{say, report, publications_of, restate}`; `device_topic` uses the contract's `topics::protocols`. The unkept source test now asserts no direct publish call at all. `cargo test` (29 passed). Standalone builds need the next SDK tag (runner `session`/`unkept`); the monorepo gets them through the engine `[patch]`.
- **CI pinned to the SDK tag** — `.github/workflows/ci.yml` → `plugin-ci.yml@sdk-v0.5`, the tag the Cargo deps use. Standalone CI of the compose needs the next SDK tag (it carries `plugin-volumes.yml`).
- **Golden `avb/Device` document** — `SRC/vectors/device_document.json` (one ENTITY_AVAILABLE frame in hex, its topic, the full document, `schema_version` 1), pinned by `the_device_document_is_golden`; consumers (NMOS bridge, NetBox sync) can check their reading against the file. Passed.
- **Probe / identify setup in the library** — `join_capture(only)` (open + enumerate + join, with the refused interfaces returned) and `listen_for(socket, window, f)` in `src/lib.rs`; `start_capture` is built on `join_capture`; `avdecc-probe` and `avdecc-identify` use them (identify no longer opens a second socket and rejoins by hand). Both bins build.
- **MAC spelling from LIB.MAC_LOOKUP** (handoff from W03-libs, LIB.MAC_LOOKUP IMPROVEMENTS #4) — `adp::format_mac` and the sighting's MAC are `apkaudio_maclookup::Mac::from_octets(..).to_string()`; `parses_an_entity_available_announcement` still sees `00:1B:92:0A:1B:2C`. Standalone needs the repin after `maclookup-v0.2.0` (handoff line 94).
- **Shared plugin volumes** — the copied `apk-audio-logs` / `mac-lookup-cache` block became `include: ../../../DISCOVERY.Engine/Docker/plugin-volumes.yml`; `docker compose … config -q` passes.
- **Sibling-path compose / engine-built image** — Kept by design: the house plugin pattern (reason in PRINCIPLES "Kept by design").
- **Document shape versioning** — delivered with the golden vector (`schema_version`); publishing crate release tags is **Needs owner** (still in the audit).
- **Shared crates by published tag** — `apkaudio-maclookup` repinned from `rev = "7ba39dd…"` to `tag = "maclookup-v0.2.0"` (published by W03); a standalone `git archive HEAD` build runs `cargo test` green against the GitHub tags, and the workspace `cargo test -p` still passes.
- **SDK repinned to `sdk-v0.7`** (3f4e23f) — `SRC/Cargo.toml` takes the runner and contracts, and `.github/workflows/ci.yml` calls `plugin-ci.yml`, at the same tag; it ships `docker/plugin-volumes.yml`, so plugin CI's standalone compose check resolves. Verified 2026-10-31: `git archive HEAD` alone, `cargo test` against GitHub — 29 pass; plugin-ci's compose step reproduced (`plugin-base.yml` + `plugin-volumes.yml` from `sdk-v0.7`, `docker compose config -q`) passes.
- **SDK `sdk-v0.9`** (PLAN-3432.01) — `SRC/Cargo.toml` takes the SDK at `tag = "sdk-v0.9"`; `.github/workflows/ci.yml` calls `plugin-ci.yml@sdk-v0.9`; LIB.MAC_LOOKUP at `maclookup-v0.3.0` (each released on `sdk-v0.9`). Verified 2026-10-31: the tree alone (`git archive`, no `.cargo` patch) against GitHub, `cargo test --workspace --locked` in `SRC` — 29 pass; one `apkaudio-contracts` in the lock.

## Delivered 2026-11-11 – 2026-11-12

From this repository's own commits (the commit message is the record):

- pin sdk-v2.4 and the providers re-released on it (ROAD-3731: contracts 2.4.0 published) (`d9a8ad3`)
- ROAD-3731: error/warn prints go through apk_plugin_runner::elog! (6 lines) so they reach System/Log/<token>/<level> (`928f1fd`)

## Releases
- **Released `2.0.0`, tag `v2.0.0`** (2026-11-01, ROAD-3452, the owner's V2) — on `sdk-v2.0` (contracts 2.0.0); every manifest says 2.0.0; GitHub release `v2.0.0`.
