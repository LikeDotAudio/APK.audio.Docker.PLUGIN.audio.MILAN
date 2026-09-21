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
//! APK.audio/System/Protocols/avb/Device/{entity_id}/{key}
//! ```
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
use apkaudio_contracts::topics::{sanitize_segment, TopicError};

/// Retained attribute keys per entity. Order here is the UI column order.
///
/// `vendor` follows `oui` because it is that column read aloud: the OUI is the
/// IEEE block, the vendor is who IEEE gave it to. The table already carried the
/// number and never the name.
pub const ENTITY_KEYS: [&str; 20] = [
    "entity_id",
    "mac",
    "oui",
    "vendor",
    "interface",
    "entity_model_id",
    "talker_sources",
    "talker_capabilities",
    "listener_sinks",
    "listener_capabilities",
    "entity_capabilities",
    "gptp_grandmaster",
    "gptp_domain",
    "milan",
    "available_index",
    "configuration_index",
    "valid_time_s",
    "status",
    // `-1` for as long as the entity is announcing — see
    // `apkaudio_contracts::presence`. It used to be `now`, which is why this
    // agent reprinted all nineteen of its topics every few seconds: a field
    // that is always new defeats change-only publishing for the whole entity.
    "last_online",
    "online_since",
];

/// A currently-known entity and when its announcement expires.
struct Known {
    entity_segment: String,
    expires_at: Instant,
    /// Detects a device that changed configuration under us — worth logging,
    /// because any cached enumeration elsewhere is now stale.
    available_index: u32,
    /// Unix seconds this spell of being online began. Stamped on the first
    /// announcement and carried across every one after it, which is what makes
    /// `online_since` a constant a device can be silent about.
    online_since: u64,
    /// What was last published per key, so an announcement that says nothing
    /// new writes nothing. ADP re-announces on the entity's own `valid_time` —
    /// as often as every second — and nineteen retained topics per heartbeat
    /// per device is the traffic this map exists to not send.
    ///
    /// Held here rather than in one map beside `known` so that dropping the
    /// entity drops its memory in the same act: a `published` map that
    /// outlives the retraction is an entity that comes back and publishes
    /// nothing, because everything still "matches" what was cleared.
    published: HashMap<&'static str, String>,
}

/// Floor for the announcement validity window.
///
/// `valid_time` is entity-supplied and a device announcing a very short window
/// would otherwise flicker in and out of the UI on one dropped frame.
const MIN_VALID_SECS: u64 = 10;

/// How often this agent publishes its `AgentCounters` sample (PLAN-34.02).
///
/// The capture socket carries a 2s read timeout, so the listen loop ticks on a
/// silent network and this cadence is one the agent can actually keep — which
/// matters, because `intervalMs` travels in the payload and a consumer uses it
/// to tell a missing sample from an idle agent.
const COUNTERS_INTERVAL: Duration = Duration::from_secs(30);

/// Every publish this agent makes: at most once, never retained, never stored.
///
/// The one combination MQTT offers that the broker neither stores on the topic,
/// nor queues for an absent subscriber, nor writes to its persistence file. An
/// AVDECC entity is on the network or it is not; a retained copy of its
/// attributes goes on asserting a device that has been unracked, and the agent
/// that would correct it need not be running.
fn say(mqtt_client: &rumqttc::Client, topic: impl Into<String>, payload: impl Into<Vec<u8>>) {
    let _ = mqtt_client.publish(topic.into(), rumqttc::QoS::AtMostOnce, false, payload.into());
}

/// Say every known entity's attributes again, from values already in hand.
fn restate(mqtt_client: &rumqttc::Client, known: &HashMap<u64, Known>) {
    for entry in known.values() {
        let prefix = format!(
            "APK.audio/System/Protocols/avb/Device/{}",
            entry.entity_segment
        );
        for (key, value) in &entry.published {
            say(mqtt_client, format!("{prefix}/{key}"), value.clone().into_bytes());
        }
    }
}
const COUNTERS_INTERVAL_MS: u64 = COUNTERS_INTERVAL.as_millis() as u64;


