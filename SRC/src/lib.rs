// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apkaudio-avb-milan` — AVB / Milan device discovery via AVDECC (IEEE 1722.1).
//!
//! # Why this agent shares no code with the others
//!
//! RAVENNA (`apkaudio-ravenna`) and Dante-in-AES67-mode (`apkaudio-sap`) are
//! Layer 3 protocols. They differ from each other only in how an SDP record is
//! delivered — mDNS query/RTSP pull versus SAP multicast push — which is why
//! those two agents share a parser.
//!
//! AVB shares nothing with either. It moves audio at Layer 2, addressed by MAC,
//! and never touches IP. There is no SDP, no port, no multicast group address
//! to subscribe to. A device is found by reading raw Ethernet frames sent to
//! the reserved MAC `91:E0:F0:01:00:00`, and described by a binary descriptor
//! model rather than a text session record. Every assumption the other agents
//! rest on is absent here, so this crate starts from the wire.
//!
//! # What this agent does
//!
//! ADP only — the discovery third of AVDECC:
//!
//! * Listens for `ENTITY_AVAILABLE` heartbeats and publishes each entity.
//! * Honours `ENTITY_DEPARTING` and the per-entity `valid_time`, so a device
//!   that is unplugged clears rather than lingering.
//! * Emits one `ENTITY_DISCOVER` query per interface at startup, which is what
//!   any AVDECC controller does and is the Layer 2 twin of an mDNS query.
//!
//! # What it deliberately does not do
//!
//! * **Enumeration (AECP `READ_DESCRIPTOR`).** ADP gives capability bitfields
//!   and stream *counts*; the descriptor tree with channel names and routing
//!   matrices needs a request/response conversation with the device. That is a
//!   substantial protocol in its own right, and this agent reports the counts
//!   ADP actually carries rather than implying it knows the tree.
//! * **Stream reservation (SRP) and connection management (ACMP).** Those
//!   change network state: SRP asks the switches to carve out guaranteed
//!   bandwidth, ACMP rewires audio. A discovery tool does not get to do either
//!   as a side effect of looking.
//! * **Claim Milan compliance.** Milan is asserted by answering an MVU
//!   `GET_MILAN_INFO` command, not by a bit in the announcement. See
//!   [`adp::AdpEntity::milan_assessment`].
//!
//! # Topics
//!
//! ```text
//! APK.audio/System/Protocols/avb/Device/{entity_id}   ← one JSON document
//! ```
//!
//! ONE TOPIC PER ENTITY, AND ITS WHOLE PAYLOAD IS A JSON OBJECT. It used to be
//! twenty topics, one per attribute, every one of them rewritten on every ADP
//! heartbeat — a screenful of "changes" per device every few seconds that
//! changed nothing. An entity is one fleeting statement, so it is one message.
//!
//! Keyed by entity ID rather than by name because ADP carries no name — the
//! entity's human-readable name lives in the descriptor tree, which is exactly
//! what enumeration would fetch.
//!
//! # Privileges
//!
//! Raw frame capture requires `CAP_NET_RAW`. See [`capture::explain_error`].

pub mod adp;
pub mod aecp;
pub mod capture;
pub mod identify;

use adp::{AdpEntity, MessageType};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use apkaudio_contracts::agent_counters::Sampler;
use apkaudio_contracts::agent_state::AgentReport;
use apkaudio_contracts::device_publish::Sighting;
use apkaudio_contracts::device_record::DeviceRecordStatus;
use apkaudio_contracts::presence;
use apkaudio_contracts::topics::sanitize_segment;
use apk_plugin_runner::session::Session;
use apk_plugin_runner::unkept::{publications_of, report, restate, say};


