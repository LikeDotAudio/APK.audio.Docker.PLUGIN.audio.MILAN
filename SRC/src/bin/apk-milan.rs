// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-milan` — AVB / Milan AVDECC listen as its own container (PLAN-3316.01).
//!
//! THE TOKEN IS `avb`, NOT `milan`: that is the section this crate's config.ini declares and the
//! name every `AgentReport` in lib.rs files itself under, so it is the name the bus already knows.
//! One of the two binaries in the plugin image that carries file capabilities (NET_RAW for
//! AF_PACKET capture) — see Dockerfile.plugins.

apk_plugin_runner::main!(token = "avb", lib = apkaudio_milan, run = [run_listen_agent]);
