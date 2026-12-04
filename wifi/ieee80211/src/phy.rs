//! Legacy (802.11b/g/a) rates and channel numbering.

/// The 802.11b CCK rates 1, 2, 5.5 and 11 Mb/s, in units of 500 kb/s.
pub const CCK_RATES: [u8; 4] = [2, 4, 11, 22];

/// The OFDM rates 6, 9, 12, 18, 24, 36, 48 and 54 Mb/s, in units of 500 kb/s.
pub const OFDM_RATES: [u8; 8] = [12, 18, 24, 36, 48, 72, 96, 108];

/// The rates of an 802.11b/g station on 2.4 GHz: CCK followed by OFDM.
pub const RATES_2GHZ: [u8; 12] = [2, 4, 11, 22, 12, 18, 24, 36, 48, 72, 96, 108];

/// The rates of an 802.11a station on 5 GHz: OFDM only.
pub const RATES_5GHZ: [u8; 8] = OFDM_RATES;

/// One byte of a Supported Rates or Extended Supported Rates element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate(pub u8);

impl Rate {
    /// The flag marking a rate as part of the basic rate set of the BSS.
    pub const BASIC: u8 = 0x80;

    /// True if the rate belongs to the basic rate set: every station of the
    /// BSS must support it.
    pub fn is_basic(self) -> bool {
        self.0 & Self::BASIC != 0
    }

    /// The rate in units of 500 kb/s, without the basic flag.
    pub fn value(self) -> u8 {
        self.0 & 0x7f
    }

    /// The rate in kb/s.
    pub fn kbps(self) -> u32 {
        u32::from(self.value()) * 500
    }

    /// True if the byte is not a rate but a BSS membership selector (for
    /// example 0xFF, "HT PHY required"): a feature a station must support to
    /// join the BSS.
    pub fn is_membership_selector(self) -> bool {
        self.is_basic() && self.value() >= 122
    }
}

/// Centre frequency in MHz of a channel: 1 to 14 on 2.4 GHz and 36 to 177 on
/// 5 GHz. `None` for any other number.
pub fn channel_to_frequency(channel: u8) -> Option<u16> {
    match channel {
        1..=13 => Some(2407 + 5 * u16::from(channel)),
        14 => Some(2484),
        36..=177 => Some(5000 + 5 * u16::from(channel)),
        _ => None,
    }
}

/// Channel number of a centre frequency in MHz; the inverse of
/// [`channel_to_frequency`]. `None` for a frequency that is not the centre of
/// a channel in those ranges.
pub fn frequency_to_channel(mhz: u16) -> Option<u8> {
    let channel = match mhz {
        2484 => 14,
        2412..=2472 => (mhz - 2407) / 5,
        5180..=5885 => (mhz - 5000) / 5,
        _ => return None,
    };
    let channel = u8::try_from(channel).ok()?;
    // The division rounds down: keep only exact channel centres.
    (channel_to_frequency(channel) == Some(mhz)).then_some(channel)
}
