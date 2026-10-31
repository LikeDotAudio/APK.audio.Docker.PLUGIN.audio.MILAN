# PLUGIN.MILAN architecture

How to run it, and how an AVDECC frame becomes a document on the bus.

← [Manual and Artifacts](INDEX.md) · [Repo README](../../README.md)

## Use

```sh
cd PODS/POD.THICK/DISCOVERY.Engine/SRC && cargo test -p apkaudio-milan   # 29 tests, incl. the golden avb/Device document
COMPOSE_PROFILES=l2 docker compose -f PODS/POD.THICK/PLUGINS/PLUGIN.MILAN/Docker/docker-compose.yml up -d --build
mosquitto_sub -t 'APK.audio/System/Protocols/avb/#' -v
```

On a host: `sudo avdecc-probe [iface]` (30 s, no broker, gives a verdict) and
`sudo avdecc-identify [--list] [match] [--seconds N]` (blinks one entity's LED — a write).

## Entry points

| Binary | Source | What |
|---|---|---|
| `apk-milan` | `SRC/src/bin/apk-milan.rs` | `apk_plugin_runner::main!(token = "avb", run = [run_listen_agent])` — the container |
| `avdecc-probe` | `SRC/src/bin/avdecc-probe.rs` | broker-less listen and verdict |
| `avdecc-identify` | `SRC/src/bin/avdecc-identify.rs` | AECP `IDENTIFY` via `src/aecp.rs`, `src/identify.rs` |

The runner (`DISCOVERY.Engine/SRC/RUNNER`) owns the broker session, the retained `config`/`status`,
the last will, telemetry, self-test and the presence tracker; this crate owns only the hunt.

## Data flow — `run_listen_agent` (`SRC/src/lib.rs`)

0. **Session.** `apk_plugin_runner::session::Session::new("avb", "listen")…spawn_drained()` — the
   runner's one MQTT client constructor (unique client id, credentials, backoff drain). Every publish
   is `apk_plugin_runner::unkept::say`; the agent state goes through `unkept::report` /
   `publications_of` / `restate`.
1. **Capture.** `start_capture` (over `join_capture`, the setup the two CLI tools share, with
   `listen_for` their "listen N seconds" loop) opens an `AF_PACKET` socket (`capture.rs`) and joins
   `91:E0:F0:01:00:00` on every Ethernet interface, carrier or not. If that fails or finds no
   interface, the agent publishes `Agent/state = unavailable` with the reason, sleeps 30 s, and tries
   again — it never returns from here.
2. **Ask.** `send_discover` sends one ADP `ENTITY_DISCOVER` per interface.
3. **Listen.** `socket.recv` → `adp::parse_frame` (VLAN tags tolerated) → `handle_entity`:
   `ENTITY_AVAILABLE` builds `entity_document`, publishes it if anything but `available_index`
   changed, and reports the sighting to `apk_plugin_runner::presence::seen`; `ENTITY_DEPARTING`
   drops it.
4. **Expire.** `expire` drops entities past their `valid_time` (≥ 10 s).
5. **Restate (30 s).** `AgentCounters` (`framesSeen`, `entitiesSeen`), every known entity, and the
   agent state — all unretained, so the bus holds only what is still being said.

## Topics

| Topic | Kept |
|---|---|
| `APK.audio/System/Protocols/avb/Device/{entity_id}` — one JSON document | no, QoS 0, restated 30 s |
| `APK.audio/System/Protocols/avb/Agent/state` (+ leaves) — `listening` / `unavailable` | no, restated 30 s |
| `APK.audio/System/Counters/apkaudio-AVB-Milan` | no, 30 s |
| `APK.audio/Discovery/avb/{deviceId}` — presence | retained, by the runner |
| `APK.audio/System/Protocols/avb/config`, `/status`, `incoming/…`, `outgoing/selftest` | by the runner |

## Files

| File | Role |
|---|---|
| `SRC/src/lib.rs` | agent loop, documents, restate, expiry |
| `SRC/src/adp.rs` | ADP frame parse/build, capability decode, `milan_assessment` |
| `SRC/src/capture.rs` | `AF_PACKET` socket, multicast membership, `explain_error` |
| `SRC/src/aecp.rs`, `identify.rs` | AECP `IDENTIFY` for the CLI |
| `SRC/src/self_test.rs` | module `avb` self test (own depth; device depth checks an interface) |
| `SRC/config.ini` | compiled in; `presence_protocols = avb`, `presence_inactive_after_s = 186` |
| `Docker/docker-compose.yml` | service `milan`, `Plugin-MILAN`, profile `l2`, `network_mode: host`, `NET_RAW` |
