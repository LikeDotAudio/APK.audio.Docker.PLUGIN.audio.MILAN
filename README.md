# APK:plugin:MILAN

AVB / Milan AVDECC discovery, one container — one of the four holding NET_RAW (with PTP, PING and the discovery engine), and it holds nothing else.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — no Dockerfile: it runs a binary from the shared plugin image built by `APK:discovery` |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.audio.Docker.PLUGIN.audio.MILAN.git) — bin `apk-milan`, bus token `avb`; built by the shared plugin image |
| **Profile** | `l2` |
| **Talks to** | the broker only |

Was a thread in `workers/discovery.rs` inside an orchestrator that held NET_RAW/NET_ADMIN/NET_BIND_SERVICE for every hunter. Now it holds `NET_RAW` alone — the AVDECC group is joined with `PACKET_ADD_MEMBERSHIP`, which needs no `NET_ADMIN`. Moved into its own container by PLAN-3316.01.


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
each rewritten on every heartbeat.

It goes out at **QoS 0 with the retain flag clear**: the broker does not store
it, does not queue it and does not persist it. **Stopping is the retraction.**

| | |
|---|---|
| A heartbeat that changes nothing | writes nothing (`available_index` climbs every heartbeat, so it is left out of the comparison) |
| Anything that does change | is said at once |
| A fresh subscriber | has the document within the 30s restate |
| A device that leaves | stops being restated; nothing to clear |

There is no retained `presence_topic` leaf under the device any more: the link
rides inside the document. Presence itself (`Discovery/avb/{id}`) and the
`config.ini` publication belong to `apk-plugin-runner` and are shared with every
plugin.

`nothing_this_agent_publishes_is_kept` enforces this at the source — one publish
call in the crate, and it is `say`.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*
