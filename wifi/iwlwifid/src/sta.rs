//! Joining a network and carrying its traffic: what the reference does in iwx_auth, iwx_run,
//! iwx_run_stop and iwx_deauth, in iwx_tx and on the receive side after iwx_rx_mpdu_mq, and the
//! part of net80211's state machine a station needs around them (authentication, association,
//! the key handshake through the `wpa` crate, losing the network).
//!
//! No HT, VHT or HE, no aggregation, no power saving, non-QoS data frames only.
//!
//! One rule keeps this simple: nothing that arrives from the card makes the driver send it a
//! command on the spot. Frames and notifications that call for action are queued as `Event`s, and
//! `Mvm::work`, which only the driver's loop calls, acts on them. A command sequence under way is
//! therefore never interleaved with another.
//!
//! A second rule keeps it alive: whoever is in range can send frames in the access point's name
//! as long as they need no key, so what is kept for such frames is bounded (the queues, the
//! answers to a handshake's first message, the lines in the log), and `work` acts on a bounded
//! number of them before the driver's loop serves its other masters again.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::time::{Duration, Instant};

use ieee80211::{
    subtype, AssocRequest, Capability, FrameControl, FrameType, Header, RxOptions, TxOptions,
    TxProtection,
};
use wpa::{Action, Supplicant};

use crate::api::{self, bytes_of, cmd_id, wide_id, RxFrame};
use crate::guard::{self, Bounded, Quota};
use crate::link::{self, DupData, Node, ReplayWindow};
use crate::mvm::Mvm;
use crate::reg::*;
use crate::trans::{Error, Packet, Result};
use crate::wifi::{self, mac, Order, Passphrase, Security, State, Status};

/// The one ring frames go out on: sc->first_data_qid.
const QID: usize = IWX_DQA_MGMT_QUEUE as usize;
/// How long an answer to an authentication or association request is waited for, and how often
/// the request is made. (net80211 waits five seconds once; the firmware's promise to stay on
/// the channel lasts nine beacon intervals.)
const MGMT_TIMEOUT: Duration = Duration::from_millis(500);
const MGMT_TRIES: u32 = 3;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// net80211's IEEE80211_TRANS_WAIT: how long the access point has to be heard again after
/// beacons were missed.
const BMISS_WAIT: Duration = Duration::from_secs(5);
/// IEEE80211_BEACON_MISS_THRES.
const BEACON_MISS_THRES: u32 = 7;
/// iwx_watchdog: a frame the card has not reported on for this long means the card is stuck.
const TX_WATCHDOG: Duration = Duration::from_secs(15);
/// Received frames the network stack has not taken yet; more are dropped.
const RX_QUEUE_MAX: usize = 512;
/// How many management frames and notifications wait for `work` at most, and how many of them
/// one turn of it acts on.
const EVENTS_MAX: usize = 16;
const EVENTS_PER_TURN: usize = 8;
/// The same for the frames of the key handshake, each of which may cost a transmission.
const EAPOL_MAX: usize = 4;
const EAPOL_PER_TURN: usize = 2;
/// How many first messages of one key handshake are answered. Nothing authenticates that
/// message, and each is taken as the access point starting over (the last one counts, as the
/// `wpa` crate has it); an access point repeats it a few times, a second apart, and gives up.
const MSG1_PER_HANDSHAKE: u32 = 16;
/// How many lines one key handshake may write to the log.
const HANDSHAKE_LOG_LINES: u32 = 8;
/// The reasons an access point gives for ending a connection whose key handshake failed, which
/// with a passphrase means a wrong one: the authentication is no longer valid, the integrity
/// check failed, the four-way handshake timed out, 802.1X authentication failed.
const HANDSHAKE_REASONS: [u16; 4] = [2, 14, 15, 23];
/// IEEE80211_REASON_AUTH_LEAVE: "the station is leaving".
const REASON_AUTH_LEAVE: u16 = 3;
const ETHERTYPE_EAPOL: u16 = 0x888e;
const ETHERTYPE_IPV4: u16 = 0x0800;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The authentication request is out.
    Auth,
    /// The association request is out.
    Assoc,
    /// Associated to a WPA2 network; the keys are being agreed on.
    Handshake,
    Connected,
}

/// What the user asked to join.
struct Target {
    ssid: Vec<u8>,
    passphrase: Option<Passphrase>,
    /// A scan was already made for it.
    scanned: bool,
}

/// Something from the card that `work` has to act on.
enum Event {
    /// A management frame from the access point, other than a beacon.
    Mgmt(Vec<u8>),
    /// The first beacon after association: the firmware can be told when DTIMs are.
    DtimKnown,
    BeaconsMissed(u32),
}

/// An EAPOL frame from the access point, for `work` to give to the supplicant.
struct Eapol {
    /// From its 802.1X header.
    frame: Vec<u8>,
    /// It came encrypted with the pairwise key.
    protected: bool,
}

/// A network being joined or joined.
struct Conn {
    ssid: Vec<u8>,
    security: Security,
    node: Node,
    /// The channel is one the card must hear a network on before it transmits there.
    passive_channel: bool,
    /// The RSN element of the association request, and the supplicant that was given it.
    own_rsn_ie: Option<Vec<u8>>,
    supplicant: Option<Supplicant>,
    phase: Phase,
    deadline: Instant,
    tries: u32,
    // IWX_FLAG_PHY_ACTIVE, _MAC_ACTIVE, _BINDING_ACTIVE, _STA_ACTIVE, _TE_ACTIVE of the reference.
    phy_active: bool,
    mac_active: bool,
    binding_active: bool,
    sta_active: bool,
    te_active: bool,
    /// iwx_run was done: the firmware knows the station as associated.
    running: bool,
    /// The firmware was told the DTIM timing after association (iwx_mac_ctxt_task).
    dtim_synced: bool,
    dtim_event_queued: bool,
    bmiss_event_queued: bool,
    /// What is left of `MSG1_PER_HANDSHAKE` and of `HANDSHAKE_LOG_LINES` in this handshake.
    msg1: Quota,
    handshake_log: Quota,
    /// The handshake's second message went out: the access point has seen what the passphrase
    /// makes of its first.
    msg2_sent: bool,
    /// Frames came that do not fit one handshake with one access point: more first messages
    /// than are answered, or an integrity code made with another key.
    disturbed: bool,
    /// The receive side of the installed keys: the pairwise one, and the group ones by index.
    pairwise: Option<ReplayWindow>,
    group: [Option<ReplayWindow>; 4],
    dup: DupData,
    /// Data may flow: the keys are in, or the network has none.
    port_open: bool,
    signal_dbm: i32,
    /// The rate the firmware last said it transmits at, in 500 kb/s.
    tx_rate: Option<u8>,
    bmiss_deadline: Option<Instant>,
    /// Since when a frame has been waiting for the card's word on it.
    tx_pending_since: Option<Instant>,
    /// The card's status for the last frame it could not send.
    last_tx_fail: Option<u32>,
    connected_at: Option<Instant>,
}

impl Conn {
    /// Whether one more line about the key handshake may go to the log.
    fn handshake_line(&mut self) -> bool {
        if !self.handshake_log.take() {
            return false;
        }
        if self.handshake_log.spent() {
            log::info!("more frames of this key handshake are not told here");
        }
        true
    }
}

/// What `Mvm` keeps for this layer.
pub struct Station {
    /// The system's random numbers, for the handshake's nonce.
    rand: File,
    pending: Option<Target>,
    conn: Option<Conn>,
    /// The network that could not be joined, and why.
    failed: Option<(Vec<u8>, String)>,
    events: Bounded<Event>,
    eapol: Bounded<Eapol>,
    /// Ethernet frames for the network stack.
    rxq: VecDeque<Vec<u8>>,
    /// The card has to be started again (a command failed where the reference restarts).
    pub(crate) restart_wanted: bool,
    rx_dropped: u64,
    tx_dropped: u64,
    /// For the log: frames the card sent, could not send, and how often it had to try again;
    /// frames handed to the network stack.
    tx_ok: u64,
    tx_failed: u64,
    tx_retries: u64,
    rx_frames: u64,
    /// For the log, once per connection: whether received frames still carry the CCMP MIC.
    mic_checks: u32,
}

