# PLUGIN.MILAN operator manual

← [Manual and Artifacts](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

This manual is in ASD-STE100 Simplified Technical English.

## Purpose

This plugin finds AVB and Milan devices with AVDECC (IEEE 1722.1). It publishes each device that it hears. A separate tool can make a device blink.

## Before you start

- The broker must run on the node.
- The computer must run Linux. AVDECC is raw Ethernet.
- The network switch must carry AVB traffic.
- The process needs the capability `CAP_NET_RAW`.
- The node must have the `l2` profile.

## Start the plugin

1. Open a terminal in the APK.audio monorepo.
2. Start the container:

```sh
COMPOSE_PROFILES=l2 docker compose -f 'PODS/POD.THICK/PLUGINS/PLUGIN.MILAN/Docker/docker-compose.yml' up -d
```

3. Watch `APK.audio/System/Protocols/avb/#`.

The bus token is `avb`, not `milan`.

## Screen description

The plugin has no panel. Its output is one JSON document for each device. The picture shows the reference document that the tests hold.

![The reference device document from the test vector](../%F0%9F%93%B8Shots/device-document.png)

The values are test data, not a real device.

## Operate

### Search without the broker

1. Run `sudo avdecc-probe` on the computer. Add an interface name to search one interface.
2. Wait 30 seconds.
3. Read the result. It names the interfaces and gives a verdict.

### Make a device blink

WARNING: `avdecc-identify` sends a command to real hardware.

1. Run `sudo avdecc-identify --list` to see the devices.
2. Run `sudo avdecc-identify <part of the ID or MAC> --seconds 30`.

The tool switches the light off when it stops. The default time is 10 seconds.

## Troubleshooting

| Problem | Cause | Action |
|---|---|---|
| `Agent/state` is `unavailable` | No capture socket or no interface | Read the reason. Give `CAP_NET_RAW` |
| No AVTP traffic at all | Wrong interface, or the switch drops the multicast | Check the cable, the VLAN and the switch |
| A device disappears | Its valid time ran out | Check the device |
| `milan` says `possible` | ADP does not state Milan | Ask the device with MVU `GET_MILAN_INFO` |

## Limits

- The plugin reads ADP only. It does not read channel names or connections.
- The only command that the repository sends is IDENTIFY.
- The plugin does not retain the device documents. It publishes them again every 30 seconds.

*Part of APK.audio. MIT Licence.*
