# APK:plugin:MILAN

AVB / Milan AVDECC discovery, one container — one of the two holding NET_RAW.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — no Dockerfile: it runs a binary from the shared plugin image built by `APK:discovery` |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.audio.Docker.PLUGIN.audio.MILAN.git) — bin `apk-milan`, bus token `avb`; built by the shared plugin image |
| **Profile** | `l2` |
| **Talks to** | the broker only |

Was a thread in `workers/discovery.rs` inside an orchestrator that held NET_RAW/NET_ADMIN/NET_BIND_SERVICE for every hunter. Now only this container and APK:plugin:PTP hold a raw capability. Moved into its own container by PLAN-3316.01.


## Nothing this agent publishes is kept

Every discovery topic goes out at **QoS 0 with the retain flag clear** — the one
combination MQTT offers that the broker neither stores on the topic, nor queues
for an absent subscriber, nor writes to its persistence file. A discovery
announcement describes what is on the network *now*; retained, it goes on
describing an entity that has been unracked, and the agent that would correct it need not be running.

**Stopping is the retraction.** The empty-retained-payload deletes this agent
used to publish are gone — there is nothing left to delete.

### The restate timer is load-bearing

ADP announcements repeat, but on the entity's own `valid_time` schedule rather than ours. Publishing only on that event would put the picture on the bus once
and leave it invisible to every subscriber that connected afterwards. So the
full set is restated every **30s** from values already in hand, and the dedupe
that used to skip unchanged attributes is gone: skipping a write is free only
while the broker is holding the last copy of it.

| | |
|---|---|
| A fresh subscriber | has the full picture within 30s |
| A device that leaves | stops being restated; nothing to clear |
| While the agent is down | the tree is **empty** |

Presence (`Discovery/avb/{id}`) and the `config.ini` publication stay
retained: both belong to `apk-plugin-runner`, are shared with every plugin, and
presence is what says a device has *gone* rather than merely gone quiet.

`nothing_this_agent_publishes_is_kept` enforces this at the source — one publish
call in the crate, and it is `say`.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*