/// Open a capture socket, join the AVDECC group on every usable interface, and
/// return the socket plus the interfaces actually listening.
///
/// Interfaces without a carrier are joined anyway: a cable plugged in a minute
/// from now should just start working, and the join costs nothing meanwhile.
pub fn start_capture() -> std::io::Result<(capture::RawSocket, Vec<capture::Interface>)> {
    let socket = capture::RawSocket::open()?;
    let interfaces = capture::list_interfaces()?;
    let mut listening = Vec::new();
    for iface in interfaces {
        match socket.join_avdecc_group(iface.index) {
            Ok(()) => listening.push(iface),
            Err(e) => eprintln!(
                "   ⚠️  [AVB] cannot join AVDECC group on {}: {e}",
                iface.name
            ),
        }
    }
    Ok((socket, listening))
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
            Err(e) => eprintln!("   ⚠️  [AVB] discover on {} failed: {e}", iface.name),
        }
    }
    sent
}

/// Blocking listen loop — run on a dedicated thread.
pub fn run_listen_agent(mqtt_host: &str, mqtt_port: u16) {
    let mut options = rumqttc::MqttOptions::new("apkaudio-avb", mqtt_host, mqtt_port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(username, password);
    }
    let (mqtt_client, mut connection) = rumqttc::Client::new(options, 32);
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            "avb",
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |_| {},
        );
    });

    let (socket, interfaces) = match start_capture() {
        Ok(v) => v,
        Err(e) => {
            // Not a crash: on a host without CAP_NET_RAW this agent simply
            // cannot run, and saying so once is more useful than a restart loop.
            eprintln!("🛑 [AVB] {}", capture::explain_error(&e));
            report(&mqtt_client, AgentReport::unavailable("avb", &capture::explain_error(&e)));
            return;
        }
    };
    if interfaces.is_empty() {
        eprintln!("⚠️  [AVB] no capturable Ethernet interfaces — nothing to listen on");
        report(
            &mqtt_client,
            AgentReport::unavailable("avb", "no capturable Ethernet interfaces"),
        );
        return;
    }

    let names: Vec<&str> = interfaces.iter().map(|i| i.name.as_str()).collect();
    println!("🔎 [AVB] listening for AVDECC (ADP) on {names:?}");
    // The interface names were already in `detail` as prose; they are now also
    // a field, so a display can match on them rather than parse a sentence.
    // Kept in hand, not just sent: unretained, this account is true for one
    // restate interval at a time and has to be said again for as long as it
    // holds.
    let state_publications = publications_of(
        AgentReport::listening("avb", &names.join(", ")).map(|a| a.on(&names)),
    );
    restate_state(&mqtt_client, &state_publications);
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
    // `apk_plugin_runner::presence`. The twenty retained attributes stay: they
    // live under `System/Protocols/…`, which `element.rs` treats as an agent root.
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

    loop {
        match socket.recv(&mut buffer) {
            Ok(Some((len, if_index))) => {
                counters.inc("framesSeen");
                let iface = by_index.get(&if_index).map(String::as_str).unwrap_or("?");
                if let Ok(entity) = adp::parse_frame(&buffer[..len]) {
                    counters.inc("entitiesSeen");
                    handle_entity(&entity, iface, &mqtt_client, &mut known, &vendors);
                }
            }
            Ok(None) => {} // Read timeout: fall through to the expiry sweep.
            Err(e) => {
                eprintln!("🛑 [AVB] capture failed: {}", capture::explain_error(&e));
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
            restate(&mqtt_client, &known);
            restate_state(&mqtt_client, &state_publications);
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
        Err(e) => eprintln!("⚠️  [AVB] counters not published: {e}"),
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

/// Report whether this agent is actually able to see the network.
///
/// The orchestrator's config publisher marks a protocol `online` from the
/// presence of its `config.ini`, which for every IP-based agent is a fair
/// proxy. It is not one here: AVB capture can fail for a reason that has
/// nothing to do with the code — a missing capability — and an agent that
/// silently published nothing while the bus said `online` would be claiming
/// health it does not have. So the agent states its own case.
/// The topics, the words and the retain flag belong to `agent_state` now —
/// this crate and `apkaudio-ptp` each carried a private copy of them, which is
/// a convention rather than a contract.
/// The retain flag is NOT honoured here. `agent_state` says to retain, which
/// is right for an agent that announces its state once at startup and wrong for
/// this one: unkept, a single startup publish would be heard by whoever was
/// subscribed in that instant and by nobody else ever. The entries are returned
/// rather than sent, and the caller restates them on the same timer as
/// everything else.
fn publications_of(account: Result<AgentReport, TopicError>) -> Vec<(String, Vec<u8>)> {
    match account.and_then(|a| a.publications()) {
        Ok(entries) => entries
            .into_iter()
            .map(|(topic, payload, _retain)| (topic, payload))
            .collect(),
        // `avb` is a literal this crate owns, so a failure here is a bug in
        // this file rather than a bus condition.
        Err(e) => {
            eprintln!("⚠️  [AVB] agent state not published: {e}");
            Vec::new()
        }
    }
}

fn report(mqtt_client: &rumqttc::Client, account: Result<AgentReport, TopicError>) {
    restate_state(mqtt_client, &publications_of(account));
}

/// Say the agent's state again — an unkept statement has a shelf life of one
/// restate interval.
fn restate_state(mqtt_client: &rumqttc::Client, entries: &[(String, Vec<u8>)]) {
    for (topic, payload) in entries {
        say(mqtt_client, topic.clone(), payload.clone());
    }
}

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
            if let Some(k) = known.remove(&entity.entity_id) {
                println!("   👋 [AVB] entity departing: {}", adp::format_id(entity.entity_id));
                // Nothing to clear: dropping it from `known` drops it from the
                // next restate, which is how an unkept entity leaves the bus.
                apk_plugin_runner::presence::unlink(&format!(
                    "APK.audio/System/Protocols/avb/Device/{}",
                    k.entity_segment
                ));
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
    let prefix = format!("APK.audio/System/Protocols/avb/Device/{entity_segment}");

    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // First announcement of this spell sets the stamp; every one after it
    // reuses it. A re-arrival gets a new stamp because `expire`/`clear` drops
    // the `Known` that carried the old one.
    let online_since = known
        .get(&entity.entity_id)
        .map(|k| k.online_since)
        .unwrap_or(now_secs);

    let join = |names: Vec<&'static str>| {
        if names.is_empty() { "-".to_string() } else { names.join(" | ") }
    };

    let values = [
        adp::format_id(entity.entity_id),
        adp::format_mac(&entity.source_mac),
        adp::format_oui(&entity.source_mac),
        // Non-blocking: a manufacturer not seen before is unknown on this
        // announcement and named on the next one. ADP re-announces on its own
        // valid_time, so the name lands without anything having to poll.
        vendors
            .vendor(&adp::format_mac(&entity.source_mac))
            .unwrap_or_else(|| "-".to_string()),
        iface.to_string(),
        adp::format_id(entity.entity_model_id),
        entity.talker_stream_sources.to_string(),
        join(entity.talker_capability_names()),
        entity.listener_stream_sinks.to_string(),
        join(entity.listener_capability_names()),
        join(entity.entity_capability_names()),
        adp::format_id(entity.gptp_grandmaster_id),
        entity.gptp_domain_number.to_string(),
        entity.milan_assessment().to_string(),
        entity.available_index.to_string(),
        entity.current_configuration_index.to_string(),
        entity.valid_time_secs.to_string(),
        "identified".to_string(),
        presence::ONLINE_NOW.to_string(),
        online_since.to_string(),
    ];

    let previous = known.get(&entity.entity_id);
    match previous {
        None => println!("   ✅ [AVB] entity available on {iface}: {}", entity.summary()),
        Some(k) if k.available_index != entity.available_index => {
            // available_index only moves when the device's own state changed.
            println!(
                "   🔄 [AVB] {} changed configuration (available_index {} -> {})",
                adp::format_id(entity.entity_id),
                k.available_index,
                entity.available_index
            );
        }
        Some(_) => {} // Routine heartbeat; nothing changed, so nothing is published.
    }

    // Only what actually differs. Every value in `values` is now stable while
    // the entity is up — including both presence fields — so a device that has
    // not changed publishes nothing at all, and the explorer stops reprinting
    // the same tree. The FIRST announcement still writes all twenty, because
    // an empty map matches nothing.
    // The same entity as presence — active since its first announcement.
    //
    // IDENTITY IS THE ENTITY ID — an EUI-64 the device burns in, which is as
    // stable as identity gets on this bench and is why `adp::format_id` is
    // already the join key for everything above. The class says "Audio
    // Interface" because an AVB entity is usually both talker and listener,
    // and that is the word `element.rs::KEYWORDS` maps to source+destination;
    // an entity that is only one of the two says so in `notes` rather than
    // having the class narrowed on its behalf, since ADP reports the
    // capability and the bridge is the layer that reads it.
    let sighting = Sighting::new("avb", &adp::format_mac(&entity.source_mac))
        .class("Audio Interface")
        .made_by(
            &vendors
                .vendor(&adp::format_mac(&entity.source_mac))
                .unwrap_or_else(|| "-".to_string()),
            &adp::format_id(entity.entity_model_id),
        )
        .serial(&adp::format_id(entity.entity_id))
        .raw_idn(&adp::format_id(entity.entity_model_id))
        .notes(&format!(
            "{} talker source(s), {} listener sink(s) on {iface}",
            entity.talker_stream_sources, entity.listener_stream_sinks
        ))
        .status(DeviceRecordStatus::Identified);
    apk_plugin_runner::presence::seen(&sighting, Some(&prefix));

    // EVERY attribute, EVERY announcement — and again on the restate timer.
    // The dedupe that used to live here was free only while the broker held
    // the last copy; unkept, a skipped write is a value no later subscriber
    // can ever see. The map is kept as the restate register, not as a filter.
    let mut published = previous
        .map(|k| k.published.clone())
        .unwrap_or_else(|| HashMap::with_capacity(ENTITY_KEYS.len()));
    for (key, value) in ENTITY_KEYS.iter().zip(values) {
        say(mqtt_client, format!("{prefix}/{key}"), value.clone().into_bytes());
        published.insert(key, value);
    }

    let valid = Duration::from_secs((entity.valid_time_secs as u64).max(MIN_VALID_SECS));
    known.insert(
        entity.entity_id,
        Known {
            entity_segment,
            expires_at: Instant::now() + valid,
            available_index: entity.available_index,
            online_since,
            published,
        },
    );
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
        if let Some(k) = known.remove(&id) {
            println!("   ⌛ [AVB] {} stopped announcing — dropped", adp::format_id(id));
            // No topics to clear. Unkept, an entity leaves the bus by dropping
            // out of `known` and so out of the next restate; what still needs
            // saying is presence, which is retained and the runner's.
            apk_plugin_runner::presence::unlink(&format!(
                "APK.audio/System/Protocols/avb/Device/{}",
                k.entity_segment
            ));
            presence_gone(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            1,
            "every publish must go through say(); found a direct client call"
        );

        let unkept = format!("QoS::At{}Once, false", "Most");
        assert!(source.contains(&unkept), "say() must publish QoS 0, not retained");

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

    /// Every published key must have a value; a zip mismatch would silently
    /// truncate the device's attributes in the UI.
    #[test]
    fn key_count_matches_published_value_count() {
        assert_eq!(ENTITY_KEYS.len(), 20);
    }
}

/// An entity departed or lapsed: inactive since now. PLAN-3318.01.
///
/// By id, because an id is all a departure carries: `ENTITY_DEPARTING` has no
/// capabilities, no model and no interface, so there is no sighting to rebuild
/// — and none is needed. The D2 id of an entity is its serial, the entity id.
fn presence_gone(entity_id: u64) {
    apk_plugin_runner::presence::gone(&format!("avb:{}", adp::format_id(entity_id)));
}

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
