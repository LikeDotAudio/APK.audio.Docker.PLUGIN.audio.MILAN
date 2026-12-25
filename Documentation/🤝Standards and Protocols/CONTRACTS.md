# PLUGIN.MILAN contracts

← [Standards and Protocols](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

Every contract that this code keeps. Paths are under `SRC/`.

## MQTT topics

| Topic | Retained | Payload | Kept by |
|---|---|---|---|
| `APK.audio/System/Protocols/avb/Device/{entity_id}` | no, restated every 30 s | one JSON document | `src/lib.rs`, `vectors/device_document.json` |
| `…/avb/Agent/state` and leaves | no | `listening` or `unavailable` with a reason | `src/lib.rs` |
| `APK.audio/System/Counters/apkaudio-AVB-Milan` | no | `framesSeen`, `entitiesSeen` | `src/lib.rs:121` |

## The device document

`vectors/device_document.json` is the golden document, `schema_version` 1. Its fields include `entity_id`, `entity_model_id`, `mac`, `oui`, `vendor`, `interface`, `talker_sources`, `listener_sinks`, the capability names with their `_raw` values, `gptp_grandmaster`, `gptp_domain`, `valid_time_s`, `available_index`, `milan`, `status`, `last_online`, `online_since`, `presence_topic`. A document is published again when a field other than `available_index` changes. A test compares it with the code; set `APK_MILAN_REGEN_VECTORS` to write it again (`src/lib.rs:661`).

## Layer 2 protocol (IEEE 1722.1 and 1722)

| Item | Value | Kept by |
|---|---|---|
| Destination MAC | `91:E0:F0:01:00:00` | `src/adp.rs:47` |
| EtherType | `0x22F0` (AVTP), VLAN tags 0x8100 and 0x88A8 accepted | `src/adp.rs:50`, `:72` |
| ADP subtype | `0x7A`, ADPDU 68 bytes | `src/adp.rs:54`, `:57` |
| AECP subtype | `0x7B` | `src/aecp.rs:46` |
| Command sent | `SET_CONTROL` (0x0018) on a `CONTROL` descriptor: IDENTIFY 255 on, 0 off | `src/aecp.rs:53`, `:60` |
| Retry | 3 attempts, 250 ms each, same sequence ID | `src/identify.rs:18` |

## Binaries

| Binary | Arguments | Writes to a device |
|---|---|---|
| `apk-milan` | none | no (sends `ENTITY_DISCOVER` only) |
| `avdecc-probe` | `[interface]` | no |
| `avdecc-identify` | `[--list] [match] [--seconds N]` | yes |

The probe and identify tools need no broker.

## Configuration keys (`config.ini`, `[avb]`)

`raise` = `always-on`, `enabled`, `presence_protocols` = `avb`, `presence_inactive_after_s` = 186.

## Container

`network_mode: host`, `cap_add: [NET_RAW]`, profile `l2` (`Docker/docker-compose.yml`). `MacLookup` (`apkaudio-maclookup`) gives `vendor` from the OUI.

## Shared runner contracts

The binary is built on `apk-plugin-runner` (the `APK.plugin.SDK` repository). The runner keeps these contracts for this module. File paths are those of the monorepo engine tree.

| Contract | Value | Kept by |
|---|---|---|
| Broker | `MQTT_HOST`, `MQTT_PORT`, `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:363` (usage text), `Docker/plugin-base.yml` |
| Config, retained | `APK.audio/System/Protocols/avb/config` (the compiled-in `config.ini` as JSON), `/status` = `online`, `/host` on a broker the bench owns | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:181` |
| Last will, retained | `APK.audio/System/Protocols/avb/incoming/state` = `unavailable` | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:36` |
| Tick | `APK.audio/System/Protocols/avb/incoming/telemetry`: `uptime_s`, `pid`, `last_tick_age_s`, `image_rev`, `counters` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:409` |
| API description | `APK.audio/System/Protocols/avb/incoming/api` (retained); asked again on `APK.audio/System/Protocols/avb/outgoing/api_get` | `DISCOVERY.Engine/SRC/RUNNER/src/api.rs:262`, `wire.rs:152` |
| Self test | `APK.audio/System/Protocols/avb/outgoing/selftest` and `/outgoing/selftest_run`; the result comes back in the `incoming/` family | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:159`, `wire.rs:337` |
| Override | `APK_PLUGIN_CONFIG` = a `config.ini` file that replaces the compiled-in one | `DISCOVERY.Engine/SRC/RUNNER/src/group.rs:34` |
| Watchdog | `APK_PLUGIN_STALL_SECS` (default 120), `APK_PLUGIN_DRAIN_SECS` (default 8), `APK_POD` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:369` |
| Command line | no arguments runs; `--help`, `--version` print and exit; anything else exits 2 | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:355` |
| Disable | `enabled = false` in the module section: the process idles and reports `stub`, "disabled in config" | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:446` |
| Health check | `apk-plugin-health` reads the file the tick writes | `DISCOVERY.Engine/Docker/plugin-base.yml` |
| Loopback telemetry | `GET /status` and `GET /telemetry` on `127.0.0.1:8194`; `APK_TELEMETRY_PORT` moves it, `0` turns it off | `SRC` `agent.toml` `[telemetry]`, `DISCOVERY.Engine/SRC/RUNNER/src/loopback.rs:53` |
| Presence, retained | `APK.audio/Discovery/avb/{deviceId}`, plus a `presence_topic` leaf beside each device | `DISCOVERY.Engine/SRC/RUNNER/src/presence/mod.rs:4` |

## Names in the source that are not contracts

The source holds these names. Each one is not a contract, for the reason given.

| Name | File and line | Why |
|---|---|---|
| `APK.audio/System/Protocols/avb/Device/00_0A_92_FF_FE_01_56_A3` | `SRC/src/lib.rs:673` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |

## Additions from the line-by-line audit

Paths follow the convention at the top of this page.

### Device document, wire and tools

| Contract | Detail | Kept at |
|---|---|---|
| Further document fields | `configuration_index`, `identify_control_index`, `interface_index`, `association_id`, `controller_capabilities_raw`, `supports_aem`, `talker_capabilities`, `listener_capabilities`; `status` = `identified` | `src/lib.rs:507-538` |
| Capability names | the flag names of each capability word | `src/adp.rs:251-294` |
| AECP | controller id from the MAC with `0A15`; identify blinks 10 s | `src/aecp.rs:146-151`, `src/identify.rs:18-24` |
| Expiry | after `valid_time`, not less than 10 s; a restart is a fall of `available_index` of at least 16 | `src/lib.rs:109`, `:113`, `:478` |
| Counters | every 30 s | `src/lib.rs:121`, `:295` |
| `avdecc-identify` | flags `--list` or `-l`, `--seconds` or `-s`; exit codes 0, 1, 2 | `src/bin/avdecc-identify.rs` |

## Audit coverage

**Read line by line** (14 files): `.gitignore`, `Docker/docker-compose.yml`, `SRC/Cargo.toml`, `SRC/agent.toml`, `SRC/config.ini`, `SRC/src/adp.rs`, `SRC/src/aecp.rs`, `SRC/src/bin/apk-milan.rs`, `SRC/src/bin/avdecc-identify.rs`, `SRC/src/bin/avdecc-probe.rs`, `SRC/src/capture.rs`, `SRC/src/identify.rs`, `SRC/src/lib.rs`, `SRC/src/self_test.rs`.

Limit of that reading: blank lines, comment-only `//` lines, lines that hold only a closing bracket, and inline `#[cfg(test)]` modules were left out. A line was cut at 300 characters.

**Read in part** (the first lines, as a sample): `SRC/vectors/device_document.json`.

**Not read:** `.github/workflows/ci.yml`.

*Part of APK.audio. MIT Licence.*