impl Station {
    pub fn new(rand: File) -> Station {
        Station {
            rand,
            pending: None,
            conn: None,
            failed: None,
            events: Bounded::new(EVENTS_MAX),
            eapol: Bounded::new(EAPOL_MAX),
            rxq: VecDeque::new(),
            restart_wanted: false,
            rx_dropped: 0,
            tx_dropped: 0,
            tx_ok: 0,
            tx_failed: 0,
            tx_retries: 0,
            rx_frames: 0,
            mic_checks: 0,
        }
    }

    /// Nothing is joined, being joined or asked for: scans may run.
    pub(crate) fn is_idle(&self) -> bool {
        self.conn.is_none() && self.pending.is_none()
    }
}

fn status_cmd_ok(resp: &Packet) -> Option<u32> {
    // struct iwx_cmd_response: one word.
    (resp.data.len() == 4).then(|| u32::from_le_bytes(resp.data[..4].try_into().unwrap()))
}

impl Mvm {
    // ---- For the schemes ----

    /// Takes an order from the `control` file. `work` then carries it out.
    pub fn order(&mut self, order: Order) {
        log::info!("order: {order:?}");
        match order {
            Order::Scan => {
                if self.st.is_idle() && self.running && self.scanning.is_none() {
                    if let Err(error) = self.scan() {
                        log::error!("scan failed: {error}");
                    }
                }
            }
            Order::Connect { ssid, passphrase } => {
                self.st.failed = None;
                self.st.pending = Some(Target {
                    ssid,
                    passphrase,
                    scanned: false,
                });
            }
            Order::Disconnect => {
                self.st.pending = None;
                self.st.failed = None;
                if self.st.conn.is_some() {
                    self.leave(true);
                }
            }
        }
    }

    pub fn status(&self) -> Status {
        let st = &self.st;
        let state = match (&st.conn, &st.pending, &st.failed) {
            (Some(conn), None, _) if conn.phase == Phase::Connected => State::Connected,
            (Some(_), _, _) | (_, Some(_), _) => State::Connecting,
            (None, None, Some(_)) => State::Failed,
            (None, None, None) if self.scanning.is_some() => State::Scanning,
            (None, None, None) => State::Idle,
        };
        let conn = st.conn.as_ref().filter(|_| st.pending.is_none());
        Status {
            state,
            ssid: st
                .pending
                .as_ref()
                .map(|target| target.ssid.clone())
                .or_else(|| conn.map(|conn| conn.ssid.clone()))
                .or_else(|| st.failed.as_ref().map(|(ssid, _)| ssid.clone())),
            bssid: conn.map(|conn| conn.node.bssid),
            signal_dbm: conn.map(|conn| conn.signal_dbm),
            channel: conn.map(|conn| conn.node.channel),
            reason: st.failed.as_ref().map(|(_, reason)| reason.clone()),
            mac: self.nvm.hw_addr,
        }
    }

    /// The driver's loop should look again soon: an answer is being waited for.
    pub fn in_a_hurry(&self) -> bool {
        self.st.pending.is_some()
            || self
                .st
                .conn
                .as_ref()
                .is_some_and(|conn| conn.phase != Phase::Connected)
    }

    /// `work` did not get to everything in its turn: the driver's loop comes round again
    /// without waiting for anything else to happen.
    pub fn work_left(&self) -> bool {
        !self.st.events.is_empty() || !self.st.eapol.is_empty()
    }

    pub fn rx_available(&self) -> usize {
        self.st.rxq.len()
    }

    /// The next Ethernet frame received from the network.
    pub fn rx_pop(&mut self) -> Option<Vec<u8>> {
        self.st.rxq.pop_front()
    }

    /// An Ethernet frame from the network stack, to the network. Dropped while not connected
    /// and when the card does not keep up: the stack is never made to wait.
    pub fn tx_ethernet(&mut self, ethernet: &[u8]) {
        let Some(conn) = self.st.conn.as_ref() else {
            return;
        };
        if !conn.port_open || conn.phase != Phase::Connected {
            return;
        }
        if ethernet.len() < 14 || ethernet.len() > 1514 || ethernet[6..12] != self.nvm.hw_addr {
            return;
        }
        if self.trans.txq_full(QID) {
            self.st.tx_dropped += 1;
            return;
        }
        let protection = if conn.security == Security::Wpa2 {
            TxProtection::BitOnly
        } else {
            TxProtection::None
        };
        let Ok(frame) = ieee80211::ethernet_to_data_frame(
            ethernet,
            conn.node.bssid,
            &TxOptions {
                tid: None,
                protection,
            },
        ) else {
            return;
        };
        if self.tx_frame(&frame, false).is_err() {
            self.st.tx_dropped += 1;
        }
    }

    // ---- The driver's loop ----

    /// Acts on what has been queued: what the card reported, the user's order, time running
    /// out. Called by the driver's loop on every turn, and by nothing else. One call acts on a
    /// bounded number of frames, however many wait and however many arrive while it does; what
    /// is left makes `work_left` true.
    pub fn work(&mut self) {
        for event in self.st.events.turn(EVENTS_PER_TURN) {
            self.handle_event(event);
        }
        for eapol in self.st.eapol.turn(EAPOL_PER_TURN) {
            self.handle_eapol(eapol);
        }
        self.start_pending();
        self.check_deadlines();
    }

    /// The card was stopped (an error, a restart): whatever was joined is gone with the firmware.
    pub(crate) fn card_stopped(&mut self) {
        if self.st.conn.take().is_some() {
            log::warn!("the connection is gone with the firmware");
        }
        self.bss.pin(None);
        self.st.events.clear();
        self.st.eapol.clear();
        self.st.rxq.clear();
        self.st.restart_wanted = false;
    }

    fn fail(&mut self, ssid: Vec<u8>, reason: String) {
        log::warn!("could not join {}: {reason}", wifi::ssid_for_log(&ssid));
        self.st.failed = Some((ssid, reason));
    }

    /// Gives up the network being joined, with the reason for the user.
    fn fail_conn(&mut self, reason: String) {
        let Some(ssid) = self.st.conn.as_ref().map(|conn| conn.ssid.clone()) else {
            return;
        };
        self.leave(true);
        self.fail(ssid, reason);
    }

    /// Starts on the user's order to join a network, once nothing stands in its way.
    fn start_pending(&mut self) {
        // A card that is about to be started again is left alone until it is back.
        if self.st.pending.is_none() || self.st.restart_wanted || self.trans.fatal() {
            return;
        }
        if !self.running {
            if !self.restart_pending() {
                let target = self.st.pending.take().unwrap();
                self.fail(target.ssid, "the wireless card does not start".into());
            }
            return;
        }
        if self.st.conn.is_some() {
            self.leave(true);
        }
        if self.scanning.is_some() || self.st.restart_wanted {
            return;
        }
        let Some(mut target) = self.st.pending.take() else {
            return;
        };
        // Networks last heard long ago are no candidates.
        self.bss.expire(Instant::now());
        match self.bss.strongest(&target.ssid).cloned() {
            Some(bss) => self.connect(target, bss),
            None if !target.scanned => match self.scan() {
                Ok(()) => {
                    target.scanned = true;
                    self.st.pending = Some(target);
                }
                Err(error) => self.fail(target.ssid, format!("the card could not scan ({error})")),
            },
            None => self.fail(target.ssid, "network not found".into()),
        }
    }

