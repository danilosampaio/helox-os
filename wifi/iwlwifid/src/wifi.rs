//! What the driver knows of the networks around and what it tells and is told through its `wifi`
//! scheme: the list of networks heard, the texts of `status` and `networks`, the orders of
//! `control`. Nothing here touches the card.

use std::collections::{BTreeMap, VecDeque};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use ieee80211::{element_id, Beacon};

use crate::guard::wipe;

/// How long a network stays in the list after it was last heard.
pub const NETWORK_LIFETIME: Duration = Duration::from_secs(90);
/// The most access points the list holds. Anyone can send beacons in any number of names.
pub const NETWORKS_MAX: usize = 128;
/// The most rates kept of a network: there are twelve, and a few values that are not rates.
const RATES_MAX: usize = 32;
/// The beacon interval taken for a network that announces none, in time units (net80211's own).
pub const DEFAULT_BEACON_INTERVAL: u16 = 100;
/// The ERP element and, in it, "use protection": 802.11b stations are about.
const ELEMENT_ERP: u8 = 42;
const ERP_USE_PROTECTION: u8 = 0x02;

/// What joining a network takes, as `networks` says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    Open,
    /// WPA2 with a passphrase, CCMP for the station's and for the group's frames.
    Wpa2,
    /// WEP, WPA1 only, WPA3 only, TKIP for the group, management frame protection required.
    Unsupported,
}

impl Security {
    pub fn as_str(self) -> &'static str {
        match self {
            Security::Open => "open",
            Security::Wpa2 => "wpa2",
            Security::Unsupported => "unsupported",
        }
    }
}

/// A network (one access point's) as last heard.
#[derive(Debug, Clone)]
pub struct Bss {
    pub beacon: Beacon,
    /// The channel the frame was received on, as the card says.
    pub rx_channel: u8,
    pub signal_dbm: i32,
    pub last_seen: Instant,
    /// DTIM count and period of the last beacon (an answer to a probe has none).
    pub tim: Option<(u8, u8)>,
    pub erp_protection: bool,
    /// The card's clock when the last beacon or answer arrived, with the access point's clock
    /// in it (`beacon.timestamp`).
    pub rstamp: u32,
}

impl Bss {
    pub fn security(&self) -> Security {
        match &self.beacon.rsn {
            Some(rsn) => match wpa::ap_group_cipher(rsn) {
                Ok(wpa::GroupCipher::Ccmp) => Security::Wpa2,
                _ => Security::Unsupported,
            },
            // "Privacy" without an RSN element is WEP or the first WPA.
            None if self.beacon.capability.privacy() => Security::Unsupported,
            None => Security::Open,
        }
    }

    /// The network's channel: what it says itself, or else where it was heard.
    pub fn channel(&self) -> u8 {
        self.beacon.channel().unwrap_or(self.rx_channel)
    }

    /// The rates of the network, with their "basic" flags.
    pub fn rates(&self) -> Vec<u8> {
        self.beacon.rates.iter().map(|rate| rate.0).collect()
    }
}

/// The DTIM count and period of a TIM element as they can be used: a period of 0 is reserved and
/// taken as 1 (every beacon), and a count is below the period.
pub fn sane_tim(count: u8, period: u8) -> (u8, u8) {
    let period = period.max(1);
    (if count < period { count } else { 0 }, period)
}

/// The networks heard, by access point: `NETWORKS_MAX` at most, each with a bounded share of
/// memory (a name of 32 bytes, `RATES_MAX` rates, one RSN element).
#[derive(Default)]
pub struct BssTable {
    by_bssid: BTreeMap<[u8; 6], Bss>,
    /// The access point joined or being joined: never given up for another.
    pinned: Option<[u8; 6]>,
    /// Counts the changes to the list, for who keeps a text made of it.
    version: u64,
}

