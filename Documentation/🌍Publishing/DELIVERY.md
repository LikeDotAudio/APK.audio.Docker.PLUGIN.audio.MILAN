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

By hand: `cd PODS/POD.THICK/DISCOVERY.Engine/SRC && cargo test -p apkaudio-milan` (27 tests,
including `nothing_this_agent_publishes_is_kept`). At run time the runner answers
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