/// A currently-known entity and when its announcement expires.
struct Known {
    entity_segment: String,
    expires_at: Instant,
    /// ADP increments this on EVERY announcement. It is published, but it is
    /// not what decides whether there is anything new to say — see `stable`.
    available_index: u32,
    /// Unix seconds this spell of being online began. Stamped on the first
    /// announcement and carried across every one after it, which is what makes
    /// `online_since` a constant a device can be silent about.
    online_since: u64,
    /// Every interface this entity has been heard on this spell. A device on
    /// a switch this host reaches twice (wired and Wi-Fi, a bridge) arrives on
    /// each of them in turn; a single `interface` field flipped between them
    /// and made every heartbeat a change.
    interfaces: std::collections::BTreeSet<String>,
    /// The entity as one JSON object — everything its announcement carried.
    /// Restated on the timer so a late subscriber still gets it.
    document: String,
    /// The same document without `available_index`, which ADP bumps on every
    /// heartbeat. A heartbeat whose `stable` matches writes nothing.
    stable: String,
}

/// Floor for the announcement validity window.
///
/// `valid_time` is entity-supplied and a device announcing a very short window
/// would otherwise flicker in and out of the UI on one dropped frame.
const MIN_VALID_SECS: u64 = 10;

/// How far `available_index` must fall before it counts as a restart rather
/// than a duplicate frame arriving late on a second interface.
const RESTART_FALL: u32 = 16;

/// How often this agent publishes its `AgentCounters` sample (PLAN-34.02).
///
/// The capture socket carries a 2s read timeout, so the listen loop ticks on a
/// silent network and this cadence is one the agent can actually keep — which
/// matters, because `intervalMs` travels in the payload and a consumer uses it
/// to tell a missing sample from an idle agent.
const COUNTERS_INTERVAL: Duration = Duration::from_secs(30);

// EVERY PUBLISH IS UNKEPT: `apk_plugin_runner::unkept::say` is QoS 0, retain
// clear — the one combination MQTT offers that the broker neither stores on the
// topic, nor queues for an absent subscriber, nor writes to its persistence
// file. An AVDECC entity is on the network or it is not; a retained copy of its
// attributes goes on asserting a device that has been unracked, and the agent
// that would correct it need not be running. The helper (and its `restate`,
// `report`, `publications_of`) is the runner's, shared with every plugin.

/// The one topic an entity is said on — the contract's `protocols` builder.
/// No leaf below it: the payload is the entity. The segment is
/// `sanitize_segment` output, so the contract's refusal is unreachable.
fn device_topic(entity_segment: &str) -> String {
    apkaudio_contracts::topics::protocols("avb", &["Device", entity_segment])
        .expect("sanitized segments are always topic segments")
}

/// Say every known entity again, from documents already in hand.
fn restate_known(mqtt_client: &rumqttc::Client, known: &HashMap<u64, Known>) {
    for entry in known.values() {
        say(mqtt_client, device_topic(&entry.entity_segment), entry.document.clone());
    }
}
const COUNTERS_INTERVAL_MS: u64 = COUNTERS_INTERVAL.as_millis() as u64;


/// A capture socket and the interfaces it joined the AVDECC group on — the
/// setup the agent, `avdecc-probe` and `avdecc-identify` all begin with.
pub struct Joined {
    pub socket: capture::RawSocket,
    /// Interfaces now listening for `91:E0:F0:01:00:00`.
    pub listening: Vec<capture::Interface>,
    /// Interfaces whose join failed, with why — a tool reports them, the agent logs them.
    pub refused: Vec<(capture::Interface, std::io::Error)>,
}

/// Open a capture socket and join the AVDECC group on every Ethernet interface,
/// or only on `only` when a name is given (an interface argument to a tool).
///
/// Interfaces without a carrier are joined anyway: a cable plugged in a minute
/// from now should just start working, and the join costs nothing meanwhile.
pub fn join_capture(only: Option<&str>) -> std::io::Result<Joined> {
    let socket = capture::RawSocket::open()?;
    let mut listening = Vec::new();
    let mut refused = Vec::new();
    for iface in capture::list_interfaces()? {
        if only.is_some_and(|want| iface.name != want) {
            continue;
        }
        match socket.join_avdecc_group(iface.index) {
            Ok(()) => listening.push(iface),
            Err(e) => refused.push((iface, e)),
        }
    }
    Ok(Joined { socket, listening, refused })
}