impl BssTable {
    /// Takes a received frame; if it is a beacon or an answer to a probe, the network it
    /// announces is put in the list. Returns the access point's address then.
    pub fn update(
        &mut self,
        frame: &[u8],
        rx_channel: u8,
        signal_dbm: i32,
        rstamp: u32,
        now: Instant,
    ) -> Option<[u8; 6]> {
        let mut beacon = ieee80211::parse_beacon(frame).ok()?;
        beacon.rates.truncate(RATES_MAX);
        beacon.rates.shrink_to_fit();
        if beacon.beacon_interval == 0 {
            beacon.beacon_interval = DEFAULT_BEACON_INTERVAL;
        }
        let mut tim = None;
        let mut erp_protection = false;
        for element in ieee80211::beacon_elements(frame).ok()? {
            match element.id {
                element_id::TIM if element.data.len() >= 2 => {
                    tim = Some(sane_tim(element.data[0], element.data[1]))
                }
                ELEMENT_ERP if !element.data.is_empty() => {
                    erp_protection = element.data[0] & ERP_USE_PROTECTION != 0
                }
                _ => {}
            }
        }
        let bssid = beacon.bssid;
        self.version += 1;
        if !self.by_bssid.contains_key(&bssid) && self.by_bssid.len() >= NETWORKS_MAX {
            // The one heard longest ago makes room, the weakest of those heard at one time.
            let oldest = self
                .by_bssid
                .iter()
                .filter(|(bssid, _)| Some(**bssid) != self.pinned)
                .min_by_key(|(_, bss)| (bss.last_seen, bss.signal_dbm))
                .map(|(bssid, _)| *bssid)?;
            self.by_bssid.remove(&oldest);
        }
        match self.by_bssid.get_mut(&bssid) {
            Some(bss) => {
                // An answer to a probe carries the name even of a network that hides it in its
                // beacons, and a beacon carries the DTIM count an answer does not: each keeps
                // what only the other has.
                let hidden_name = beacon.is_hidden() && !bss.beacon.is_hidden();
                let name = hidden_name.then(|| bss.beacon.ssid.clone());
                bss.beacon = beacon;
                if let Some(name) = name {
                    bss.beacon.ssid = name;
                }
                if tim.is_some() {
                    bss.tim = tim;
                }
                bss.erp_protection = erp_protection;
                bss.rx_channel = rx_channel;
                bss.signal_dbm = signal_dbm;
                bss.rstamp = rstamp;
                bss.last_seen = now;
            }
            None => {
                self.by_bssid.insert(
                    bssid,
                    Bss {
                        beacon,
                        rx_channel,
                        signal_dbm,
                        last_seen: now,
                        tim,
                        erp_protection,
                        rstamp,
                    },
                );
            }
        }
        Some(bssid)
    }

    pub fn get(&self, bssid: &[u8; 6]) -> Option<&Bss> {
        self.by_bssid.get(bssid)
    }

    /// Forgets the networks not heard for `NETWORK_LIFETIME`, but for the one joined.
    pub fn expire(&mut self, now: Instant) {
        let before = self.by_bssid.len();
        let pinned = self.pinned;
        self.by_bssid.retain(|bssid, bss| {
            Some(*bssid) == pinned || now.duration_since(bss.last_seen) <= NETWORK_LIFETIME
        });
        if self.by_bssid.len() != before {
            self.version += 1;
        }
    }

    /// Names the access point joined or being joined, which stays in the list whatever else is
    /// heard and however long its own beacons stay away.
    pub fn pin(&mut self, bssid: Option<[u8; 6]>) {
        self.pinned = bssid;
    }

    /// Changes with every change to the list.
    pub fn version(&self) -> u64 {
        self.version
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.by_bssid.len()
    }

    /// The access point with the strongest signal among those of a network name.
    pub fn strongest(&self, ssid: &[u8]) -> Option<&Bss> {
        self.by_bssid
            .values()
            .filter(|bss| bss.beacon.ssid == ssid)
            .max_by_key(|bss| bss.signal_dbm)
    }

