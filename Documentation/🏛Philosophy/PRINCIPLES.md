# Principles PLUGIN.MILAN keeps

Each rule below is kept by the code it points at; where the code breaks one, it says so.
Ecosystem rules are not copied here — see the root [Doctrine](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Doctrine.md),
[Refusal over fabrication](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Refusal%20over%20fabrication.md) and
[Dockers](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Dockers/readme.Dockers.md).

← [Philosophy](INDEX.md) · [Repo README](../../README.md)

| Principle | Kept by |
|---|---|
| **Look, do not touch.** Discovery speaks ADP only — no AECP enumeration, no SRP, no ACMP — because those change network state. | crate header, [`SRC/src/lib.rs:1-45`](../../SRC/src/lib.rs); the one write (AECP `IDENTIFY`) is a separate CLI, [`src/bin/avdecc-identify.rs`](../../SRC/src/bin/avdecc-identify.rs), that always turns the blink off, Ctrl-C included (`signal_hook_lite`, line 186). |
| **Least privilege.** `NET_RAW` alone, as a file capability on one binary; the AVDECC group is joined with `PACKET_ADD_MEMBERSHIP`, never promiscuous mode, so no `NET_ADMIN`. | [`capture.rs:17-24`, `:171`](../../SRC/src/capture.rs); `cap_add: [NET_RAW]` in [`Docker/docker-compose.yml`](../../Docker/docker-compose.yml); `setcap cap_net_raw+eip /usr/local/bin/apk-milan` in `DISCOVERY.Engine/Docker/Dockerfile`. |
| **Refusal over fabrication.** Milan compliance is assessed from what ADP can show, never asserted; stream counts are reported, the descriptor tree is not invented. | `milan_assessment`, [`adp.rs:337`](../../SRC/src/adp.rs). |
| **Discovery is not kept; stopping is the retraction.** Every publish is QoS 0, retain clear, through one function; the picture is restated every 30 s and a device that leaves simply stops being said. | the runner's `apk_plugin_runner::unkept::say` (imported in [`lib.rs`](../../SRC/src/lib.rs)); `restate_known`; test `nothing_this_agent_publishes_is_kept` (no direct publish call). |
| **One entity, one message.** A whole JSON document per entity, compared without `available_index` so a steady heartbeat writes nothing. | `entity_document`, `lib.rs:487`; the comparison in `handle_entity`, `lib.rs:457`. |
| **Unreachable is dead.** An entity expires on its own `valid_time` (floored at 10 s) or on `ENTITY_DEPARTING`; presence goes offline after 186 s unseen. | `expire`, `lib.rs:537`; `MIN_VALID_SECS`, `lib.rs:107`; `presence_inactive_after_s` in [`SRC/config.ini`](../../SRC/config.ini). |
| **Say whether you can see the network.** The agent states `listening` on named interfaces or `unavailable` with a reason, rather than letting a config's presence imply health. A host that cannot capture keeps saying `unavailable` every 30 s and retries; it does not return into a restart loop (LOOSE-milan-205-221). | the retry loop in `run_listen_agent`; the runner's `unkept::report` / `publications_of`. |
| **A negative result is a diagnosis.** The probe reports what it listened on and that it heard nothing. | [`src/bin/avdecc-probe.rs`](../../SRC/src/bin/avdecc-probe.rs). |

| **The document is a contract.** The `avb/Device/<entity>` document is golden — frame, topic and every key in `SRC/vectors/device_document.json` (`schema_version` 1); a rename fails `the_device_document_is_golden` until bumped and regenerated on purpose. | [`SRC/vectors/device_document.json`](../../SRC/vectors/device_document.json); `lib.rs` tests. |
| **One MAC spelling.** `adp::format_mac` is `apkaudio_maclookup::Mac::from_octets(..).to_string()`, the spelling every plugin shares. | [`adp.rs`](../../SRC/src/adp.rs) |

## Kept by design

* **The build is the pod's, not this repo's.** `Docker/docker-compose.yml` `extends:` `DISCOVERY.Engine/Docker/plugin-base.yml` and includes `plugin-volumes.yml` beside it; the crate builds as a member of the engine workspace, whose `[patch]` points the SDK tag and the MAC_LOOKUP rev at local paths (`.apk.scripts/plugin_standalone.py` docstring). One image, one lockfile, one base service for every plugin; a standalone `git archive` still builds against the SDK tag. A private Dockerfile here would be the copy that drifts.

## Where the code bends a rule

* `multicast_mac` and `ethertype` in `config.ini` are published but not read: the code uses its own
  constants (`adp.rs:47`, `:50`). They are wire constants, which the no-hard-coded-lists rule allows,
  but the config keys are display-only.
* A capture error *after* listening started (`lib.rs:276`) still returns, and the runner exits 70. That is
  deliberate — a socket that dies mid-run is transient — but it is a restart, not a statement.
