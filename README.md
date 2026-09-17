# APK:plugin:MILAN

AVB / Milan AVDECC discovery, one container — one of the two holding NET_RAW.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — no Dockerfile: it runs a binary from the shared plugin image built by `APK:plugins:Build` |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.audio.Docker.PLUGIN.audio.MILAN.git) — bin `apk-milan`, bus token `avb`; built by the shared plugin image |
| **Profile** | `l2` |
| **Talks to** | the broker only |

Was a thread in `workers/discovery.rs` inside an orchestrator that held NET_RAW/NET_ADMIN/NET_BIND_SERVICE for every hunter. Now only this container and APK:plugin:PTP hold a raw capability. Moved into its own container by PLAN-3316.01.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*