    /// The text of the scheme's `networks`: a line per access point, strongest first:
    /// `bssid signal channel security ssidhex`.
    pub fn networks_text(&self) -> String {
        let mut list: Vec<&Bss> = self.by_bssid.values().collect();
        list.sort_by_key(|bss| std::cmp::Reverse(bss.signal_dbm));
        let mut text = String::new();
        for bss in list {
            // A hidden name is listed as an empty one.
            let name = if bss.beacon.is_hidden() {
                &[][..]
            } else {
                &bss.beacon.ssid[..]
            };
            text.push_str(&format!(
                "{} {} {} {} {}\n",
                mac(&bss.beacon.bssid),
                bss.signal_dbm,
                bss.channel(),
                bss.security().as_str(),
                hex(name)
            ));
        }
        text
    }
}

/// How many texts of one of the scheme's files are kept for those who have it open.
pub const SNAPSHOTS_MAX: usize = 8;

/// The texts of one of the scheme's files as its readers got them. A reader has the text of the
/// moment it opened the file, in however many steps it reads; but the readers share the texts,
/// and only the last few different ones are kept: opening the file any number of times, and
/// keeping it open, takes no memory to speak of. Who keeps it open while the text changes
/// `SNAPSHOTS_MAX` times finds its text gone.
#[derive(Default)]
pub struct Snapshots {
    recent: VecDeque<Rc<[u8]>>,
}

impl Snapshots {
    /// The text for a reader opening the file now: the last one again if it still says the same.
    pub fn publish(&mut self, text: &[u8]) -> Weak<[u8]> {
        if let Some(last) = self.recent.back().filter(|last| ***last == *text) {
            return Rc::downgrade(last);
        }
        if self.recent.len() >= SNAPSHOTS_MAX {
            self.recent.pop_front();
        }
        let text: Rc<[u8]> = Rc::from(text);
        let reader = Rc::downgrade(&text);
        self.recent.push_back(text);
        reader
    }

    /// The last text published, for a reader opening the file when nothing has changed.
    pub fn latest(&self) -> Option<Weak<[u8]>> {
        self.recent.back().map(Rc::downgrade)
    }

    /// The bytes all the kept texts take.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.recent.iter().map(|text| text.len()).sum()
    }
}

/// Where the driver stands, as `status` says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Scanning,
    Connecting,
    Connected,
    Failed,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Scanning => "scanning",
            State::Connecting => "connecting",
            State::Connected => "connected",
            State::Failed => "failed",
        }
    }
}

/// What `status` tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// The network being joined, joined, or that could not be joined.
    pub ssid: Option<Vec<u8>>,
    pub bssid: Option<[u8; 6]>,
    pub signal_dbm: Option<i32>,
    pub channel: Option<u8>,
    /// Why it failed, in plain words; only in the failed state.
    pub reason: Option<String>,
    pub mac: [u8; 6],
}

impl Status {
    /// The text of the scheme's `status`: `name=value` lines.
    pub fn text(&self) -> String {
        let mut text = format!("state={}\n", self.state.as_str());
        text.push_str(&format!(
            "ssid={}\n",
            self.ssid.as_deref().map(hex).unwrap_or_default()
        ));
        text.push_str(&format!(
            "bssid={}\n",
            self.bssid.as_ref().map(mac).unwrap_or_default()
        ));
        text.push_str(&format!(
            "signal={}\n",
            self.signal_dbm.map(|s| s.to_string()).unwrap_or_default()
        ));
        text.push_str(&format!(
            "channel={}\n",
            self.channel.map(|c| c.to_string()).unwrap_or_default()
        ));
        if self.state == State::Failed {
            // One line, whatever the reason holds.
            let reason = self
                .reason
                .as_deref()
                .unwrap_or("")
                .replace(['\n', '\r'], " ");
            text.push_str(&format!("reason={reason}\n"));
        }
        text.push_str(&format!("mac={}\n", mac(&self.mac)));
        text
    }
}

/// A network's passphrase (or its key as 64 hexadecimal digits). It is not shown in a log, and
/// the memory it was in is overwritten when it is let go of.
#[derive(Clone, PartialEq, Eq)]
pub struct Passphrase(String);