/// Open a capture socket, join the AVDECC group on every usable interface, and
/// return the socket plus the interfaces actually listening.
pub fn start_capture() -> std::io::Result<(capture::RawSocket, Vec<capture::Interface>)> {
    let joined = join_capture(None)?;
    for (iface, e) in &joined.refused {
        apk_plugin_runner::elog!(warn, "   ⚠️  [AVB] cannot join AVDECC group on {}: {e}", iface.name);
    }
    Ok((joined.socket, joined.listening))
}

/// Read frames for `window`, handing each one (bytes, interface index) to
/// `frame`. Returns how many frames arrived, or the capture error that ended
/// the window early. The tools' "listen for N seconds, then decide" loop.
pub fn listen_for(
    socket: &capture::RawSocket,
    window: Duration,
    mut frame: impl FnMut(&[u8], u32),
) -> std::io::Result<usize> {
    let deadline = Instant::now() + window;
    let mut buffer = [0u8; 2048];
    let mut frames = 0usize;
    while Instant::now() < deadline {
        if let Some((len, if_index)) = socket.recv(&mut buffer)? {
            frames += 1;
            frame(&buffer[..len], if_index);
        }
    }
    Ok(frames)
}

/// Send an `ENTITY_DISCOVER` on each interface so entities answer immediately.
///
/// Without this, discovery waits for the next periodic heartbeat, which can be
/// tens of seconds. Returns the interfaces the query went out on.
pub fn send_discover(
    socket: &capture::RawSocket,
    interfaces: &[capture::Interface],
) -> Vec<String> {
    let mut sent = Vec::new();
    for iface in interfaces {
        let frame = adp::build_discover_frame(iface.mac);
        match socket.send_on(iface.index, &frame) {
            Ok(()) => sent.push(iface.name.clone()),
            Err(e) => apk_plugin_runner::elog!(warn, "   ⚠️  [AVB] discover on {} failed: {e}", iface.name),
        }
    }
    sent
}