    fn connect(&mut self, target: Target, bss: wifi::Bss) {
        let security = bss.security();
        let refusal = match (security, &target.passphrase) {
            (Security::Unsupported, _) => {
                Some("the network's security is not supported (only open networks and WPA2 with a passphrase are)")
            }
            (Security::Wpa2, None) => Some("the network needs a passphrase"),
            (Security::Open, Some(_)) => Some("the network is open, but a passphrase was given"),
            _ => None,
        };
        if let Some(reason) = refusal {
            return self.fail(target.ssid, reason.into());
        }
        let channel = bss.channel();
        let Some(chan) = self.channels.iter().find(|c| c.number == channel).copied() else {
            return self.fail(
                target.ssid,
                format!("channel {channel} is not allowed for this card here"),
            );
        };
        let is_2ghz = !chan.is_5ghz;
        let rates = link::negotiate_rates(&bss.rates(), is_2ghz);
        if rates.is_empty() {
            return self.fail(
                target.ssid,
                "the network has no rate this driver can use".into(),
            );
        }
        let myaddr = self.nvm.hw_addr;
        let bssid = bss.beacon.bssid;
        let capability = bss.beacon.capability;
        let (dtim_count, dtim_period) = bss.tim.unwrap_or((0, 0));
        let node = Node {
            myaddr,
            bssid,
            channel,
            is_2ghz,
            rates,
            short_preamble: capability.short_preamble(),
            short_slot: !is_2ghz || capability.short_slot_time(),
            erp_protection: bss.erp_protection,
            beacon_interval: bss.beacon.beacon_interval,
            dtim_count,
            dtim_period,
            beacon_tsf: bss.beacon.timestamp,
            beacon_rstamp: bss.rstamp,
            aid: 0,
        };

        let mut own_rsn_ie = None;
        let mut supplicant = None;
        if let Some(passphrase) = &target.passphrase {
            let rsn = wpa::build_rsn_ie().to_vec();
            let mut pmk = wifi::pmk(passphrase.as_str(), &target.ssid);
            let made = Supplicant::new(pmk, myaddr, bssid, rsn.clone(), bss.beacon.rsn.clone());
            guard::wipe(&mut pmk);
            match made {
                Ok(s) => supplicant = Some(s),
                Err(error) => {
                    return self.fail(
                        target.ssid,
                        format!("the key handshake could not be prepared ({error})"),
                    )
                }
            }
            own_rsn_ie = Some(rsn);
        }

        log::info!(
            "joining {} at {} on channel {} ({}, {} dBm, {})",
            wifi::ssid_for_log(&target.ssid),
            mac(&bssid),
            channel,
            if is_2ghz { "2.4 GHz" } else { "5 GHz" },
            bss.signal_dbm,
            security.as_str()
        );
        self.st.mic_checks = 0;
        self.st.rx_dropped = 0;
        self.st.tx_dropped = 0;
        self.st.tx_ok = 0;
        self.st.tx_failed = 0;
        self.st.tx_retries = 0;
        self.st.rx_frames = 0;
        self.bss.pin(Some(bssid));
        self.st.conn = Some(Conn {
            ssid: target.ssid,
            security,
            node,
            passive_channel: chan.passive(),
            own_rsn_ie,
            supplicant,
            phase: Phase::Auth,
            deadline: Instant::now() + MGMT_TIMEOUT,
            tries: 0,
            phy_active: false,
            mac_active: false,
            binding_active: false,
            sta_active: false,
            te_active: false,
            running: false,
            dtim_synced: false,
            dtim_event_queued: false,
            bmiss_event_queued: false,
            msg1: Quota::new(MSG1_PER_HANDSHAKE),
            handshake_log: Quota::new(HANDSHAKE_LOG_LINES),
            msg2_sent: false,
            disturbed: false,
            pairwise: None,
            group: [None, None, None, None],
            dup: DupData::default(),
            port_open: false,
            signal_dbm: bss.signal_dbm,
            tx_rate: None,
            bmiss_deadline: None,
            tx_pending_since: None,
            last_tx_fail: None,
            connected_at: None,
        });

        if let Err(error) = self.auth() {
            log::error!("could not prepare the card for the network: {error}");
            return self.fail_conn(format!(
                "the card could not be prepared for the network ({error})"
            ));
        }
        self.send_mgmt_request();
    }