impl Passphrase {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Passphrase {
    fn from(text: &str) -> Passphrase {
        Passphrase(text.to_string())
    }
}

impl std::fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

impl Drop for Passphrase {
    fn drop(&mut self) {
        wipe(&mut std::mem::take(&mut self.0).into_bytes());
    }
}

/// An order written to `control`.
#[derive(Clone, PartialEq, Eq)]
pub enum Order {
    Scan,
    /// Join the network of this name, with this passphrase if it has one.
    Connect {
        ssid: Vec<u8>,
        passphrase: Option<Passphrase>,
    },
    Disconnect,
}

// The passphrase is never to be seen in a log.
impl std::fmt::Debug for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Order::Scan => f.write_str("scan"),
            Order::Connect { ssid, passphrase } => write!(
                f,
                "connect {} ({})",
                hex(ssid),
                if passphrase.is_some() {
                    "with a passphrase"
                } else {
                    "open"
                }
            ),
            Order::Disconnect => f.write_str("disconnect"),
        }
    }
}

impl Order {
    /// Reads one order: `scan`, `connect SSIDHEX [PASSHEX]` or `disconnect`.
    pub fn parse(text: &[u8]) -> Result<Order, &'static str> {
        let text = std::str::from_utf8(text).map_err(|_| "not text")?;
        let mut words = text.split_ascii_whitespace();
        let order = match words.next() {
            Some("scan") => Order::Scan,
            Some("disconnect") => Order::Disconnect,
            Some("connect") => {
                let ssid = unhex(words.next().ok_or("connect needs a network name")?)
                    .ok_or("the name is not hexadecimal")?;
                if ssid.is_empty() || ssid.len() > 32 {
                    return Err("a network name has 1 to 32 bytes");
                }
                let passphrase = match words.next() {
                    None => None,
                    Some(word) => {
                        let bytes = unhex(word).ok_or("the passphrase is not hexadecimal")?;
                        let passphrase = match String::from_utf8(bytes) {
                            Ok(text) => Passphrase(text),
                            Err(error) => {
                                wipe(&mut error.into_bytes());
                                return Err("the passphrase is not text");
                            }
                        };
                        // 8 to 63 characters, or the key itself as 64 hexadecimal digits.
                        if !(8..=64).contains(&passphrase.as_str().len()) {
                            return Err("a passphrase has 8 to 63 characters");
                        }
                        Some(passphrase)
                    }
                };
                Order::Connect { ssid, passphrase }
            }
            Some(_) => return Err("unknown order"),
            None => return Err("empty order"),
        };
        if words.next().is_some() {
            return Err("too many words");
        }
        Ok(order)
    }
}

/// The key of a WPA2 network from what the user gave: a passphrase, or the key itself as 64
/// hexadecimal digits.
pub fn pmk(passphrase: &str, ssid: &[u8]) -> [u8; 32] {
    if passphrase.len() == 64 {
        if let Some(mut bytes) = unhex(passphrase) {
            let key = <[u8; 32]>::try_from(&bytes[..]).ok();
            wipe(&mut bytes);
            if let Some(key) = key {
                return key;
            }
        }
    }
    wpa::pmk_from_passphrase(passphrase, ssid)
}