/// Blocking listen loop — run on a dedicated thread.
pub fn run_listen_agent(mqtt_host: &str, mqtt_port: u16) {
    // The runner's one session constructor: unique client id per node and
    // process, broker credentials, backoff-paced drain on its own thread.
    let mqtt_client = Session::new("avb", "listen").to(mqtt_host, mqtt_port).capacity(32).spawn_drained();

    // A host that cannot capture is a standing condition, not a crash: no
    // CAP_NET_RAW, or no Ethernet interface yet. Returning here would hand the
    // runner a finished hunter, which it exits 70 on, and Docker would restart
    // the container into the same refusal forever. So the agent stays up and
    // SAYS it is unavailable, restated on the counters cadence because the
    // statement is unkept (it lives one interval at a time), and tries the
    // capture again each time: an interface that comes up later just starts
    // working. The process ending stays the runner's last will, not this.
    let (socket, interfaces) = loop {
        // Each capture attempt is a pass of the agent: tick the runner's
        // watchdog so a host that can never capture is idle, not stalled
        // (RP-09). The sleep below is COUNTERS_INTERVAL (30 s), well inside
        // the runner's stall window.
        apk_plugin_runner::tick();
        let reason = match start_capture() {
            Ok((socket, interfaces)) if !interfaces.is_empty() => break (socket, interfaces),
            Ok(_) => "no capturable Ethernet interfaces".to_string(),
            Err(e) => capture::explain_error(&e),
        };
        apk_plugin_runner::elog!(error, "🛑 [AVB] cannot listen: {reason} — saying so, retrying in {}s", COUNTERS_INTERVAL.as_secs());
        report(&mqtt_client, "AVB", AgentReport::unavailable("avb", &reason));
        std::thread::sleep(COUNTERS_INTERVAL);
    };

    let names: Vec<&str> = interfaces.iter().map(|i| i.name.as_str()).collect();
    println!("🔎 [AVB] listening for AVDECC (ADP) on {names:?}");
    // The interface names were already in `detail` as prose; they are now also
    // a field, so a display can match on them rather than parse a sentence.
    // Kept in hand, not just sent: unretained, this account is true for one
    // restate interval at a time and has to be said again for as long as it
    // holds.
    let state_publications = publications_of(
        "AVB",
        AgentReport::listening("avb", &names.join(", ")).map(|a| a.on(&names)),
    );
    restate(&mqtt_client, &state_publications);
    let sent = send_discover(&socket, &interfaces);
    if !sent.is_empty() {
        println!("   📣 [AVB] ENTITY_DISCOVER sent on {sent:?}");
    }

    let by_index: HashMap<u32, String> =
        interfaces.iter().map(|i| (i.index, i.name.clone())).collect();
    // One cache and one worker thread for the life of the agent.
    let vendors = apkaudio_maclookup::MacVendors::start();

    let mut known: HashMap<u64, Known> = HashMap::new();
    // The entities as one presence document each (PLAN-3318.01), through
    // `apk_plugin_runner::presence`, beside the one unkept JSON document each
    // under `System/Protocols/avb/Device/`.
    let mut buffer = [0u8; 2048];

    // Two monotonic counts, DECLARED at zero so the first sample carries both
    // keys — "this network is quiet" and "this agent does not count that" must
    // not look the same on the bus.
    //
    // `framesSeen` counts everything the AF_PACKET filter let through;
    // `entitiesSeen` counts what parsed as ADP. Their difference is the traffic
    // reaching us that is not AVDECC, which is the number that says whether a
    // quiet `Device/` tree means a quiet network or a wrong interface.
    let started_at_ms = unix_ms_now();
    let mut counters = Sampler::new("apkaudio-AVB-Milan", started_at_ms, COUNTERS_INTERVAL_MS)
        .expect("apkaudio-AVB-Milan is a valid topic segment");
    counters.declare("framesSeen");
    counters.declare("entitiesSeen");
    let mut last_counters = Instant::now();

    // THE RECEIVE LOOP TICKS THE RUNNER'S WATCHDOG (RP-09). `recv` returns
    // `Ok(None)` on its read timeout, so a silent network still comes round
    // here; a loop that stops coming round goes quiet past
    // `APK_PLUGIN_STALL_SECS` and the runner exits rather than sit wedged.
    loop {
        apk_plugin_runner::tick();
        match socket.recv(&mut buffer) {
            Ok(Some((len, if_index))) => {
                // TRAFFIC, counted for the loopback telemetry (ROAD-3478):
                // one AVDECC frame (EtherType 0x22F0) off the raw socket,
                // parseable or not — the same fact `framesSeen` counts.
                apk_plugin_runner::loopback::packet_received();
                counters.inc("framesSeen");
                let iface = by_index.get(&if_index).map(String::as_str).unwrap_or("?");
                if let Ok(entity) = adp::parse_frame(&buffer[..len]) {
                    counters.inc("entitiesSeen");
                    handle_entity(&entity, iface, &mqtt_client, &mut known, &vendors);
                }
            }
            Ok(None) => {} // Read timeout: fall through to the expiry sweep.
            Err(e) => {
                apk_plugin_runner::elog!(error, "🛑 [AVB] capture failed: {}", capture::explain_error(&e));
                apk_plugin_runner::loopback::fatal(format!("capture failed: {}", capture::explain_error(&e)));
                return;
            }
        }
        expire(&mut known);

        if last_counters.elapsed() >= COUNTERS_INTERVAL {
            last_counters = Instant::now();
            report_counters(&mqtt_client, &counters);
            // The restate rides this same tick. Nothing is kept, so the
            // picture is on the bus only for as long as it keeps being
            // stated. ADP announcements do repeat, but on the entity's own
            // `valid_time` schedule rather than ours, and a subscriber that
            // connects between them must not meet an empty tree in front of a
            // live network.
            restate_known(&mqtt_client, &known);
            restate(&mqtt_client, &state_publications);
        }
    }
}

