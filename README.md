# APK:plugin:MILAN

**Documentation:** [Manual](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/MANUAL.md) · [Contracts](Documentation/%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md) · [Character](Documentation/%F0%9F%8F%9BPhilosophy/CHARACTER.md) · [Development ideas](Documentation/%F0%9F%92%A1Notes%20and%20Ideas/DEVELOPMENT-IDEAS.md)

AVB / Milan AVDECC discovery, one container — one of the four holding NET_RAW (with PTP, PING and the discovery engine), and it holds nothing else.

**Wiki:** [Documentation/README.md](Documentation/README.md) — principles, architecture, delivery.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — no Dockerfile: it `extends:` the `plugin-host` service in `PODS/POD.THICK/DISCOVERY.Engine/Docker/plugin-base.yml` and runs one binary from the shared `apk-plugins:local` image (target `plugins` of `DISCOVERY.Engine/Docker/Dockerfile`, which gives `apk-milan` the file capability `cap_net_raw+eip`) |
| **Container** | `Plugin-MILAN`, compose project `apk-audio`, `network_mode: host`, `cap_add: [NET_RAW]` |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.audio.Docker.PLUGIN.audio.MILAN.git) — crate `apkaudio-milan` (a member of the `DISCOVERY.Engine/SRC` workspace), bins `apk-milan` (the container), `avdecc-probe` and `avdecc-identify` (CLI tools); bus token `avb` |
| **Profile** | `l2` |
| **Talks to** | the broker; raw Ethernet (EtherType `0x22F0`, AVDECC multicast MAC `91:E0:F0:01:00:00`) on every interface |

Was a thread in the old orchestrator's discovery worker, inside a process that held NET_RAW/NET_ADMIN/NET_BIND_SERVICE for every hunter. Now it holds `NET_RAW` alone — the AVDECC group is joined with `PACKET_ADD_MEMBERSHIP`, which needs no `NET_ADMIN`. Moved into its own container by PLAN-3316.01.

## What runs

`src/bin/apk-milan.rs` is one line: `apk_plugin_runner::main!(token = "avb", …, run = [run_listen_agent])`.
`run_listen_agent` (`src/lib.rs`):

1. opens an `AF_PACKET` socket (`src/capture.rs`) and joins the AVDECC group on
   every Ethernet interface, carrier or not, so a cable plugged in later just
   works;
2. sends one ADP `ENTITY_DISCOVER` per interface at startup — the Layer 2 twin
   of an mDNS query;
3. listens for `ENTITY_AVAILABLE` / `ENTITY_DEPARTING` (`src/adp.rs`), and
   expires an entity on its own `valid_time` (floored at 10 s);
4. every 30 s publishes an `AgentCounters` sample (`framesSeen`,
   `entitiesSeen`), restates every known entity and restates its own agent state.

If capture cannot start (no `CAP_NET_RAW`, no capturable interface) it says
`unavailable` with the reason (`capture::explain_error`), restates that every
30 s and retries the capture — it does not return, so the runner does not exit
the container into a restart loop (LOOSE-milan-205-221).

**ADP only.** It does not enumerate descriptors (AECP `READ_DESCRIPTOR`), reserve
streams (SRP) or connect them (ACMP): a discovery tool does not change network
state as a side effect of looking. It does not claim Milan compliance from the
announcement — `milan_assessment` (`src/adp.rs`) says what ADP can and cannot
show.

## One entity, one topic, one JSON document — and none of it is kept

```
APK.audio/System/Protocols/avb/Device/{entity_id}   ← one JSON object
```

Everything the ADP announcement carries is in that document — entity id, MAC,
OUI and vendor, entity model, every capability field (decoded and raw hex),
talker/listener counts, gPTP grandmaster and domain, configuration, identify
control and interface indexes, association id, `available_index`, `valid_time`
— plus what this agent adds: the interface it was heard on, the Milan
assessment, `online_since`, and `presence_topic`. It used to be twenty topics,
each rewritten on every heartbeat. It is keyed by entity id because ADP carries
no name.

It goes out at **QoS 0 with the retain flag clear**: the broker does not store
it, does not queue it and does not persist it. **Stopping is the retraction.**

| | |
|---|---|
| A heartbeat that changes nothing | writes nothing (`available_index` climbs every heartbeat, so it is left out of the comparison) |
| Anything that does change | is said at once |
| A fresh subscriber | has the document within the 30 s restate |
| A device that leaves | stops being restated; nothing to clear |

Other topics:

