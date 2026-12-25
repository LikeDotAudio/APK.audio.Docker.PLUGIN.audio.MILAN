# The character of PLUGIN.MILAN

← [Philosophy](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

## What it cares about

It cares that it does not claim more than it heard. It cares that no light in a rack stays on by mistake.

## Its voice

The agent is modest: a capability is "possible, ask it — never a bare yes" (`src/adp.rs:334`).

The write module starts with a warning: "This module writes to devices" (`src/aecp.rs`).

It refuses to add more writes: "a discovery tool that can silently reconfigure a console is a different and much more dangerous thing than one that can make it blink." (`src/aecp.rs`, header).

The probe treats no result as a diagnosis: "listened on these interfaces, sent this many queries, heard nothing" (`src/bin/avdecc-probe.rs`).

## Odd choices, and the scars behind them

- **It shares no code with the IP agents.** AVB has no IP layer (`src/lib.rs`).
- **Multicast membership, not promiscuous mode.** A network card drops multicast that nobody joined (`src/capture.rs`).
- **The off is guaranteed.** A device that keeps flashing until someone power-cycles it is the failure that `identify.rs` guards against (`src/identify.rs:118`).
- **The token is `avb`.** The config section and every state report use `avb`, so the bus already knew that name (`src/bin/apk-milan.rs`).
- **A single topic for each entity.** It used to be many topics. Now the whole payload is one JSON object (`src/lib.rs:50`).
- **An error message with the fix.** A permission failure prints the exact command that repairs it (`src/capture.rs`).

*Part of APK.audio. MIT Licence.*