pub fn mac(addr: &[u8; 6]) -> String {
    format!(
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        addr[0], addr[1], addr[2], addr[3], addr[4], addr[5]
    )
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// A network name for the log: as text when it is text, bytes in hexadecimal otherwise.
pub fn ssid_for_log(ssid: &[u8]) -> String {
    if ssid.is_empty() || ssid.iter().all(|&b| b == 0) {
        return "<hidden>".to_string();
    }
    match std::str::from_utf8(ssid) {
        Ok(text) if !text.chars().any(char::is_control) => format!("\"{text}\""),
        _ => hex(ssid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beacon(subtype: u8, bssid: u8, capability: u16, elements: &[u8]) -> Vec<u8> {
        let mut frame = vec![subtype, 0, 0, 0];
        frame.extend_from_slice(&[0xff; 6]);
        frame.extend_from_slice(&[2, 0, 0, 0, 0, bssid]);
        frame.extend_from_slice(&[2, 0, 0, 0, 0, bssid]);
        frame.extend_from_slice(&[0, 0]);
        frame.extend_from_slice(&0x1122_3344_5566u64.to_le_bytes());
        frame.extend_from_slice(&100u16.to_le_bytes());
        frame.extend_from_slice(&capability.to_le_bytes());
        frame.extend_from_slice(elements);
        frame
    }

    fn ssid(name: &[u8]) -> Vec<u8> {
        [&[0, name.len() as u8][..], name].concat()
    }

    /// An RSN element: the group cipher, one pairwise cipher, one way of agreeing on keys, and
    /// the capabilities.
    fn rsn(group: u8, pairwise: u8, akm: u8, capabilities: u16) -> Vec<u8> {
        let mut element = vec![
            48, 20, 1, 0, 0x00, 0x0f, 0xac, group, 1, 0, 0x00, 0x0f, 0xac, pairwise,
        ];
        element.extend_from_slice(&[1, 0, 0x00, 0x0f, 0xac, akm]);
        element.extend_from_slice(&capabilities.to_le_bytes());
        element
    }

    const RATES: [u8; 10] = [1, 8, 0x82, 0x84, 0x8b, 0x96, 12, 18, 24, 36];

    #[test]
    fn the_list_of_networks() {
        let now = Instant::now();
        let mut table = BssTable::default();
        let wpa2 = [
            ssid(b"casa"),
            RATES.to_vec(),
            vec![3, 1, 6],
            vec![5, 4, 1, 3, 0, 0],
            vec![42, 1, 2],
            rsn(4, 4, 2, 0),
        ]
        .concat();
        assert_eq!(
            table.update(&beacon(0x80, 9, 0x0411, &wpa2), 6, -50, 777, now),
            Some([2, 0, 0, 0, 0, 9])
        );
        table.update(
            &beacon(0x80, 1, 0x0401, &[ssid(b"bar"), RATES.to_vec()].concat()),
            36,
            -70,
            0,
            now,
        );
        // WEP: privacy and no RSN element.
        table.update(&beacon(0x80, 2, 0x0411, &ssid(b"velha")), 1, -60, 0, now);
        // TKIP for the group's frames.
        table.update(
            &beacon(0x80, 3, 0x0411, &[ssid(b"mista"), rsn(2, 4, 2, 0)].concat()),
            1,
            -61,
            0,
            now,
        );
        // WPA3 only (SAE), management frame protection required.
        table.update(
            &beacon(
                0x80,
                4,
                0x0411,
                &[ssid(b"nova"), rsn(4, 4, 8, 0x00c0)].concat(),
            ),
            1,
            -62,
            0,
            now,
        );
        // A hidden name.
        table.update(&beacon(0x80, 5, 0x0401, &ssid(&[0, 0, 0])), 11, -40, 0, now);
        // Not a beacon.
        assert_eq!(
            table.update(&beacon(0x40, 6, 0, &ssid(b"x")), 1, -10, 0, now),
            None
        );
        assert_eq!(table.update(&[0x80, 0, 0], 1, -10, 0, now), None);

        assert_eq!(
            table.networks_text(),
            "02:00:00:00:00:05 -40 11 open \n\
             02:00:00:00:00:09 -50 6 wpa2 63617361\n\
             02:00:00:00:00:02 -60 1 unsupported 76656c6861\n\
             02:00:00:00:00:03 -61 1 unsupported 6d69737461\n\
             02:00:00:00:00:04 -62 1 unsupported 6e6f7661\n\
             02:00:00:00:00:01 -70 36 open 626172\n"
        );

        let bss = table.get(&[2, 0, 0, 0, 0, 9]).unwrap();
        assert_eq!(
            (bss.tim, bss.erp_protection, bss.rstamp, bss.channel()),
            (Some((1, 3)), true, 777, 6)
        );
        assert_eq!(bss.beacon.timestamp, 0x1122_3344_5566);
        assert_eq!(bss.rates(), [0x82, 0x84, 0x8b, 0x96, 12, 18, 24, 36]);

        // An answer to a probe has no DTIM count; the one of the beacon is kept.
        table.update(
            &beacon(0x50, 9, 0x0411, &[ssid(b"casa"), rsn(4, 4, 2, 0)].concat()),
            6,
            -48,
            900,
            now,
        );
        let bss = table.get(&[2, 0, 0, 0, 0, 9]).unwrap();
        assert_eq!(
            (bss.tim, bss.signal_dbm, bss.rstamp, bss.erp_protection),
            (Some((1, 3)), -48, 900, false)
        );

        // The hidden network answers a probe with its name, and later beacons do not take it away.
        table.update(&beacon(0x50, 5, 0x0401, &ssid(b"oculta")), 11, -41, 0, now);
        table.update(&beacon(0x80, 5, 0x0401, &ssid(&[])), 11, -42, 0, now);
        assert_eq!(
            table.get(&[2, 0, 0, 0, 0, 5]).unwrap().beacon.ssid,
            b"oculta"
        );

        // Two access points of one name: the stronger is chosen.
        table.update(
            &beacon(0x80, 7, 0x0411, &[ssid(b"casa"), rsn(4, 4, 2, 0)].concat()),
            149,
            -30,
            0,
            now,
        );
        assert_eq!(
            table.strongest(b"casa").unwrap().beacon.bssid,
            [2, 0, 0, 0, 0, 7]
        );
        assert!(table.strongest(b"outra").is_none());

        // After a minute and a half without being heard a network is forgotten.
        let later = now + Duration::from_secs(80);
        table.update(&beacon(0x80, 1, 0x0401, &ssid(b"bar")), 36, -70, 0, later);
        table.expire(now + Duration::from_secs(100));
        assert_eq!(table.len(), 1);
        assert!(table.get(&[2, 0, 0, 0, 0, 1]).is_some());
    }

    /// A beacon of an access point numbered in its address's last two bytes.
    fn numbered(number: u16, elements: &[u8]) -> Vec<u8> {
        let mut frame = beacon(0x80, number as u8, 0x0401, elements);
        frame[14] = (number >> 8) as u8;
        frame[20] = (number >> 8) as u8;
        frame
    }

    #[test]
    fn the_list_of_networks_is_bounded() {
        let start = Instant::now();
        let mut table = BssTable::default();
        let home = [2, 0, 0, 0, 0, 0];
        table.update(&numbered(0, &ssid(b"casa")), 1, -50, 0, start);
        table.pin(Some(home));
        // Ten thousand access points nobody has heard of, one a millisecond.
        for number in 1..=10_000u16 {
            let now = start + Duration::from_millis(u64::from(number));
            let heard = table.update(&numbered(number, &ssid(b"x")), 1, -20, 0, now);
            assert_eq!(heard, Some([2, 0, 0, 0, (number >> 8) as u8, number as u8]));
            assert!(table.len() <= NETWORKS_MAX);
        }
        assert_eq!(table.len(), NETWORKS_MAX);
        assert_eq!(table.networks_text().lines().count(), NETWORKS_MAX);
        // The one joined is still there, though heard before all the others; of the others the
        // last heard are.
        assert!(table.get(&home).is_some());
        assert!(table
            .get(&[2, 0, 0, 0, (10_000u16 >> 8) as u8, 10_000u16 as u8])
            .is_some());
        assert!(table.get(&[2, 0, 0, 0, 0, 1]).is_none());
        // A network already in the list is not what a full list turns away.
        let now = start + Duration::from_secs(11);
        table.update(&numbered(9_990, &ssid(b"y")), 6, -30, 0, now);
        assert_eq!(table.len(), NETWORKS_MAX);
        assert_eq!(
            table.get(&[2, 0, 0, 0, 0x27, 0x06]).unwrap().beacon.ssid,
            b"y"
        );

        // Time takes the others away, joined or not, and leaves the one joined.
        table.expire(start + Duration::from_secs(200));
        assert_eq!(table.len(), 1);
        assert!(table.get(&home).is_some());
        table.pin(None);
        table.expire(start + Duration::from_secs(200));
        assert_eq!(table.len(), 0);

        // Of two heard at the same moment the weaker makes room.
        let mut table = BssTable::default();
        for number in 0..NETWORKS_MAX as u16 {
            let signal = if number == 77 { -90 } else { -60 };
            table.update(&numbered(number, &ssid(b"x")), 1, signal, 0, start);
        }
        table.update(&numbered(500, &ssid(b"x")), 1, -95, 0, start);
        assert_eq!(table.len(), NETWORKS_MAX);
        assert!(table.get(&[2, 0, 0, 0, 0, 77]).is_none());
        assert!(table.get(&[2, 0, 0, 0, 1, 244]).is_some());
    }

    #[test]
    fn what_is_kept_of_a_network_is_bounded() {
        let now = Instant::now();
        let mut table = BssTable::default();
        // As many rates as a frame holds, a beacon interval of 0, a DTIM period of 0.
        let mut elements = ssid(&[b'n'; 32]);
        for _ in 0..8 {
            elements.extend_from_slice(&[50, 255]);
            elements.extend_from_slice(&[0x82; 255]);
        }
        elements.extend_from_slice(&[5, 4, 7, 0, 0, 0]);
        let mut frame = numbered(1, &elements);
        frame[32] = 0;
        frame[33] = 0;
        let bssid = table.update(&frame, 1, -50, 0, now).unwrap();
        let bss = table.get(&bssid).unwrap();
        assert_eq!(bss.beacon.rates.len(), RATES_MAX);
        assert!(bss.beacon.rates.capacity() <= RATES_MAX);
        assert_eq!(bss.beacon.beacon_interval, DEFAULT_BEACON_INTERVAL);
        assert_eq!(bss.tim, Some((0, 1)));
        // A name longer than a name can be is no network.
        let long = [&[0u8, 33][..], &[b'n'; 33]].concat();
        assert_eq!(table.update(&numbered(2, &long), 1, -50, 0, now), None);

        assert_eq!(sane_tim(0, 0), (0, 1));
        assert_eq!(sane_tim(9, 0), (0, 1));
        assert_eq!(sane_tim(2, 3), (2, 3));
        assert_eq!(sane_tim(3, 3), (0, 3));
        assert_eq!(sane_tim(255, 255), (0, 255));
    }

    #[test]
    fn the_list_tells_when_it_changed() {
        let now = Instant::now();
        let mut table = BssTable::default();
        let version = table.version();
        table.update(&numbered(1, &ssid(b"x")), 1, -50, 0, now);
        let heard = table.version();
        assert_ne!(heard, version);
        // Not a beacon, and nothing to forget: no change.
        table.update(&[0x40, 0, 0], 1, -50, 0, now);
        table.expire(now + Duration::from_secs(10));
        assert_eq!(table.version(), heard);
        table.expire(now + Duration::from_secs(100));
        assert_ne!(table.version(), heard);
    }

    #[test]
    fn readers_share_the_texts_of_a_file() {
        let mut texts = Snapshots::default();
        assert!(texts.latest().is_none());
        // A thousand opens of a text that stays the same are one text.
        let first = texts.publish(b"state=idle\n");
        for _ in 0..1000 {
            let again = texts.publish(b"state=idle\n");
            assert!(again.ptr_eq(&first));
        }
        assert_eq!(texts.bytes(), 11);
        assert!(texts.latest().unwrap().ptr_eq(&first));
        assert_eq!(&*first.upgrade().unwrap(), b"state=idle\n");

        // A thousand different ones: the last few are kept, whoever still holds the others.
        let readers: Vec<_> = (0..1000u32)
            .map(|n| texts.publish(format!("signal=-{n:04}\n").as_bytes()))
            .collect();
        assert_eq!(texts.bytes(), SNAPSHOTS_MAX * 13);
        assert!(first.upgrade().is_none());
        assert!(readers[1000 - SNAPSHOTS_MAX - 1].upgrade().is_none());
        assert_eq!(
            &*readers[1000 - SNAPSHOTS_MAX].upgrade().unwrap(),
            b"signal=-0992\n"
        );
        assert_eq!(&*readers[999].upgrade().unwrap(), b"signal=-0999\n");
    }

    #[test]
    fn status_text() {
        let mut status = Status {
            state: State::Idle,
            ssid: None,
            bssid: None,
            signal_dbm: None,
            channel: None,
            reason: Some("left over".into()),
            mac: [0x98, 0xbd, 0x80, 0, 0, 1],
        };
        assert_eq!(
            status.text(),
            "state=idle\nssid=\nbssid=\nsignal=\nchannel=\nmac=98:bd:80:00:00:01\n"
        );
        status.state = State::Connected;
        status.ssid = Some(b"casa".to_vec());
        status.bssid = Some([2, 0, 0, 0, 0, 9]);
        status.signal_dbm = Some(-51);
        status.channel = Some(6);
        assert_eq!(
            status.text(),
            "state=connected\nssid=63617361\nbssid=02:00:00:00:00:09\nsignal=-51\nchannel=6\nmac=98:bd:80:00:00:01\n"
        );
        status.state = State::Failed;
        status.reason = Some("the network did not accept\nthe passphrase".into());
        assert!(status
            .text()
            .contains("\nreason=the network did not accept the passphrase\nmac="));
        assert_eq!(State::Scanning.as_str(), "scanning");
        assert_eq!(State::Connecting.as_str(), "connecting");
    }

    #[test]
    fn orders() {
        assert_eq!(Order::parse(b"scan\n"), Ok(Order::Scan));
        assert_eq!(Order::parse(b"disconnect"), Ok(Order::Disconnect));
        assert_eq!(
            Order::parse(b"connect 63617361 73656772656461646f\n"),
            Ok(Order::Connect {
                ssid: b"casa".to_vec(),
                passphrase: Some("segredado".into())
            })
        );
        // An open network; a script may leave a space behind the name.
        assert_eq!(
            Order::parse(b"connect 626172 \n"),
            Ok(Order::Connect {
                ssid: b"bar".to_vec(),
                passphrase: None
            })
        );
        assert!(Order::parse(b"").is_err());
        assert!(Order::parse(b"\n").is_err());
        assert!(Order::parse(b"join 6261").is_err());
        assert!(Order::parse(b"connect").is_err());
        assert!(Order::parse(b"connect casa").is_err());
        assert!(Order::parse(b"connect 626").is_err());
        assert!(
            Order::parse(&[b"connect ".as_slice(), "61".repeat(33).as_bytes()].concat()).is_err()
        );
        // Too short for a passphrase.
        assert!(Order::parse(b"connect 6261 61626364").is_err());
        assert!(Order::parse(b"connect 6261 fffefdfcfbfaf9f8").is_err());
        assert!(Order::parse(b"scan now").is_err());
        assert!(Order::parse(b"connect 6261 6162636465666768 extra").is_err());
        assert!(Order::parse(&[0xff, 0xfe]).is_err());

        // What is logged of an order does not hold the passphrase.
        let order = Order::parse(b"connect 63617361 73656772656461646f").unwrap();
        assert_eq!(format!("{order:?}"), "connect 63617361 (with a passphrase)");
        let Order::Connect { passphrase, .. } = order else {
            unreachable!()
        };
        assert_eq!(format!("{passphrase:?}"), "Some(<hidden>)");
        assert_eq!(passphrase.unwrap().as_str(), "segredado");
    }

    #[test]
    fn keys_and_text() {
        // IEEE 802.11's test vector: passphrase "password", SSID "IEEE".
        let key = pmk("password", b"IEEE");
        assert_eq!(
            hex(&key),
            "f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e"
        );
        // The key itself, as 64 digits, is taken as it is.
        let digits = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        assert_eq!(hex(&pmk(digits, b"IEEE")), digits);
        assert_eq!(unhex("0aFf"), Some(vec![0x0a, 0xff]));
        assert_eq!(unhex(""), Some(vec![]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(unhex("+1"), None);
        assert_eq!(ssid_for_log(b"casa"), "\"casa\"");
        assert_eq!(ssid_for_log(&[0, 0]), "<hidden>");
        assert_eq!(ssid_for_log(&[0xff, 1]), "ff01");
    }
}