| Topic | Kept? |
|---|---|
| `APK.audio/System/Protocols/avb/Agent/state` (+ `agent_state` leaves) — `listening` on the named interfaces, or `unavailable` with a reason | no — restated every 30 s |
| `APK.audio/System/Counters/apkaudio-AVB-Milan` — `AgentCounters` sample | no — every 30 s |
| `APK.audio/Discovery/avb/{deviceId}` presence | retained (`apk_plugin_runner::presence`) |
| `APK.audio/System/Protocols/avb/config`, `/status`, `/host`, `incoming/…`, `outgoing/selftest` | as the runner sets them |

There is no retained `presence_topic` leaf under the device any more: the link
rides inside the document. Presence itself (`Discovery/avb/{id}`) and the
`config.ini` publication belong to `apk-plugin-runner` and are shared with every
plugin.

`nothing_this_agent_publishes_is_kept` enforces this at the source — no direct
publish call in the crate; every one is the runner's `unkept::say`. The document's
shape is golden: `SRC/vectors/device_document.json` (frame, topic, every key),
pinned by `the_device_document_is_golden`.

## CLI tools (in the image, without the file capability — run them with `sudo` on a host)

* `avdecc-probe [iface]` — listens for 30 s with no broker and gives a verdict,
  including the negative one, and prints every AVTP subtype it hears.
* `avdecc-identify [--list] [match] [--seconds N]` — **writes to a device**:
  sends AECP `IDENTIFY` to blink its LED (`src/aecp.rs`, `src/identify.rs`).
  With no target it acts only when exactly one entity is present, retries with
  the same sequence id, and always turns the blink back off, Ctrl-C included.

## Configuration — `SRC/config.ini`

Compiled into the binary; `APK_PLUGIN_CONFIG=<file>` overrides it.

| Key | Value | Read by |
|---|---|---|
| `enabled` | `true` | the runner's config publication |
| `multicast_mac`, `ethertype` | `91:E0:F0:01:00:00`, `0x22F0` | published only; the code uses its own constants (`src/adp.rs`, `src/capture.rs`) |
| `presence_protocols` | `avb` | `apk_plugin_runner::presence` |
| `presence_inactive_after_s` | `186` (3 × ADP's 62 s maximum `valid_time`) — the backstop behind `ENTITY_DEPARTING` and expiry | `apk_plugin_runner::presence` |

## Build, run, test

```sh
cd PODS/POD.THICK/DISCOVERY.Engine/SRC && cargo test -p apkaudio-milan
COMPOSE_PROFILES=l2 docker compose -f 'PODS/POD.THICK/PLUGINS/PLUGIN.MILAN/Docker/docker-compose.yml' up -d --build
```

The self test (`src/self_test.rs`, module `avb`) checks that the self-test
topics build, `config.ini` names the module, an ADP discover frame is the
documented length and a MAC/OUI renders; at device depth, that a capturable
interface exists. Last checked 2026-10-30: `cargo test -p apkaudio-milan` — 27
passed.

## Philosophy

What this code actually does, and where it does it.

* **Look, do not touch.** The agent speaks ADP only; SRP, ACMP and descriptor
  enumeration are left out because they change network state — `src/lib.rs`.
  The one write (`IDENTIFY`) lives in a separate CLI with guards — `src/aecp.rs`,
  `src/bin/avdecc-identify.rs`.
* **Least privilege.** `NET_RAW` alone, as a file capability on one binary; the
  group is joined with `PACKET_ADD_MEMBERSHIP` so no `NET_ADMIN` —
  `src/capture.rs`, `Docker/docker-compose.yml`.
* **Refusal over fabrication.** Milan compliance is assessed, not asserted;
  counts are reported where the descriptor tree is not fetched —
  `milan_assessment`, `src/adp.rs`.
* **One entity, one message.** A whole document per entity, compared without the
  heartbeat counter so a steady device writes nothing — `src/lib.rs`.
* **Discovery is not kept; stopping is the retraction.** QoS 0, no retain, a
  30 s restate, the runner's `unkept::say` — `src/lib.rs`, enforced by a test.
* **Say whether you can see the network.** The agent states `listening` or
  `unavailable` with a reason instead of letting a config's presence imply
  health — `publications_of`, `src/lib.rs`.
* **A negative result is a diagnosis.** `avdecc-probe` reports what it listened
  on and that it heard nothing — `src/bin/avdecc-probe.rs`.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*

<!-- wiki:smoke -->
**Smoke test** — ✅ PASS 2/2 since 2026-10-30 14:35 EDT — [results](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md)
<!-- /wiki:smoke -->