/// Publish one `AgentCounters` sample — NOT RETAINED.
///
/// A count is a sample, and a retained sample outlives this process and keeps
/// answering after the agent is dead. The retain flag comes back from
/// `publication()` rather than being typed here, because at every rumqttc call
/// site it is a bare bool and that failure is one `true` away.
fn report_counters(mqtt_client: &rumqttc::Client, counters: &Sampler) {
    match counters.publication(unix_ms_now()) {
        // The contract's retain flag is ignored here, as everywhere in this
        // agent: `say` is the only way out.
        Ok((topic, payload, _retain)) => say(mqtt_client, topic, payload),
        // A malformed sample is a bug in this agent, not a reason to stop
        // capturing: say so and keep listening.
        Err(e) => apk_plugin_runner::elog!(warn, "⚠️  [AVB] counters not published: {e}"),
    }
}

/// Wall-clock now, in Unix milliseconds. `AgentCounters` timestamps are the
/// x-axis every rate is divided by, so they must be wall clock rather than the
/// `Instant` the cadence uses.
fn unix_ms_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// WHETHER THIS AGENT CAN SEE THE NETWORK is said by the agent itself
// (`AgentReport::listening` / `unavailable`, through the runner's `report` /
// `publications_of`): AVB capture can fail for a reason that has nothing to do
// with the code — a missing capability — and an agent that silently published
// nothing while the bus said `online` would be claiming health it does not
// have. `agent_state` says to retain; this agent does NOT: unkept, the entries
// are restated on the counters timer like everything else.