    /// Sends the request of the present phase: authentication (open system) or association.
    fn send_mgmt_request(&mut self) {
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };
        conn.deadline = Instant::now() + MGMT_TIMEOUT;
        let node = &conn.node;
        let frame = match conn.phase {
            Phase::Auth => ieee80211::build_auth_request(node.myaddr, node.bssid),
            Phase::Assoc => {
                let mut capability = Capability::ESS;
                if conn.security != Security::Open {
                    capability |= Capability::PRIVACY;
                }
                if node.short_preamble {
                    capability |= Capability::SHORT_PREAMBLE;
                }
                if node.is_2ghz && node.short_slot {
                    capability |= Capability::SHORT_SLOT_TIME;
                }
                let rates = link::own_rates(&node.rates, node.is_2ghz);
                ieee80211::build_assoc_request(
                    node.myaddr,
                    node.bssid,
                    &AssocRequest {
                        capability: Capability(capability),
                        // The same the firmware is told (iwx_mac_ctxt_cmd_fill_sta).
                        listen_interval: 10,
                        ssid: &conn.ssid,
                        rates: &rates,
                        rsn: conn.own_rsn_ie.as_deref(),
                        extra: &[],
                    },
                )
            }
            _ => return,
        };
        if let Err(error) = self.tx_frame(&frame, false) {
            log::warn!("could not send the request: {error}");
        }
    }

    fn check_deadlines(&mut self) {
        let now = Instant::now();
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };

        if self.st.restart_wanted {
            return;
        }
        if conn
            .tx_pending_since
            .is_some_and(|since| now.duration_since(since) > TX_WATCHDOG)
        {
            log::error!("device timeout");
            self.trans.dump_driver_status();
            self.trans.dump_boot_state();
            self.st.restart_wanted = true;
            return;
        }

        match conn.phase {
            Phase::Auth | Phase::Assoc if now >= conn.deadline => {
                conn.tries += 1;
                if conn.tries < MGMT_TRIES {
                    // The firmware may have stopped holding the channel for us.
                    if !conn.te_active {
                        let duration = Self::session_protection_duration(&conn.node);
                        if self.schedule_session_protection(duration).is_err() {
                            return self.fail_conn(
                                "the card did not stay on the network's channel".into(),
                            );
                        }
                    }
                    self.send_mgmt_request();
                } else {
                    let what = if conn.phase == Phase::Auth {
                        "authentication"
                    } else {
                        "association"
                    };
                    let reason = match conn.last_tx_fail {
                        Some(status) if conn.passive_channel => format!(
                            "the card may not transmit on channel {} yet (status {status:#x}): it has to hear \
                             a network there first, and the rules of the country it found do not allow it otherwise",
                            conn.node.channel
                        ),
                        Some(status) => format!("the {what} request could not be sent (status {status:#x})"),
                        None => format!("the access point did not answer the {what} request"),
                    };
                    self.fail_conn(reason);
                }
            }
            Phase::Handshake if now >= conn.deadline => {
                // A wrong passphrase shows as an access point that goes on as if it had no
                // answer to its first message. Not every handshake that ends so has that cause.
                let reason = if conn.disturbed {
                    "the key handshake was disturbed: frames that do not belong to it came in the access point's name"
                } else if conn.msg2_sent {
                    "the network did not accept the passphrase"
                } else {
                    "the access point did not start the key handshake"
                };
                self.fail_conn(reason.into());
            }
            Phase::Connected if conn.bmiss_deadline.is_some_and(|deadline| now >= deadline) => {
                log::warn!("the access point is no longer heard; the connection is lost");
                self.leave(true);
            }
            _ => {}
        }
    }

    fn handle_event(&mut self, event: Event) {
        match event {
            Event::Mgmt(frame) => self.handle_mgmt(&frame),
            Event::DtimKnown => self.dtim_known(),
            Event::BeaconsMissed(missed) => self.beacons_missed(missed),
        }
    }

    fn handle_mgmt(&mut self, frame: &[u8]) {
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };
        let Ok(fc) = FrameControl::parse(frame) else {
            return;
        };
        match fc.subtype() {
            subtype::AUTH if conn.phase == Phase::Auth => {
                let Ok(auth) = ieee80211::parse_auth(frame) else {
                    return;
                };
                if auth.algorithm != 0 || auth.sequence != 2 {
                    return;
                }
                if auth.status != 0 {
                    return self.fail_conn(format!(
                        "the access point refused authentication (status {})",
                        auth.status
                    ));
                }
                log::info!("authenticated");
                conn.phase = Phase::Assoc;
                conn.tries = 0;
                conn.last_tx_fail = None;
                self.send_mgmt_request();
            }
            subtype::ASSOC_RESPONSE if conn.phase == Phase::Assoc => {
                let Ok(resp) = ieee80211::parse_assoc_response(frame) else {
                    return;
                };
                if resp.status != 0 {
                    return self.fail_conn(format!(
                        "the access point refused association (status {})",
                        resp.status
                    ));
                }
                let rates: Vec<u8> = resp.rates.iter().map(|rate| rate.0).collect();
                self.associated(resp.aid, &rates);
            }
            subtype::DEAUTH | subtype::DISASSOC => {
                let Ok(end) = ieee80211::parse_disconnect(frame) else {
                    return;
                };
                let what = if end.deauth {
                    "deauthenticated"
                } else {
                    "disassociated"
                };
                match conn.phase {
                    Phase::Connected => {
                        log::warn!(
                            "{what} by the access point (reason {}); the connection is lost",
                            end.reason
                        );
                        self.leave(!end.deauth);
                    }
                    Phase::Handshake => {
                        let passphrase = conn.msg2_sent
                            && !conn.disturbed
                            && HANDSHAKE_REASONS.contains(&end.reason);
                        self.fail_conn(if passphrase {
                            format!(
                                "the network did not accept the passphrase (the access point ended the connection, reason {})",
                                end.reason
                            )
                        } else {
                            format!(
                                "the access point ended the connection during the key handshake (reason {})",
                                end.reason
                            )
                        })
                    }
                    _ => self.fail_conn(format!(
                        "the access point ended the connection (reason {})",
                        end.reason
                    )),
                }
            }
            _ => {}
        }
    }

    /// The association response came: the firmware is told (iwx_run), and on a network with
    /// keys the handshake is awaited.
    fn associated(&mut self, aid: u16, ap_rates: &[u8]) {
        // An identifier no access point may give is not passed on to the firmware.
        if !link::valid_aid(aid) {
            return self.fail_conn(format!(
                "the access point gave an association identifier that is not allowed ({aid})"
            ));
        }
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };
        conn.node.aid = aid;
        let rates = link::negotiate_rates(ap_rates, conn.node.is_2ghz);
        if !rates.is_empty() {
            conn.node.rates = rates;
        }
        // The freshest word on the access point's beacons.
        if let Some(bss) = self.bss.get(&conn.node.bssid) {
            conn.node.beacon_tsf = bss.beacon.timestamp;
            conn.node.beacon_rstamp = bss.rstamp;
            if let Some((count, period)) = bss.tim {
                conn.node.dtim_count = count;
                conn.node.dtim_period = period;
            }
        }
        log::info!("associated, with identifier {aid}");

        if let Err(error) = self.run() {
            log::error!("could not tell the card of the association: {error}");
            return self.fail_conn(format!("the card did not take the association ({error})"));
        }
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };
        if conn.security == Security::Wpa2 {
            conn.phase = Phase::Handshake;
            conn.deadline = Instant::now() + HANDSHAKE_TIMEOUT;
        } else {
            conn.phase = Phase::Connected;
            conn.port_open = true;
            conn.connected_at = Some(Instant::now());
            log::info!(
                "connected to {} (an open network)",
                wifi::ssid_for_log(&conn.ssid)
            );
        }
    }

    /// An EAPOL frame from the access point: the supplicant says what to do, in which order.
    fn handle_eapol(&mut self, eapol: Eapol) {
        let st = &mut self.st;
        let Some(conn) = st.conn.as_mut() else { return };
        let Some(supplicant) = conn.supplicant.as_mut() else {
            return;
        };
        // What counts is the key now, not when the frame came: one that waited in the clear
        // while the key went in is as little taken as one that comes after.
        if !eapol.protected && conn.pairwise.is_some() {
            st.rx_dropped += 1;
            return;
        }
        let message_1 = guard::is_handshake_message_1(&eapol.frame);
        if message_1 && !conn.msg1.take() {
            conn.disturbed = true;
            st.rx_dropped += 1;
            return;
        }
        let rand = &mut st.rand;
        let mut random_ok = true;
        let result = supplicant.handle_eapol(&eapol.frame, &mut |nonce| {
            if rand.read_exact(nonce).is_err() {
                random_ok = false;
            }
        });
        if !random_ok {
            return self.fail_conn("no random numbers for the key handshake".into());
        }
        let mut actions = match result {
            Ok(actions) => actions,
            // Found in a frame whose integrity code was right: the access point's own word.
            Err(wpa::Error::RsnIeMismatch) => {
                return self.fail_conn(
                    "the network's security settings changed during the handshake".into(),
                );
            }
            Err(error) => {
                // A code made with another key: the frame is not of this handshake, or the
                // first message it answers was pushed aside by one that is not.
                if matches!(error, wpa::Error::BadMic) {
                    conn.disturbed = true;
                }
                if conn.handshake_line() {
                    log::info!("EAPOL frame dropped: {error}");
                }
                return;
            }
        };
        // Only the first message can be made up by anyone; what the access point proved to be
        // its own may always be told.
        if !message_1 {
            conn.handshake_log = Quota::new(HANDSHAKE_LOG_LINES);
        }
        if conn.handshake_line() {
            log::info!("key handshake: {actions:?}");
        }
        self.run_actions(&actions, message_1);
        for action in &mut actions {
            match action {
                Action::InstallPairwiseKey { tk } => guard::wipe(tk),
                Action::InstallGroupKey { gtk, .. } => guard::wipe(gtk),
                _ => {}
            }
        }
    }

    /// Does what the supplicant said to do about a frame, in its order.
    fn run_actions(&mut self, actions: &[Action], message_1: bool) {
        let key_follows = actions.iter().any(|action| {
            matches!(
                action,
                Action::InstallPairwiseKey { .. } | Action::InstallGroupKey { .. }
            )
        });
        for action in actions {
            let Some(conn) = self.st.conn.as_mut() else {
                return;
            };
            match action {
                Action::Send(eapol) => {
                    // Encrypted exactly if a pairwise key is installed at this moment.
                    let protection = if conn.pairwise.is_some() {
                        TxProtection::BitOnly
                    } else {
                        TxProtection::None
                    };
                    let handshake = !conn.port_open;
                    let node = &conn.node;
                    let mut ethernet = Vec::with_capacity(14 + eapol.len());
                    ethernet.extend_from_slice(&node.bssid);
                    ethernet.extend_from_slice(&node.myaddr);
                    ethernet.extend_from_slice(&ETHERTYPE_EAPOL.to_be_bytes());
                    ethernet.extend_from_slice(eapol);
                    let Ok(frame) = ieee80211::ethernet_to_data_frame(
                        &ethernet,
                        node.bssid,
                        &TxOptions {
                            tid: None,
                            protection,
                        },
                    ) else {
                        return;
                    };
                    if let Err(error) = self.tx_frame(&frame, handshake) {
                        // Keys the access point was not told are in use are not put to use.
                        if key_follows {
                            return self.fail_conn(format!(
                                "the key handshake's last message could not be sent ({error})"
                            ));
                        }
                        if self.st.conn.as_mut().is_some_and(Conn::handshake_line) {
                            log::warn!("could not send the handshake's answer: {error}");
                        }
                        return;
                    }
                    if message_1 {
                        self.set_flag(|conn| conn.msg2_sent = true);
                    }
                    // Before a key changes the frame is out, encrypted or not as decided. An
                    // answer that no key follows (to the first message, which anyone can send)
                    // is not waited for.
                    if key_follows {
                        self.wait_tx_empty(Duration::from_millis(300));
                    }
                }
                Action::InstallPairwiseKey { tk } => {
                    if let Err(error) = self.install_key(0, tk, false) {
                        return self.fail_conn(format!("the card did not take the key ({error})"));
                    }
                    if let Some(conn) = self.st.conn.as_mut() {
                        conn.pairwise = Some(ReplayWindow::new(0));
                    }
                }
                Action::InstallGroupKey {
                    key_index,
                    gtk,
                    rsc,
                } => {
                    // A group key has index 1 to 3; 0 is the pairwise key's place.
                    if !(1..=3).contains(key_index) {
                        log::warn!("group key with index {key_index} refused");
                        if conn.phase == Phase::Handshake {
                            return self.fail_conn(format!(
                                "the access point gave a group key with an index that is not allowed ({key_index})"
                            ));
                        }
                        continue;
                    }
                    if let Err(error) = self.install_key(*key_index, gtk, true) {
                        return self
                            .fail_conn(format!("the card did not take the group key ({error})"));
                    }
                    if let Some(conn) = self.st.conn.as_mut() {
                        let rsc = u64::from_le_bytes([
                            rsc[0], rsc[1], rsc[2], rsc[3], rsc[4], rsc[5], 0, 0,
                        ]);
                        conn.group[usize::from(*key_index)] = Some(ReplayWindow::new(rsc));
                    }
                }
                Action::Complete => {
                    conn.port_open = true;
                    // The next handshake, for new keys, has its own allowances.
                    conn.msg1 = Quota::new(MSG1_PER_HANDSHAKE);
                    conn.handshake_log = Quota::new(HANDSHAKE_LOG_LINES);
                    conn.disturbed = false;
                    if conn.phase == Phase::Handshake {
                        conn.phase = Phase::Connected;
                        conn.connected_at = Some(Instant::now());
                        log::info!(
                            "connected to {} (WPA2, keys installed)",
                            wifi::ssid_for_log(&conn.ssid)
                        );
                    } else {
                        log::info!("the pairwise key was renewed");
                    }
                }
            }
        }
    }

    /// iwx_add_sta_key with iwx_mld_set_sta_key_cmd: a CCMP key into the card, which then
    /// encrypts and decrypts with it.
    fn install_key(&mut self, key_id: u8, key: &[u8; 16], group: bool) -> Result<()> {
        let sec_key_ver = u32::from(
            self.fw()
                .lookup_cmd_ver(IWX_DATA_PATH_GROUP, IWX_SEC_KEY_CMD),
        );
        if sec_key_ver == 0 || sec_key_ver == IWX_FW_CMD_VER_UNKNOWN {
            // iwx_add_sta_key_cmd, for firmware older than the driver loads.
            return Err(Error::Unsupported("keys by IWX_ADD_STA_KEY"));
        }
        let mut cmd = link::sec_key_cmd(key_id, key, group, false);
        let sent = self.cmd(
            wide_id(IWX_DATA_PATH_GROUP, IWX_SEC_KEY_CMD),
            bytes_of(&cmd),
        );
        // The card has the key now (and its ring no longer, see `Trans::send_cmd`).
        cmd = api::zeroed();
        std::hint::black_box(&cmd);
        sent
    }

    /// iwx_mac_ctxt_task: after association, once a beacon has told when DTIMs are.
    fn dtim_known(&mut self) {
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };
        conn.dtim_event_queued = false;
        if !conn.running || conn.dtim_synced {
            return;
        }
        let Some(bss) = self.bss.get(&conn.node.bssid) else {
            return;
        };
        let Some((count, period)) = bss.tim else {
            return;
        };
        conn.node.dtim_count = count;
        conn.node.dtim_period = period;
        conn.node.beacon_tsf = bss.beacon.timestamp;
        conn.node.beacon_rstamp = bss.rstamp;
        conn.dtim_synced = true;
        let cmd = link::mac_ctxt_cmd(&conn.node, IWX_FW_CTXT_ACTION_MODIFY, true);
        if let Err(error) = self.cmd(IWX_MAC_CONTEXT_CMD, bytes_of(&cmd)) {
            log::error!("failed to update MAC: {error}");
        }
        self.unprotect_session();
    }

    /// iwx_rx_bmiss's reaction: ask the access point whether it is still there, and give it
    /// a while to be heard.
    fn beacons_missed(&mut self, missed: u32) {
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };
        conn.bmiss_event_queued = false;
        if conn.phase != Phase::Connected || conn.bmiss_deadline.is_some() {
            return;
        }
        log::warn!("{missed} beacons missed; checking if the access point is still there");
        conn.bmiss_deadline = Some(Instant::now() + BMISS_WAIT);
        let rates = link::own_rates(&conn.node.rates, conn.node.is_2ghz);
        let frame = ieee80211::build_probe_request(conn.node.myaddr, &conn.ssid, &rates);
        let _ = self.tx_frame(&frame, false);
    }

    // ---- Commands: iwx_auth, iwx_run, iwx_run_stop, iwx_deauth and what they call ----

    fn cmd_async(&mut self, id: u32, payload: &[u8]) -> Result<()> {
        self.trans.send_cmd(id, IWX_CMD_ASYNC, payload).map(|_| ())
    }

    /// iwx_send_cmd_pdu_status: a command whose answer is one status word.
    fn cmd_status(&mut self, id: u32, payload: &[u8]) -> Result<u32> {
        let resp = self.cmd_resp(id, payload)?;
        status_cmd_ok(&resp).ok_or(Error::CmdFailed(id))
    }

    fn node(&self) -> Result<Node> {
        self.st
            .conn
            .as_ref()
            .map(|conn| conn.node.clone())
            .ok_or(Error::Invalid("no network"))
    }

    fn phy_ctxt_cmd(&mut self, node: &Node, action: u32) -> Result<()> {
        let cmdver = self
            .fw()
            .lookup_cmd_ver(IWX_LONG_GROUP, IWX_PHY_CONTEXT_CMD);
        if cmdver != 3 && cmdver != 4 {
            log::error!("firmware does not support phy-context-cmd v3/v4");
            return Err(Error::Unsupported("PHY context command before version 3"));
        }
        // The reference has a second layout for firmware without this capability.
        if !self.fw().has_capa(IWX_UCODE_TLV_CAPA_ULTRA_HB_CHANNELS) {
            return Err(Error::Unsupported(
                "PHY context command without the wide channel field",
            ));
        }
        let cdb = self.fw().has_capa(IWX_UCODE_TLV_CAPA_CDB_SUPPORT);
        let cmd = link::phy_ctxt_cmd(node, action, cdb, self.rlc_v2(), self.valid_rx_ant());
        self.cmd(IWX_PHY_CONTEXT_CMD, bytes_of(&cmd))
    }

    fn rlc_v2(&self) -> bool {
        self.fw()
            .lookup_cmd_ver(IWX_DATA_PATH_GROUP, IWX_RLC_CONFIG_CMD)
            == 2
    }

    fn binding_cmd(&mut self, node: &Node, action: u32) -> Result<()> {
        let cdb = self.fw().has_capa(IWX_UCODE_TLV_CAPA_CDB_SUPPORT);
        let cmd = link::binding_cmd(node, action, cdb);
        match self.cmd_status(IWX_BINDING_CONTEXT_CMD, bytes_of(&cmd))? {
            0 => Ok(()),
            _ => Err(Error::CmdFailed(IWX_BINDING_CONTEXT_CMD)),
        }
    }

    /// iwx_add_sta_cmd and iwx_drain_sta: both answer with a status.
    fn add_sta(&mut self, cmd: &link::AddStaCmd) -> Result<()> {
        let status = self.cmd_status(IWX_ADD_STA, bytes_of(cmd))?;
        if status & IWX_ADD_STA_STATUS_MASK != IWX_ADD_STA_SUCCESS {
            return Err(Error::CmdFailed(IWX_ADD_STA));
        }
        Ok(())
    }

    fn scd_queue_ver3(&self) -> Result<()> {
        let cmd_ver = self
            .fw()
            .lookup_cmd_ver(IWX_DATA_PATH_GROUP, IWX_SCD_QUEUE_CONFIG_CMD);
        if cmd_ver != 3 {
            // Version 0 (IWX_SCD_QUEUE_CFG) is for firmware older than the driver loads.
            log::error!("unsupported SCD_QUEUE_CFG command version {cmd_ver}");
            return Err(Error::Unsupported("queue configuration command version"));
        }
        Ok(())
    }

    /// iwx_enable_mgmt_queue with iwx_enable_txq: the ring frames go out on, opened in the firmware.
    fn enable_mgmt_queue(&mut self) -> Result<()> {
        self.scd_queue_ver3()?;
        self.trans.txq_reset(QID);
        let (bc_tbl, tfdq) = self.trans.txq_addrs(QID);
        let cmd = link::scd_queue_add(IWX_MGMT_TID as u8, IWX_TX_RING_COUNT, bc_tbl, tfdq);
        let id = wide_id(IWX_DATA_PATH_GROUP, IWX_SCD_QUEUE_CONFIG_CMD);
        let resp = self.cmd_resp(id, bytes_of(&cmd))?;
        let rsp: link::TxQueueCfgRsp = match api::read(&resp.data) {
            Some(rsp) if resp.data.len() == std::mem::size_of::<link::TxQueueCfgRsp>() => rsp,
            _ => return Err(Error::CmdFailed(id)),
        };
        // No dynamic queue numbers: the firmware must have given the one asked for.
        if usize::from(rsp.queue_number) != QID
            || usize::from(rsp.write_pointer) != self.trans.txq_cur_hw(QID)
        {
            log::error!(
                "queue {} at {} is not what was asked for",
                { rsp.queue_number },
                { rsp.write_pointer }
            );
            return Err(Error::CmdFailed(id));
        }
        Ok(())
    }

    /// iwx_disable_mgmt_queue with iwx_disable_txq.
    fn disable_mgmt_queue(&mut self) -> Result<()> {
        self.scd_queue_ver3()?;
        let cmd = link::scd_queue_remove(IWX_MGMT_TID as u8);
        self.cmd_resp(
            wide_id(IWX_DATA_PATH_GROUP, IWX_SCD_QUEUE_CONFIG_CMD),
            bytes_of(&cmd),
        )?;
        self.trans.txq_reset(QID);
        Ok(())
    }

    /// iwx_clear_statistics.
    fn clear_statistics(&mut self) -> Result<()> {
        let version = u32::from(
            self.fw()
                .lookup_cmd_ver(IWX_SYSTEM_GROUP, IWX_SYSTEM_STATISTICS_CMD),
        );
        if version == IWX_FW_CMD_VER_UNKNOWN {
            // iwx_send_statistics_cmd_clear.
            let cmd = link::StatisticsCmd {
                flags: IWX_STATISTICS_FLG_CLEAR,
            };
            self.cmd_resp(IWX_STATISTICS_CMD, bytes_of(&cmd))?;
        } else {
            // iwx_send_system_statistics_cmd_clear is for firmware newer than the driver loads.
            log::warn!("statistics command version {version}: statistics not cleared");
        }
        Ok(())
    }

    fn session_protection_duration(node: &Node) -> u32 {
        if node.beacon_interval != 0 {
            u32::from(node.beacon_interval) * 9
        } else {
            900
        }
    }

    /// iwx_schedule_session_protection.
    fn schedule_session_protection(&mut self, duration_tu: u32) -> Result<()> {
        let cmd = link::session_prot_cmd(IWX_FW_CTXT_ACTION_ADD, duration_tu);
        self.cmd(
            cmd_id(IWX_SESSION_PROTECTION_CMD, IWX_MAC_CONF_GROUP, 0),
            bytes_of(&cmd),
        )?;
        if let Some(conn) = self.st.conn.as_mut() {
            conn.te_active = true;
        }
        Ok(())
    }

    /// iwx_unprotect_session.
    fn unprotect_session(&mut self) {
        // Nothing to do if the protection has already ended.
        if !self.st.conn.as_ref().is_some_and(|conn| conn.te_active) {
            return;
        }
        let cmd = link::session_prot_cmd(IWX_FW_CTXT_ACTION_REMOVE, 0);
        if self
            .cmd(
                cmd_id(IWX_SESSION_PROTECTION_CMD, IWX_MAC_CONF_GROUP, 0),
                bytes_of(&cmd),
            )
            .is_ok()
        {
            if let Some(conn) = self.st.conn.as_mut() {
                conn.te_active = false;
            }
        }
    }

    fn set_flag(&mut self, set: impl FnOnce(&mut Conn)) {
        if let Some(conn) = self.st.conn.as_mut() {
            set(conn);
        }
    }

    /// iwx_auth: the channel, this station, the access point and a queue to it, in the firmware,
    /// and the firmware's promise to stay on the channel while the station associates.
    fn auth(&mut self) -> Result<()> {
        let node = self.node()?;

        self.phy_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_ADD)
            .inspect_err(|error| log::error!("could not add phy context ({error})"))?;
        self.set_flag(|conn| conn.phy_active = true);

        if self.rlc_v2() {
            let cmd = link::rlc_config_cmd(self.valid_rx_ant());
            self.cmd(
                cmd_id(IWX_RLC_CONFIG_CMD, IWX_DATA_PATH_GROUP, 2),
                bytes_of(&cmd),
            )
            .inspect_err(|error| log::error!("could not configure RLC for PHY ({error})"))?;
        }

        let cmd = link::mac_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_ADD, false);
        self.cmd(IWX_MAC_CONTEXT_CMD, bytes_of(&cmd))
            .inspect_err(|error| log::error!("could not add MAC context ({error})"))?;
        self.set_flag(|conn| conn.mac_active = true);

        self.binding_cmd(&node, IWX_FW_CTXT_ACTION_ADD)
            .inspect_err(|error| log::error!("could not add binding ({error})"))?;
        self.set_flag(|conn| conn.binding_active = true);

        self.add_sta(&link::add_sta_cmd(&node, false))
            .inspect_err(|error| log::error!("could not add sta ({error})"))?;
        self.set_flag(|conn| conn.sta_active = true);

        self.enable_mgmt_queue()
            .inspect_err(|error| log::error!("could not enable Tx queue {QID} ({error})"))?;

        self.clear_statistics()?;

        // Keep the firmware from wandering off the channel during association.
        self.schedule_session_protection(Self::session_protection_duration(&node))
    }

    /// iwx_run for a node without HT: the firmware learns that the station is associated.
    fn run(&mut self) -> Result<()> {
        let node = self.node()?;

        self.add_sta(&link::add_sta_cmd(&node, true))
            .inspect_err(|error| log::error!("could not update STA ({error})"))?;

        // We have now been assigned an associd by the AP.
        let cmd = link::mac_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_MODIFY, true);
        self.cmd(IWX_MAC_CONTEXT_CMD, bytes_of(&cmd))
            .inspect_err(|_| log::error!("failed to update MAC"))?;

        self.sf_config(IWX_SF_FULL_ON)
            .inspect_err(|error| log::error!("could not set sf full on ({error})"))?;

        // iwx_allow_mcast.
        let cmd = link::mcast_filter_cmd(&node.bssid);
        self.cmd(IWX_MCAST_FILTER_CMD, bytes_of(&cmd))
            .inspect_err(|error| log::error!("could not allow mcast ({error})"))?;

        // iwx_set_pslevel without power saving: the card-wide command, then the network's.
        // (With power saving the reference fills in more, from tables this driver does not have.)
        let dcmd: api::DevicePowerCmd = api::zeroed();
        self.cmd_async(IWX_POWER_TABLE_CMD, bytes_of(&dcmd))
            .inspect_err(|error| log::error!("could not send power command ({error})"))?;
        let mcmd = link::mac_power_cmd(&node);
        self.cmd_async(IWX_MAC_PM_POWER_TABLE, bytes_of(&mcmd))?;

        // iwx_rs_init: the firmware starts at the lowest rate and raises it.
        let cmd_ver = self
            .fw()
            .lookup_cmd_ver(IWX_DATA_PATH_GROUP, IWX_TLC_MNG_CONFIG_CMD);
        if cmd_ver != 4 {
            // iwx_rs_init_v3 is for firmware older than the driver loads.
            return Err(Error::Unsupported("rate control command version"));
        }
        let cmd = link::tlc_config_cmd(&node).ok_or(Error::Invalid("rates"))?;
        self.cmd_async(
            cmd_id(IWX_TLC_MNG_CONFIG_CMD, IWX_DATA_PATH_GROUP, 0),
            bytes_of(&cmd),
        )
        .inspect_err(|error| log::error!("could not init rate scaling ({error})"))?;

        self.set_flag(|conn| {
            conn.running = true;
            conn.dtim_synced = conn.node.dtim_period != 0;
        });
        Ok(())
    }

    /// iwx_sf_config.
    fn sf_config(&mut self, new_state: u32) -> Result<()> {
        if self.fw().has_api(IWX_UCODE_TLV_API_SMART_FIFO_OFFLOAD) {
            return Ok(());
        }
        let cmd = link::sf_cfg_cmd(new_state);
        self.cmd_async(IWX_REPLY_SF_CFG_CMD, bytes_of(&cmd))
    }

    /// iwx_flush_sta with iwx_drain_sta and iwx_flush_sta_tids: what is queued for the access
    /// point is thrown away, in the firmware and here.
    fn flush_sta(&mut self) -> Result<()> {
        self.add_sta(&link::drain_sta_cmd(true))?;

        let cmd = link::TxPathFlushCmd {
            sta_id: IWX_STATION_ID,
            tid_mask: 0xffff,
            reserved: 0,
        };
        let resp = self.cmd_resp(IWX_TXPATH_FLUSH, bytes_of(&cmd))?;
        let rsp: link::TxPathFlushCmdRsp = match api::read(&resp.data) {
            Some(rsp) if resp.data.len() == std::mem::size_of::<link::TxPathFlushCmdRsp>() => rsp,
            _ => return Err(Error::CmdFailed(IWX_TXPATH_FLUSH)),
        };
        let num_flushed_queues = usize::from(rsp.num_flushed_queues);
        if u32::from(rsp.sta_id) != IWX_STATION_ID
            || num_flushed_queues > IWX_TX_FLUSH_QUEUE_RSP as usize
        {
            return Err(Error::CmdFailed(IWX_TXPATH_FLUSH));
        }
        let queues = rsp.queues;
        for info in queues.iter().take(num_flushed_queues) {
            if usize::from(info.queue_num) == QID && u32::from(info.tid) == IWX_MGMT_TID {
                self.trans
                    .txq_advance(QID, usize::from(info.read_after_flush));
            }
        }

        self.add_sta(&link::drain_sta_cmd(false))
    }

    /// iwx_run_stop and iwx_deauth: everything the firmware was told about the network is
    /// taken back, in the reverse order.
    fn teardown(&mut self) -> Result<()> {
        let node = self.node()?;
        let flag = |mvm: &Mvm, get: fn(&Conn) -> bool| mvm.st.conn.as_ref().is_some_and(get);

        if flag(self, |conn| conn.running) {
            // iwx_run_stop.
            self.flush_sta()
                .inspect_err(|error| log::error!("could not flush Tx path ({error})"))?;
            self.sf_config(IWX_SF_INIT_OFF)?;
            self.disable_beacon_filter()
                .inspect_err(|error| log::error!("could not disable beacon filter ({error})"))?;
            // Mark station as disassociated.
            let cmd = link::mac_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_MODIFY, false);
            self.cmd(IWX_MAC_CONTEXT_CMD, bytes_of(&cmd))
                .inspect_err(|_| log::error!("failed to update MAC"))?;
            self.set_flag(|conn| conn.running = false);
        }

        // iwx_deauth.
        self.unprotect_session();

        if flag(self, |conn| conn.sta_active) {
            // iwx_rm_sta: the queue has to go before the station does.
            self.flush_sta()
                .inspect_err(|error| log::error!("could not flush Tx path ({error})"))?;
            self.disable_mgmt_queue()?;
            let cmd = link::RmStaCmd {
                sta_id: IWX_STATION_ID as u8,
                reserved: [0; 3],
            };
            self.cmd(IWX_REMOVE_STA, bytes_of(&cmd))
                .inspect_err(|error| log::error!("could not remove STA ({error})"))?;
            self.set_flag(|conn| conn.sta_active = false);
        }

        if flag(self, |conn| conn.binding_active) {
            self.binding_cmd(&node, IWX_FW_CTXT_ACTION_REMOVE)
                .inspect_err(|error| log::error!("could not remove binding ({error})"))?;
            self.set_flag(|conn| conn.binding_active = false);
        }

        if flag(self, |conn| conn.mac_active) {
            let cmd = link::mac_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_REMOVE, false);
            self.cmd(IWX_MAC_CONTEXT_CMD, bytes_of(&cmd))
                .inspect_err(|error| log::error!("could not remove MAC context ({error})"))?;
            self.set_flag(|conn| conn.mac_active = false);
        }

        if flag(self, |conn| conn.phy_active) {
            self.phy_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_REMOVE)
                .inspect_err(|error| log::error!("could not remove PHY context ({error})"))?;
            self.set_flag(|conn| conn.phy_active = false);
        }
        Ok(())
    }

    /// Leaves the network joined or being joined, telling the access point if asked to. If the
    /// firmware does not let go cleanly the card is started again, as the reference does.
    fn leave(&mut self, send_deauth: bool) {
        let Some(conn) = self.st.conn.as_ref() else {
            return;
        };
        if let Some(since) = conn.connected_at {
            log::info!(
                "leaving {} after {} s: {} frames received and {} dropped; {} sent, {} not sent after {} retries in all, {} not taken",
                wifi::ssid_for_log(&conn.ssid),
                since.elapsed().as_secs(),
                self.st.rx_frames,
                self.st.rx_dropped,
                self.st.tx_ok,
                self.st.tx_failed,
                self.st.tx_retries,
                self.st.tx_dropped
            );
        }
        if self.running && !self.trans.fatal() {
            if send_deauth && conn.sta_active {
                let frame =
                    ieee80211::build_deauth(conn.node.myaddr, conn.node.bssid, REASON_AUTH_LEAVE);
                if self.tx_frame(&frame, false).is_ok() {
                    self.wait_tx_empty(Duration::from_millis(200));
                }
            }
            if let Err(error) = self.teardown() {
                log::error!(
                    "the card did not let go of the network ({error}); it will be started again"
                );
                self.st.restart_wanted = true;
            }
        }
        self.st.conn = None;
        self.bss.pin(None);
        self.st.events.clear();
        self.st.eapol.clear();
        self.st.rxq.clear();
    }

    // ---- Frames out ----

    /// iwx_tx: a whole 802.11 frame onto the ring.
    fn tx_frame(&mut self, frame: &[u8], handshake: bool) -> Result<()> {
        let conn = self.st.conn.as_mut().ok_or(Error::Invalid("no network"))?;
        let hdrlen = Header::parse(frame)
            .map_err(|_| Error::Invalid("frame"))?
            .len;
        let params = link::tx_params(frame, &conn.node, self.rate_n_flags_version, handshake);
        self.trans.tx(QID, frame, hdrlen, params)?;
        conn.tx_pending_since.get_or_insert_with(Instant::now);
        Ok(())
    }

    /// Waits, for a short while at most, until the card has reported on every frame given to it.
    fn wait_tx_empty(&mut self, timeout: Duration) {
        let _ = self.wait(timeout, "frames to leave", |mvm| {
            mvm.trans.txq_queued(QID) == 0
        });
    }

    /// iwx_rx_tx_cmd: the card's word on a frame it was given.
    pub(crate) fn rx_tx_cmd(&mut self, packet: &Packet) {
        if usize::from(packet.qid) != QID {
            return;
        }
        let Some(done) = link::parse_tx_resp(&packet.data) else {
            return;
        };
        self.trans.txq_advance(QID, done.ssn as usize);
        let still_queued = self.trans.txq_queued(QID) > 0;
        self.st.tx_retries += u64::from(done.failure_frame);
        if done.failed {
            self.st.tx_failed += 1;
        } else {
            self.st.tx_ok += 1;
        }
        if let Some(conn) = self.st.conn.as_mut() {
            conn.tx_pending_since = still_queued.then(Instant::now);
            if done.failed {
                conn.last_tx_fail = Some(done.status);
                if conn.phase != Phase::Connected || self.st.tx_failed <= 10 {
                    log::info!(
                        "a frame was not sent: status {:#x} after {} tries",
                        done.status,
                        done.failure_frame
                    );
                }
            }
        }
    }

    // ---- Notifications ----

    /// iwx_rx_bmiss.
    pub(crate) fn rx_bmiss(&mut self, packet: &Packet) {
        let Some(notif) = api::read::<link::MissedBeaconsNotif>(&packet.data) else {
            return;
        };
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };
        if conn.phase != Phase::Connected {
            return;
        }
        // ieee80211_set_beacon_miss_threshold: scaled to the access point's beacon interval.
        let intval = u32::from(conn.node.beacon_interval).max(1);
        let btimeout = (BEACON_MISS_THRES * intval)
            .min(BEACON_MISS_THRES * 102)
            .max(2 * intval);
        let missed = notif.consec_missed_beacons_since_last_rx;
        if missed > btimeout / intval && conn.bmiss_deadline.is_none() && !conn.bmiss_event_queued {
            conn.bmiss_event_queued = self.st.events.push(Event::BeaconsMissed(missed));
        }
    }

    /// The firmware's word on the session protection: when it has ended, there is none to remove.
    pub(crate) fn rx_session_prot(&mut self, packet: &Packet) {
        let Some(notif) = api::read::<link::SessionProtNotif>(&packet.data) else {
            return;
        };
        if notif.status == 1 && notif.start == 0 && notif.conf_id == IWX_SESSION_PROTECT_CONF_ASSOC
        {
            self.set_flag(|conn| conn.te_active = false);
        }
    }

    /// iwx_rs_update: the firmware chose another rate.
    pub(crate) fn rx_tlc_update(&mut self, packet: &Packet) {
        if packet.data.len() != std::mem::size_of::<link::TlcUpdateNotif>() {
            return;
        }
        let Some(notif) = api::read::<link::TlcUpdateNotif>(&packet.data) else {
            return;
        };
        let notif_ver = u32::from(
            self.fw()
                .lookup_notif_ver(IWX_DATA_PATH_GROUP, IWX_TLC_MNG_UPDATE_NOTIF),
        );
        let ver2 = notif_ver != IWX_FW_CMD_VER_UNKNOWN && notif_ver >= 3;
        if let Some(rate) = link::tlc_rate(&notif, ver2) {
            log::info!("transmit rate now {} Mb/s", f32::from(rate) / 2.0);
            self.set_flag(|conn| conn.tx_rate = Some(rate));
        }
    }

    // ---- Frames in ----

    /// A frame the card received (the end of iwx_rx_mpdu_mq, and what net80211 does with a frame
    /// in the reference). Nothing here sends the card a command.
    pub(crate) fn rx_frame(&mut self, rx: RxFrame) {
        let Ok(fc) = FrameControl::parse(&rx.frame) else {
            return;
        };
        match fc.frame_type() {
            FrameType::Management => self.rx_mgmt(fc, rx),
            FrameType::Data => self.rx_data(fc, rx),
            _ => {}
        }
    }

    fn rx_mgmt(&mut self, fc: FrameControl, rx: RxFrame) {
        if fc.is_mgmt(subtype::BEACON) || fc.is_mgmt(subtype::PROBE_RESPONSE) {
            let Some(bssid) = self.note_bss(&rx) else {
                return;
            };
            let Some(conn) = self
                .st
                .conn
                .as_mut()
                .filter(|conn| conn.node.bssid == bssid)
            else {
                return;
            };
            conn.signal_dbm = rx.signal_dbm;
            conn.bmiss_deadline = None;
            let has_tim = self.bss.get(&bssid).is_some_and(|bss| bss.tim.is_some());
            if conn.running && !conn.dtim_synced && !conn.dtim_event_queued && has_tim {
                conn.dtim_event_queued = self.st.events.push(Event::DtimKnown);
            }
            return;
        }
        let Some(conn) = self.st.conn.as_mut() else {
            return;
        };
        let Ok(header) = Header::parse(&rx.frame) else {
            return;
        };
        let to_us = header.addr1 == conn.node.myaddr;
        let to_all = header.addr1 == ieee80211::BROADCAST;
        if header.addr2 != conn.node.bssid || header.addr3 != conn.node.bssid || !(to_us || to_all)
        {
            return;
        }
        conn.bmiss_deadline = None;
        // Only what `handle_mgmt` acts on is kept for it: the answer being waited for, to this
        // station, and the end of the connection, to this station or to all.
        let wanted = match fc.subtype() {
            subtype::AUTH => to_us && conn.phase == Phase::Auth,
            subtype::ASSOC_RESPONSE => to_us && conn.phase == Phase::Assoc,
            subtype::DEAUTH | subtype::DISASSOC => true,
            _ => false,
        };
        if wanted {
            self.st.events.push(Event::Mgmt(rx.frame));
        }
    }

    fn rx_data(&mut self, fc: FrameControl, rx: RxFrame) {
        let myaddr = self.nvm.hw_addr;
        let st = &mut self.st;
        let Some(conn) = st.conn.as_mut() else { return };
        if !conn.running {
            return;
        }
        let Ok(header) = Header::parse(&rx.frame) else {
            return;
        };
        // From the access point of the network joined, to this station or to a group.
        if !fc.from_ds() || fc.to_ds() || header.addr2 != conn.node.bssid {
            return;
        }
        let multicast = header.addr1[0] & 1 != 0;
        if !multicast && header.addr1 != myaddr {
            return;
        }
        // A group frame of our own, sent back by the access point.
        if multicast && header.addr3 == myaddr {
            return;
        }
        conn.bmiss_deadline = None;
        if fc.is_null_data() {
            return;
        }
        let mut drop = |what: &str| {
            st.rx_dropped += 1;
            // The first few of a connection are told, for whoever wonders where frames go.
            if st.rx_dropped <= 10 {
                log::info!("received frame dropped: {what}");
            }
        };

        // The card takes A-MSDUs apart into frames of their own. None were agreed on with the
        // access point (that takes HT), so none are taken.
        if rx.amsdu {
            return drop("part of an A-MSDU");
        }

        let protected = fc.protected();
        if protected {
            // iwx_rx_hwdecrypt and iwx_ccmp_decap: the card must have decrypted the frame and
            // found it whole, and its packet number must be new for its key.
            let Some(ccmp) = ieee80211::ccmp_header(&rx.frame) else {
                return drop("no CCMP header");
            };
            let window = if multicast {
                conn.group
                    .get_mut(usize::from(ccmp.key_id))
                    .and_then(Option::as_mut)
            } else if ccmp.key_id == 0 {
                conn.pairwise.as_mut()
            } else {
                None
            };
            let Some(window) = window else {
                return drop("no key");
            };
            if !link::ccmp_decrypted_ok(rx.status) {
                return drop("not decrypted by the card");
            }
            if !window.accept(header.tid(), ccmp.pn) {
                // A frame the access point sent again has the number it had.
                return drop(if fc.retry() {
                    "duplicate"
                } else {
                    "replayed packet number"
                });
            }
        } else if conn.security == Security::Wpa2 && (multicast || conn.pairwise.is_some()) {
            // In the clear only the key handshake's frames are taken, to this station, and
            // only until the key is in.
            return drop("not encrypted");
        }

        // iwx_detect_duplicate, which the reference too does once the frame has passed for
        // decrypted: a frame anyone could have sent does not get to say which sequence number
        // was seen last.
        if !multicast
            && conn.dup.is_duplicate(
                fc.retry(),
                header.sequence_number(),
                header.tid(),
                rx.subframe_idx,
            )
        {
            return drop("duplicate");
        }

        let ethernet = match ieee80211::data_frame_to_ethernet(
            &rx.frame,
            &RxOptions {
                decrypted: true,
                mic_attached: false,
            },
        ) {
            Ok(ethernet) => ethernet,
            Err(error) => return drop(&error.to_string()),
        };
        let Some(ethertype) = ethernet
            .get(12..14)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
        else {
            return;
        };

        if ethertype == ETHERTYPE_EAPOL {
            // Only on a network with keys, only to this station (the group's key is every
            // station's), and only from the access point itself (another station's frames come
            // through it encrypted with this station's key).
            if conn.security != Security::Wpa2 || multicast || ethernet[6..12] != conn.node.bssid {
                return drop("EAPOL not expected");
            }
            let frame = &ethernet[14..];
            // Not kept to be turned away later, in the place of a frame that would be taken.
            if guard::is_handshake_message_1(frame) && conn.msg1.spent() {
                conn.disturbed = true;
                return drop("more starts of the key handshake than are answered");
            }
            let eapol = Eapol {
                frame: frame.to_vec(),
                protected,
            };
            if !st.eapol.push(eapol) {
                return drop("more key handshake frames than are waited on");
            }
            return;
        }
        if conn.security == Security::Wpa2 && !protected {
            return drop("not encrypted");
        }
        if !conn.port_open {
            return drop("before the keys");
        }
        // For the log, a few times per connection: does the card leave the 8 bytes of the
        // CCMP integrity code on the frame? (The reference could not tell.)
        if protected && ethertype == ETHERTYPE_IPV4 && st.mic_checks < 3 && ethernet.len() >= 18 {
            st.mic_checks += 1;
            let ip_len = usize::from(u16::from_be_bytes([ethernet[16], ethernet[17]]));
            log::info!(
                "received IPv4 packet of {} bytes in a payload of {}",
                ip_len,
                ethernet.len() - 14
            );
        }
        if st.rxq.len() >= RX_QUEUE_MAX {
            return drop("queue full");
        }
        st.rx_frames += 1;
        st.rxq.push_back(ethernet);
    }
}