/// Publish or clear one entity based on its announcement.
fn handle_entity(
    entity: &AdpEntity,
    iface: &str,
    mqtt_client: &rumqttc::Client,
    known: &mut HashMap<u64, Known>,
    vendors: &apkaudio_maclookup::MacVendors,
) {
    match entity.message_type {
        MessageType::EntityDiscover => return, // Another controller asking, not a device.
        MessageType::EntityDeparting => {
            if known.remove(&entity.entity_id).is_some() {
                println!("   👋 [AVB] entity departing: {}", adp::format_id(entity.entity_id));
                // Nothing to clear: dropping it from `known` drops it from the
                // next restate, which is how an unkept entity leaves the bus.
                presence_gone(entity.entity_id);
            }
            return;
        }
        MessageType::Other(n) => {
            println!("   ⚠️  [AVB] unknown ADP message_type {n} — ignoring");
            return;
        }
        MessageType::EntityAvailable => {}
    }

    let entity_segment = sanitize_segment(&adp::format_id(entity.entity_id));
    let topic = device_topic(&entity_segment);

    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // First announcement of this spell sets the stamp; every one after it
    // reuses it. A re-arrival gets a new stamp because `expire` drops the
    // `Known` that carried the old one.
    let previous = known.get(&entity.entity_id);
    let online_since = previous.map(|k| k.online_since).unwrap_or(now_secs);

    let mac = apkaudio_maclookup::Mac::from_octets(entity.source_mac).to_string();
    // Non-blocking: a manufacturer not seen before is unknown on this
    // announcement and named on the next one. ADP re-announces on its own
    // valid_time, so the name lands without anything having to poll.
    let vendor = vendors.vendor(&mac).unwrap_or_else(|| "-".to_string());
    let mut interfaces = previous.map(|k| k.interfaces.clone()).unwrap_or_default();
    interfaces.insert(iface.to_string());

    match previous {
        None => println!("   ✅ [AVB] entity available on {iface}: {}", entity.summary()),
        // available_index climbs by one per announcement. The same frame
        // heard on two interfaces arrives out of order, so a step back of a
        // few is a duplicate; only a real fall says the entity restarted.
        Some(k) if entity.available_index.saturating_add(RESTART_FALL) < k.available_index => println!(
            "   🔄 [AVB] {} restarted (available_index {} -> {})",
            adp::format_id(entity.entity_id),
            k.available_index,
            entity.available_index
        ),
        Some(_) => {}
    }

    // The same entity as presence — active since its first announcement.
    //
    // IDENTITY IS THE ENTITY ID — an EUI-64 the device burns in, which is as
    // stable as identity gets on this bench and is why `adp::format_id` is
    // the join key for everything here. The class says "Audio Interface"
    // because an AVB entity is usually both talker and listener, and that is
    // the word `element.rs::KEYWORDS` maps to source+destination.
    //
    // No detail prefix is handed to presence: it would write a RETAINED
    // `{device}/presence_topic` leaf under this entity. The link rides inside
    // the document instead, and goes when the document does.
    let sighting = Sighting::new("avb", &mac)
        .class("Audio Interface")
        .made_by(&vendor, &adp::format_id(entity.entity_model_id))
        .serial(&adp::format_id(entity.entity_id))
        .raw_idn(&adp::format_id(entity.entity_model_id))
        .notes(&format!(
            "{} talker source(s), {} listener sink(s) on {iface}",
            entity.talker_stream_sources, entity.listener_stream_sinks
        ))
        .status(DeviceRecordStatus::Identified);
    apk_plugin_runner::presence::seen(&sighting, None);

    let heard_on = interfaces.iter().cloned().collect::<Vec<_>>().join(", ");
    let mut body = entity_document(entity, &heard_on, &vendor, online_since, sighting.topic().ok());
    let document = body.to_string();
    if let Some(map) = body.as_object_mut() {
        map.remove("available_index");
    }
    let stable = body.to_string();

    // Said when it differs, and otherwise left to the restate timer. ADP
    // heartbeats as often as every couple of seconds and, `available_index`
    // aside, nearly every one is identical.
    if previous.map(|k| &k.stable) != Some(&stable) {
        say(mqtt_client, topic, document.clone());
    }

    let valid = Duration::from_secs((entity.valid_time_secs as u64).max(MIN_VALID_SECS));
    known.insert(
        entity.entity_id,
        Known {
            entity_segment,
            expires_at: Instant::now() + valid,
            available_index: entity.available_index,
            online_since,
            interfaces,
            document,
            stable,
        },
    );
}

/// Everything the announcement said about one entity, as one JSON object —
/// every ADP field, each capability bitfield both decoded and raw, plus what
/// this agent adds: the interface it was heard on, the vendor behind the OUI,
/// the Milan assessment and the presence stamps.
fn entity_document(
    entity: &AdpEntity,
    iface: &str,
    vendor: &str,
    online_since: u64,
    presence_topic: Option<String>,
) -> serde_json::Value {
    let join = |names: Vec<&'static str>| {
        if names.is_empty() { "-".to_string() } else { names.join(" | ") }
    };
    serde_json::json!({
        "entity_id": adp::format_id(entity.entity_id),
        "mac": adp::format_mac(&entity.source_mac),
        "oui": adp::format_oui(&entity.source_mac),
        "vendor": vendor,
        "interface": iface,
        "entity_model_id": adp::format_id(entity.entity_model_id),
        "entity_capabilities": join(entity.entity_capability_names()),
        "entity_capabilities_raw": format!("0x{:08X}", entity.entity_capabilities),
        "talker_sources": entity.talker_stream_sources,
        "talker_capabilities": join(entity.talker_capability_names()),
        "talker_capabilities_raw": format!("0x{:04X}", entity.talker_capabilities),
        "listener_sinks": entity.listener_stream_sinks,
        "listener_capabilities": join(entity.listener_capability_names()),
        "listener_capabilities_raw": format!("0x{:04X}", entity.listener_capabilities),
        "controller_capabilities_raw": format!("0x{:08X}", entity.controller_capabilities),
        "supports_aem": entity.supports_aem(),
        "available_index": entity.available_index,
        "gptp_grandmaster": adp::format_id(entity.gptp_grandmaster_id),
        "gptp_domain": entity.gptp_domain_number,
        "configuration_index": entity.current_configuration_index,
        "identify_control_index": entity.identify_control_index,
        "interface_index": entity.interface_index,
        "association_id": adp::format_id(entity.association_id),
        "valid_time_s": entity.valid_time_secs,
        "milan": entity.milan_assessment(),
        "status": "identified",
        // `-1` for as long as the entity is announcing — see
        // `apkaudio_contracts::presence`.
        "last_online": presence::ONLINE_NOW,
        "online_since": online_since,
        "presence_topic": presence_topic,
    })
}

/// Drop entities whose announcement validity has lapsed.
///
/// `ENTITY_DEPARTING` only arrives on a clean shutdown. A pulled cable produces
/// silence, and `valid_time` is the entity's own statement of how long its last
/// announcement should be trusted — so it, not a fixed constant, sets expiry.
fn expire(known: &mut HashMap<u64, Known>) {
    let now = Instant::now();
    let stale: Vec<u64> = known
        .iter()
        .filter(|(_, k)| now > k.expires_at)
        .map(|(id, _)| *id)
        .collect();
    for id in stale {
        if known.remove(&id).is_some() {
            println!("   ⌛ [AVB] {} stopped announcing — dropped", adp::format_id(id));
            // No topics to clear. Unkept, an entity leaves the bus by dropping
            // out of `known` and so out of the next restate; what still needs
            // saying is presence, which is the runner's.
            presence_gone(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest the binary compiles in parses, declares the loopback port
    /// and lists every key of config.ini's [avb] that code reads (ROAD-3478).
    /// `enabled` is read by apk-plugin-runner (module_enabled), so none is unread.
    #[test]
    fn the_compiled_in_manifest_parses_and_reads_every_config_key() {
        let manifest = apkaudio_contracts::embedded_manifest!().expect("agent.toml parses");
        assert_eq!(manifest.name, "avb");
        assert_eq!(manifest.telemetry_port, 8194);
        let config = apk_plugin_runner::ini_to_json(include_str!("../config.ini"));
        let keys: Vec<&str> = config["avb"].as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(manifest.unread_config_keys(keys), Some(0), "every [avb] key is read — `enabled` by the runner (module_enabled)");
    }

    /// The unkept policy, enforced rather than merely documented.
    ///
    /// Every publish in this agent goes through `say`, the single place the QoS
    /// and retain flags are chosen. Most other agents in this tree publish
    /// retained at QoS 1, so reaching for the client directly is the natural
    /// thing for a later edit to do — and one such call would put a AVDECC entity's attributes
    /// back into the broker's store, where it keeps answering after the thing
    /// it describes has left the network. Checked at the source rather than
    /// left to review.
    ///
    /// The needles are assembled at runtime: spelled out literally they would
    /// appear in this test and match themselves.
    #[test]
    fn nothing_this_agent_publishes_is_kept() {
        let source = include_str!("lib.rs");
        let call = format!(".{}(", "publish");
        assert_eq!(
            source.matches(&call).count(),
            0,
            "every publish must go through the runner's unkept::say; found a direct client call"
        );
        assert!(source.contains("unkept::{publications_of, report, restate, say}"), "say comes from apk_plugin_runner::unkept");

        for kept in [format!("At{}Once", "Least"), format!("Exactly{}", "Once")] {
            assert!(
                !source.contains(&kept),
                "{kept} would queue this agent's messages for absent subscribers"
            );
        }
    }

    #[test]
    fn entity_ids_survive_topic_sanitising() {
        // Colons are legal in an MQTT topic segment and must not be mangled —
        // the segment has to round-trip to what a controller displays.
        // Colons are not in the T4 alphabet, so an entity id is rendered with
        // underscores. It stays readable and round-trips to the same topic.
        assert_eq!(sanitize_segment("00:1B:92:0A:1B:2C:00:01"), "00_1B_92_0A_1B_2C_00_01");
        assert_eq!(sanitize_segment("a/b+c#d"), "a_b_c_d");
        assert_eq!(sanitize_segment(""), "_");
    }

    /// One topic per entity, with nothing below it. A leaf under the device
    /// topic is the twenty-topic shape coming back.
    /// The departure names the same device the arrival did: both resolve the
    /// entity id through the contract's D2 rule (RP-12).
    #[test]
    fn a_departure_names_the_device_its_arrival_did() {
        let entity_id = 0x000A_92FF_FE01_56A3_u64;
        let arrival = apkaudio_contracts::device_publish::Sighting::new("avb", "00:0a:92:01:56:a3")
            .serial(&adp::format_id(entity_id))
            .device_id();
        assert_eq!(departure_id(entity_id), arrival);
    }

    /// THE `avb/Device/<entity>` DOCUMENT, GOLDEN (audit 2026-10-30,
    /// IMPROVEMENTS #3). `SRC/vectors/device_document.json` holds one real-shape
    /// ENTITY_AVAILABLE frame (hex), the topic it is said on and the exact
    /// document — every key consumers (NMOS bridge, NetBox sync, panels) read.
    /// A renamed or dropped field fails here, and the file is what a consumer
    /// checks its own reading against. `schema_version` moves with any change.
    /// Regenerate on purpose: `APK_MILAN_REGEN_VECTORS=1 cargo test -p apkaudio-milan golden`.
    #[test]
    fn the_device_document_is_golden() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/device_document.json");
        let hex = "91e0f0010000001b920a1b2c22f07a00f838001b920a1b2c0001001b9200000000aa000085080008802000048020000000000000002a001b92fffe0000010000000100020003000000000000000000000000".to_string();
        let frame: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let entity = adp::parse_frame(&frame).expect("the golden frame is ADP");
        let segment = sanitize_segment(&adp::format_id(entity.entity_id));
        let document = entity_document(&entity, "eth0", "Example Vendor", 1_761_800_000, Some("APK.audio/Discovery/avb/x".into()));
        let doc = serde_json::json!({
            "contract": "apkaudio-milan avb/Device document",
            "schema_version": 1,
            "retain": false,
            "frame_hex": hex,
            "topic": device_topic(&segment),
            "document": document,
        });
        let text = serde_json::to_string_pretty(&doc).unwrap() + "\n";
        if std::env::var_os("APK_MILAN_REGEN_VECTORS").is_some() {
            std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors")).unwrap();
            std::fs::write(path, &text).unwrap();
        }
        let kept = std::fs::read_to_string(path).expect("SRC/vectors/device_document.json is committed");
        assert_eq!(kept, text, "the avb/Device document changed: bump schema_version, then regenerate");
    }

    #[test]
    fn an_entity_is_one_topic() {
        assert_eq!(
            device_topic("00_0A_92_FF_FE_01_56_A3"),
            "APK.audio/System/Protocols/avb/Device/00_0A_92_FF_FE_01_56_A3"
        );
    }
}

/// An entity departed or lapsed: inactive since now. PLAN-3318.01.
///
/// By id, because an id is all a departure carries: `ENTITY_DEPARTING` has no
/// capabilities, no model and no interface, so there is no sighting to rebuild
/// — and none is needed. The D2 id of an entity is its serial, the entity id,
/// and the contract derives it: the same `device_id_for` the arrival's
/// `Sighting::serial` resolves through, so the two cannot drift (RP-12).
fn presence_gone(entity_id: u64) {
    apk_plugin_runner::presence::gone(&departure_id(entity_id));
}

/// The D2 device id a departure carries, by the contract's rule.
fn departure_id(entity_id: u64) -> String {
    apkaudio_contracts::identity::device_id_for("avb", Some(&adp::format_id(entity_id)), None, None, None)
}

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
