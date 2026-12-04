//! Joining a network, as far as it is layouts and arithmetic: the firmware's notion of a channel
//! (PHY context), of this station (MAC context), of the access point (station), the transmit
//! command that precedes every frame, keys and rate control.
//!
//! As in `api`, every layout is the structure of the same name in OpenBSD's if_iwxreg.h, held to
//! its size and offsets by the tests, and every function names the one of if_iwx.c it follows.
//! The reference fills one layout per command whatever version the firmware announces, except
//! where a function says otherwise. No HT, VHT or HE: a node here is an 802.11a/g node.
//! Nothing here touches the card.

use std::mem::size_of;

use crate::api::{bytes_of, pod, read, zeroed, CmdHeader, FC0_TYPE_DATA, FC0_TYPE_MASK};
use crate::reg::*;

/// net80211's IEEE80211_RATE_BASIC and IEEE80211_RATE_VAL: a rate in units of 500 kb/s, with the
/// top bit saying that every station of the network must support it.
pub const RATE_BASIC: u8 = 0x80;
pub const RATE_VAL: u8 = 0x7f;
/// IEEE80211_DUR_TU: a "time unit" in microseconds.
const DUR_TU: u32 = 1024;
/// IEEE80211_MAX_LEN: the longest frame without HT, with its check sequence and WEP's additions.
const IEEE80211_MAX_LEN: u16 = 2312;
/// IEEE80211_FC1_PROTECTED.
const FC1_PROTECTED: u8 = 0x40;

/// if_iwx.c: iwx_rates, the rates before HT, by "rate index": the rate in 500 kb/s and its PLCP
/// value (IWX_RATE_INVM_PLCP for the indices that are only HT rates).
const IWX_RATES: [(u8, u32); 16] = [
    (2, IWX_RATE_1M_PLCP),
    (4, IWX_RATE_2M_PLCP),
    (11, IWX_RATE_5M_PLCP),
    (22, IWX_RATE_11M_PLCP),
    (12, IWX_RATE_6M_PLCP),
    (18, IWX_RATE_9M_PLCP),
    (24, IWX_RATE_12M_PLCP),
    (26, IWX_RATE_INVM_PLCP),
    (36, IWX_RATE_18M_PLCP),
    (48, IWX_RATE_24M_PLCP),
    (52, IWX_RATE_INVM_PLCP),
    (72, IWX_RATE_36M_PLCP),
    (78, IWX_RATE_INVM_PLCP),
    (96, IWX_RATE_48M_PLCP),
    (104, IWX_RATE_INVM_PLCP),
    (108, IWX_RATE_54M_PLCP),
];
/// IWX_RIDX_OFDM: the first index that is not a CCK rate.
const RIDX_OFDM: usize = 4;

/// net80211's ieee80211_std_rateset_11b, _11a and _11g: the firmware counts rates by their
/// place in these.
const RATESET_11B: [u8; 4] = [2, 4, 11, 22];
const RATESET_11A: [u8; 8] = [12, 18, 24, 36, 48, 72, 96, 108];
const RATESET_11G: [u8; 12] = [2, 4, 11, 22, 12, 18, 24, 36, 48, 72, 96, 108];

/// IWX_FW_CMD_ID_AND_COLOR.
const fn id_and_color(id: u32, color: u32) -> u32 {
    (id << IWX_FW_CTXT_ID_POS) | (color << IWX_FW_CTXT_COLOR_POS)
}

/// The one PHY context and the one MAC context the driver uses are both number 0, colour 0, as
/// in the reference (sc_phyctxt[0], and a node whose in_id and in_color stay zero).
const PHY_ID: u32 = 0;
const MAC_ID_AND_COLOR: u32 = id_and_color(0, 0);

pod! {
    /// struct iwx_fw_channel_info (CHANNEL_CONFIG_API_S_VER_2).
    pub struct FwChannelInfo {
        pub channel: u32,
        pub band: u8,
        pub width: u8,
        pub ctrl_pos: u8,
        pub reserved: u8,
    }

    /// struct iwx_phy_context_cmd_uhb: the layout for firmware with
    /// IWX_UCODE_TLV_CAPA_ULTRA_HB_CHANNELS, which iwlwifi-cc-a0-77.ucode has.
    pub struct PhyContextCmdUhb {
        pub id_and_color: u32,
        pub action: u32,
        pub ci: FwChannelInfo,
        pub lmac_id: u32,
        pub rxchain_info: u32,
        pub dsp_cfg_flags: u32,
        pub reserved: u32,
    }

    /// struct iwx_rlc_config_cmd (RLC_CONFIG_CMD_API_S_VER_2), with its iwx_rlc_properties and
    /// iwx_sad_properties.
    pub struct RlcConfigCmd {
        pub phy_id: u32,
        pub rx_chain_info: u32,
        pub rlc_reserved: u32,
        pub chain_a_sad_mode: u32,
        pub chain_b_sad_mode: u32,
        pub sad_mac_id: u32,
        pub sad_reserved: u32,
        pub flags: u8,
        pub reserved: [u8; 3],
    }

    /// struct iwx_ac_qos.
    pub struct AcQos {
        pub cw_min: u16,
        pub cw_max: u16,
        pub aifsn: u8,
        pub fifos_mask: u8,
        pub edca_txop: u16,
    }

    /// struct iwx_mac_data_sta.
    pub struct MacDataSta {
        pub is_assoc: u32,
        pub dtim_time: u32,
        pub dtim_tsf: u64,
        pub bi: u32,
        pub reserved1: u32,
        pub dtim_interval: u32,
        pub data_policy: u32,
        pub listen_interval: u32,
        pub assoc_id: u32,
        pub assoc_beacon_arrive_time: u32,
    }

    /// struct iwx_mac_ctx_cmd, with the station's part of its union and the union's remainder.
    pub struct MacCtxCmd {
        pub id_and_color: u32,
        pub action: u32,
        pub mac_type: u32,
        pub tsf_id: u32,
        pub node_addr: [u8; 6],
        pub reserved_for_node_addr: u16,
        pub bssid_addr: [u8; 6],
        pub reserved_for_bssid_addr: u16,
        pub cck_rates: u32,
        pub ofdm_rates: u32,
        pub protection_flags: u32,
        pub cck_short_preamble: u32,
        pub short_slot: u32,
        pub filter_flags: u32,
        pub qos_flags: u32,
        pub ac: [AcQos; IWX_AC_NUM as usize + 1],
        pub sta: MacDataSta,
        pub union_rest: u32,
    }

    /// struct iwx_binding_cmd (IWX_BINDING_CMD_API_S_VER_2).
    pub struct BindingCmd {
        pub id_and_color: u32,
        pub action: u32,
        pub macs: [u32; IWX_MAX_MACS_IN_BINDING as usize],
        pub phy: u32,
        pub lmac_id: u32,
    }

    /// struct iwx_add_sta_cmd.
    pub struct AddStaCmd {
        pub add_modify: u8,
        pub awake_acs: u8,
        pub tid_disable_tx: u16,
        pub mac_id_n_color: u32,
        pub addr: [u8; 6],
        pub reserved2: u16,
        pub sta_id: u8,
        pub modify_mask: u8,
        pub reserved3: u16,
        pub station_flags: u32,
        pub station_flags_msk: u32,
        pub add_immediate_ba_tid: u8,
        pub remove_immediate_ba_tid: u8,
        pub add_immediate_ba_ssn: u16,
        pub sleep_tx_count: u16,
        pub sleep_state_flags: u8,
        pub station_type: u8,
        pub assoc_id: u16,
        pub beamform_flags: u16,
        pub tfd_queue_msk: u32,
        pub rx_ba_window: u16,
        pub sp_length: u8,
        pub uapsd_acs: u8,
    }

    /// struct iwx_rm_sta_cmd.
    pub struct RmStaCmd {
        pub sta_id: u8,
        pub reserved: [u8; 3],
    }

    /// struct iwx_scd_queue_cfg_cmd (TX_QUEUE_CFG_CMD_API_S_VER_3) with the "add" part of its union.
    pub struct ScdQueueCfgAdd {
        pub operation: u32,
        pub sta_mask: u32,
        pub tid: u8,
        pub reserved: [u8; 3],
        pub flags: u32,
        pub cb_size: u32,
        pub bc_dram_addr: u64,
        pub tfdq_dram_addr: u64,
    }

    /// struct iwx_scd_queue_cfg_cmd with the "remove" part of its union and the union's remainder.
    pub struct ScdQueueCfgRemove {
        pub operation: u32,
        pub sta_mask: u32,
        pub tid: u32,
        pub union_rest: [u8; 24],
    }

    /// struct iwx_tx_queue_cfg_rsp.
    pub struct TxQueueCfgRsp {
        pub queue_number: u16,
        pub flags: u16,
        pub write_pointer: u16,
        pub reserved: u16,
    }

    /// struct iwx_session_prot_cmd (SESSION_PROTECTION_CMD_API_S_VER_1).
    pub struct SessionProtCmd {
        pub id_and_color: u32,
        pub action: u32,
        pub conf_id: u32,
        pub duration_tu: u32,
        pub repetition_count: u32,
        pub interval: u32,
    }

    /// struct iwx_session_prot_notif.
    pub struct SessionProtNotif {
        pub mac_id: u32,
        pub status: u32,
        pub start: u32,
        pub conf_id: u32,
    }

    /// struct iwx_tx_cmd_gen2 with its iwx_dram_sec_info; the frame's header follows it.
    pub struct TxCmdGen2 {
        pub len: u16,
        pub offload_assist: u16,
        pub flags: u32,
        pub pn_low: u32,
        pub pn_high: u16,
        pub aux_info: u16,
        pub rate_n_flags: u32,
    }

    /// struct iwx_tx_resp (TX_RSP_API_S_VER_6) with its one iwx_agg_tx_status; a word follows it.
    pub struct TxResp {
        pub frame_count: u8,
        pub bt_kill_count: u8,
        pub failure_rts: u8,
        pub failure_frame: u8,
        pub initial_rate: u32,
        pub wireless_media_time: u16,
        pub pa_status: u8,
        pub pa_integ_res_a: [u8; 3],
        pub pa_integ_res_b: [u8; 3],
        pub pa_integ_res_c: [u8; 3],
        pub measurement_req_id: u16,
        pub reduced_tpc: u8,
        pub reserved: u8,
        pub tfd_info: u32,
        pub seq_ctl: u16,
        pub byte_cnt: u16,
        pub tlc_info: u8,
        pub ra_tid: u8,
        pub frame_ctrl: u16,
        pub tx_queue: u16,
        pub reserved2: u16,
        pub status: u16,
        pub sequence: u16,
    }

    /// struct iwx_tx_path_flush_cmd (TX_PATH_FLUSH_CMD_API_S_VER_2).
    pub struct TxPathFlushCmd {
        pub sta_id: u32,
        pub tid_mask: u16,
        pub reserved: u16,
    }

    /// struct iwx_flush_queue_info.
    pub struct FlushQueueInfo {
        pub tid: u16,
        pub queue_num: u16,
        pub read_before_flush: u16,
        pub read_after_flush: u16,
    }

    /// struct iwx_tx_path_flush_cmd_rsp.
    pub struct TxPathFlushCmdRsp {
        pub sta_id: u16,
        pub num_flushed_queues: u16,
        pub queues: [FlushQueueInfo; IWX_TX_FLUSH_QUEUE_RSP as usize],
    }

    /// struct iwx_statistics_cmd.
    pub struct StatisticsCmd {
        pub flags: u32,
    }

    /// struct iwx_sf_cfg_cmd (IWX_SF_CFG_API_S_VER_2).
    pub struct SfCfgCmd {
        pub state: u32,
        pub watermark: [u32; IWX_SF_TRANSIENT_STATES_NUMBER as usize],
        pub long_delay_timeouts: [[u32; IWX_SF_NUM_TIMEOUT_TYPES as usize]; IWX_SF_NUM_SCENARIO as usize],
        pub full_on_timeouts: [[u32; IWX_SF_NUM_TIMEOUT_TYPES as usize]; IWX_SF_NUM_SCENARIO as usize],
    }

    /// struct iwx_mcast_filter_cmd, without addresses after it.
    pub struct McastFilterCmd {
        pub filter_own: u8,
        pub port_id: u8,
        pub count: u8,
        pub pass_all: u8,
        pub bssid: [u8; 6],
        pub reserved: [u8; 2],
    }

    /// struct iwx_mac_power_cmd.
    pub struct MacPowerCmd {
        pub id_and_color: u32,
        pub flags: u16,
        pub keep_alive_seconds: u16,
        pub rx_data_timeout: u32,
        pub tx_data_timeout: u32,
        pub rx_data_timeout_uapsd: u32,
        pub tx_data_timeout_uapsd: u32,
        pub lprx_rssi_threshold: u8,
        pub skip_dtim_periods: u8,
        pub snooze_interval: u16,
        pub snooze_window: u16,
        pub snooze_step: u8,
        pub qndp_tid: u8,
        pub uapsd_ac_flags: u8,
        pub uapsd_max_sp: u8,
        pub heavy_tx_thld_packets: u8,
        pub heavy_rx_thld_packets: u8,
        pub heavy_tx_thld_percentage: u8,
        pub heavy_rx_thld_percentage: u8,
        pub limited_ps_threshold: u8,
        pub reserved: u8,
    }

    /// struct iwx_tlc_config_cmd_v4 (TLC_MNG_CONFIG_CMD_API_S_VER_4): what the firmware's rate
    /// control may use towards the access point.
    pub struct TlcConfigCmdV4 {
        pub sta_id: u8,
        pub reserved1: [u8; 3],
        pub max_ch_width: u8,
        pub mode: u8,
        pub chains: u8,
        pub sgi_ch_width_supp: u8,
        pub flags: u16,
        pub non_ht_rates: u16,
        pub ht_rates: [[u16; IWX_TLC_MCS_PER_BW_NUM_V4 as usize]; IWX_TLC_NSS_MAX as usize],
        pub max_mpdu_len: u16,
        pub max_tx_op: u16,
    }

    /// struct iwx_tlc_update_notif.
    pub struct TlcUpdateNotif {
        pub sta_id: u8,
        pub reserved: [u8; 3],
        pub flags: u32,
        pub rate: u32,
        pub amsdu_size: u32,
        pub amsdu_enabled: u32,
    }

    /// struct iwx_sec_key_cmd (SEC_KEY_CMD_API_S_VER_1) with the "add" part of its union, which
    /// is also the union's size; a removal uses its first three words.
    pub struct SecKeyCmd {
        pub action: u32,
        pub sta_mask: u32,
        pub key_id: u32,
        pub key_flags: u32,
        pub key: [u8; 32],
        pub tkip_mic_rx_key: [u8; 8],
        pub tkip_mic_tx_key: [u8; 8],
        pub rx_seq: u64,
        pub tx_seq: u64,
    }

    /// struct iwx_missed_beacons_notif.
    pub struct MissedBeaconsNotif {
        pub mac_id: u32,
        pub consec_missed_beacons_since_last_rx: u32,
        pub consec_missed_beacons: u32,
        pub num_expected_beacons: u32,
        pub num_recvd_beacons: u32,
    }
}

// ---- Rates ----

/// The rates both sides have, in the access point's order and with its basic flags: what
/// net80211's ieee80211_setup_rates leaves in ni_rates. `ap_rates` are a beacon's or association
/// response's Supported Rates and Extended Supported Rates.
pub fn negotiate_rates(ap_rates: &[u8], is_2ghz: bool) -> Vec<u8> {
    let ours: &[u8] = if is_2ghz { &RATESET_11G } else { &RATESET_11A };
    let mut rates = Vec::new();
    for &rate in ap_rates {
        let value = rate & RATE_VAL;
        if ours.contains(&value) && !rates.iter().any(|r: &u8| r & RATE_VAL == value) {
            rates.push(rate);
        }
    }
    rates
}

/// What the station says it supports in its association request: the band's rates, those the
/// network calls basic marked so.
pub fn own_rates(negotiated: &[u8], is_2ghz: bool) -> Vec<u8> {
    let ours: &[u8] = if is_2ghz { &RATESET_11G } else { &RATESET_11A };
    ours.iter()
        .map(|&value| {
            let basic = negotiated
                .iter()
                .any(|&r| r & RATE_VAL == value && r & RATE_BASIC != 0);
            if basic {
                value | RATE_BASIC
            } else {
                value
            }
        })
        .collect()
}

/// ieee80211_min_basic_rate: the slowest rate every station of the network must support.
pub fn min_basic_rate(rates: &[u8], is_2ghz: bool) -> u8 {
    rates
        .iter()
        .filter(|&&r| r & RATE_BASIC != 0)
        .map(|&r| r & RATE_VAL)
        .min()
        .unwrap_or(if is_2ghz { 2 } else { 12 })
}

/// iwx_rval2ridx: the rate index of a rate; one past the table for a rate it does not have.
fn rval2ridx(rval: u8) -> usize {
    IWX_RATES
        .iter()
        .position(|&(rate, plcp)| plcp != IWX_RATE_INVM_PLCP && rate == rval)
        .unwrap_or(IWX_RATES.len())
}

/// iwx_ridx2rate: the negotiated rate, with its basic flag, that has this rate index.
fn ridx2rate(rates: &[u8], ridx: usize) -> u8 {
    rates
        .iter()
        .copied()
        .find(|&r| r & RATE_VAL == IWX_RATES[ridx].0)
        .unwrap_or(0)
}

/// iwx_ack_rates: the rates acknowledgements may be sent at, as the two bitmaps the firmware
/// wants (CCK from bit 0, OFDM from bit 0).
pub fn ack_rates(rates: &[u8], is_2ghz: bool) -> (u32, u32) {
    let first_ofdm = IWX_FIRST_OFDM_RATE as usize;
    let mut lowest_present_ofdm: Option<usize> = None;
    let mut lowest_present_cck: Option<usize> = None;
    let mut cck = 0u32;
    let mut ofdm = 0u32;

    if is_2ghz {
        for i in IWX_FIRST_CCK_RATE as usize..first_ofdm {
            if ridx2rate(rates, i) & RATE_BASIC == 0 {
                continue;
            }
            cck |= 1 << i;
            if lowest_present_cck.is_none_or(|lowest| lowest > i) {
                lowest_present_cck = Some(i);
            }
        }
    }
    for i in first_ofdm..=IWX_LAST_NON_HT_RATE as usize {
        if ridx2rate(rates, i) & RATE_BASIC == 0 {
            continue;
        }
        ofdm |= 1 << (i - first_ofdm);
        if lowest_present_ofdm.is_none_or(|lowest| lowest > i) {
            lowest_present_ofdm = Some(i);
        }
    }

    // The mandatory rates below all the basic ones are added: a response to a frame goes at the
    // highest mandatory rate not above the frame's when no basic rate fits. The reference
    // compares with "nothing present" as -1, so that nothing is added then.
    let below =
        |index: u32, lowest: Option<usize>| lowest.is_some_and(|lowest| (index as usize) < lowest);
    if below(IWX_RATE_24M_INDEX, lowest_present_ofdm) {
        ofdm |= (1 << IWX_RATE_24M_INDEX) >> first_ofdm;
    }
    if below(IWX_RATE_12M_INDEX, lowest_present_ofdm) {
        ofdm |= (1 << IWX_RATE_12M_INDEX) >> first_ofdm;
    }
    // 6M already there or needed so always add.
    ofdm |= (1 << IWX_RATE_6M_INDEX) >> first_ofdm;

    if below(IWX_RATE_11M_INDEX, lowest_present_cck) {
        cck |= (1 << IWX_RATE_11M_INDEX) >> IWX_FIRST_CCK_RATE;
    }
    if below(IWX_RATE_5M_INDEX, lowest_present_cck) {
        cck |= (1 << IWX_RATE_5M_INDEX) >> IWX_FIRST_CCK_RATE;
    }
    if below(IWX_RATE_2M_INDEX, lowest_present_cck) {
        cck |= (1 << IWX_RATE_2M_INDEX) >> IWX_FIRST_CCK_RATE;
    }
    // 1M already there or needed so always add.
    cck |= (1 << IWX_RATE_1M_INDEX) >> IWX_FIRST_CCK_RATE;

    (cck, ofdm)
}

// ---- Contexts ----

/// What the firmware is told about the network being joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub myaddr: [u8; 6],
    pub bssid: [u8; 6],
    pub channel: u8,
    pub is_2ghz: bool,
    /// The negotiated rates, with the network's basic flags.
    pub rates: Vec<u8>,
    /// IEEE80211_F_SHPREAMBLE, IEEE80211_F_SHSLOT, IEEE80211_F_USEPROT.
    pub short_preamble: bool,
    pub short_slot: bool,
    pub erp_protection: bool,
    /// The beacon interval, in time units.
    pub beacon_interval: u16,
    /// From the last beacon heard: its DTIM count and period (zero while unknown), the access
    /// point's clock in it, and the card's clock when it arrived.
    pub dtim_count: u8,
    pub dtim_period: u8,
    pub beacon_tsf: u64,
    pub beacon_rstamp: u32,
    /// The association identifier, once associated.
    pub aid: u16,
}

/// The receive chains of iwx_phy_ctxt_cmd and iwx_phy_send_rlc.
fn rx_chain_info(valid_rx_ant: u8, chains_static: u8, chains_dynamic: u8) -> u32 {
    (u32::from(valid_rx_ant) << IWX_PHY_RX_CHAIN_VALID_POS)
        | (u32::from(chains_static) << IWX_PHY_RX_CHAIN_CNT_POS)
        | (u32::from(chains_dynamic) << IWX_PHY_RX_CHAIN_MIMO_CNT_POS)
}

/// iwx_phy_ctxt_cmd_uhb_v3_v4 for a 20 MHz channel. `cdb` is IWX_UCODE_TLV_CAPA_CDB_SUPPORT;
/// `rlc_v2` says the receive chains go in their own command (IWX_RLC_CONFIG_CMD version 2).
pub fn phy_ctxt_cmd(
    node: &Node,
    action: u32,
    cdb: bool,
    rlc_v2: bool,
    valid_rx_ant: u8,
) -> PhyContextCmdUhb {
    let mut cmd: PhyContextCmdUhb = zeroed();
    cmd.id_and_color = id_and_color(PHY_ID, 0);
    cmd.action = action;
    cmd.lmac_id = if node.is_2ghz || !cdb {
        IWX_LMAC_24G_INDEX
    } else {
        IWX_LMAC_5G_INDEX
    };
    cmd.ci = FwChannelInfo {
        channel: u32::from(node.channel),
        band: if node.is_2ghz {
            IWX_PHY_BAND_24
        } else {
            IWX_PHY_BAND_5
        } as u8,
        width: IWX_PHY_VHT_CHANNEL_MODE20 as u8,
        ctrl_pos: IWX_PHY_VHT_CTRL_POS_1_BELOW as u8,
        reserved: 0,
    };
    if !rlc_v2 {
        cmd.rxchain_info = rx_chain_info(valid_rx_ant, 1, 1);
    }
    cmd
}

/// iwx_phy_send_rlc with one chain, as iwx_auth asks.
pub fn rlc_config_cmd(valid_rx_ant: u8) -> RlcConfigCmd {
    let mut cmd: RlcConfigCmd = zeroed();
    cmd.phy_id = PHY_ID;
    cmd.rx_chain_info = rx_chain_info(valid_rx_ant, 1, 1);
    cmd
}

/// net80211's ieee80211_edca_table for 802.11a and g, by access category in its order (best
/// effort, background, video, voice): ECWmin, ECWmax, AIFSN, TXOP limit. With the firmware's
/// transmit FIFO of each (iwx_ac_to_tx_fifo).
const EDCA: [(u32, [u16; 4]); 4] = [
    (IWX_GEN2_EDCA_TX_FIFO_BE, [4, 10, 3, 0]),
    (IWX_GEN2_EDCA_TX_FIFO_BK, [4, 10, 7, 0]),
    (IWX_GEN2_EDCA_TX_FIFO_VI, [3, 4, 2, 94]),
    (IWX_GEN2_EDCA_TX_FIFO_VO, [2, 3, 2, 47]),
];

/// iwx_mac_ctxt_cmd with iwx_mac_ctxt_cmd_common and iwx_mac_ctxt_cmd_fill_sta, for a station.
pub fn mac_ctxt_cmd(node: &Node, action: u32, assoc: bool) -> MacCtxCmd {
    let mut cmd: MacCtxCmd = zeroed();
    cmd.id_and_color = MAC_ID_AND_COLOR;
    cmd.action = action;
    if action == IWX_FW_CTXT_ACTION_REMOVE {
        return cmd;
    }

    cmd.mac_type = IWX_FW_MAC_TYPE_BSS_STA;
    cmd.tsf_id = IWX_TSF_ID_A;
    cmd.node_addr = node.myaddr;
    cmd.bssid_addr = node.bssid;
    let (cck, ofdm) = ack_rates(&node.rates, node.is_2ghz);
    cmd.cck_rates = cck;
    cmd.ofdm_rates = ofdm;
    cmd.cck_short_preamble = if node.short_preamble {
        IWX_MAC_FLG_SHORT_PREAMBLE
    } else {
        0
    };
    cmd.short_slot = if node.short_slot {
        IWX_MAC_FLG_SHORT_SLOT
    } else {
        0
    };

    let mut ac = cmd.ac;
    for (txf, [ecwmin, ecwmax, aifsn, txoplimit]) in EDCA {
        ac[txf as usize] = AcQos {
            cw_min: (1 << ecwmin) - 1,
            cw_max: (1 << ecwmax) - 1,
            aifsn: aifsn as u8,
            fifos_mask: 1 << txf,
            edca_txop: txoplimit * 32,
        };
    }
    cmd.ac = ac;
    // No IWX_MAC_QOS_FLG_UPDATE_EDCA: the node is not a QoS node.

    if node.erp_protection {
        cmd.protection_flags |= IWX_MAC_PROT_FLG_TGG_PROTECT;
    }
    cmd.filter_flags = IWX_MAC_FILTER_ACCEPT_GRP;

    // Beacons pass as long as the station is not associated or the DTIM period is not known.
    if !assoc || node.aid == 0 || node.dtim_period == 0 {
        cmd.filter_flags |= IWX_MAC_FILTER_IN_BEACON;
    }

    let intval = u32::from(node.beacon_interval);
    // In microseconds, which a count of 255 beacons of 65535 time units does not fit in 32
    // bits; the card's clock (dtim_time) has 32 and wraps.
    let dtim_off = u64::from(node.dtim_count) * u64::from(intval) * u64::from(DUR_TU);
    let mut sta: MacDataSta = zeroed();
    sta.is_assoc = u32::from(assoc);
    if assoc {
        sta.dtim_time = node.beacon_rstamp.wrapping_add(dtim_off as u32);
        sta.dtim_tsf = node.beacon_tsf.wrapping_add(dtim_off);
        sta.assoc_beacon_arrive_time = node.beacon_rstamp;
    }
    sta.bi = intval;
    // At most 65535 * 255.
    sta.dtim_interval = intval * u32::from(node.dtim_period);
    sta.data_policy = 0;
    sta.listen_interval = 10;
    sta.assoc_id = u32::from(node.aid);
    cmd.sta = sta;
    cmd
}

/// Whether an association identifier is one an access point may give: 1 to 2007
/// (IEEE80211_AID_MAX), the two top bits of its field left out.
pub fn valid_aid(aid: u16) -> bool {
    (1..=2007).contains(&aid)
}

/// iwx_binding_cmd: the MAC context onto the PHY context.
pub fn binding_cmd(node: &Node, action: u32, cdb: bool) -> BindingCmd {
    let mut cmd: BindingCmd = zeroed();
    cmd.id_and_color = id_and_color(PHY_ID, 0);
    cmd.action = action;
    cmd.phy = id_and_color(PHY_ID, 0);
    let mut macs = [IWX_FW_CTXT_INVALID; IWX_MAX_MACS_IN_BINDING as usize];
    macs[0] = MAC_ID_AND_COLOR;
    cmd.macs = macs;
    cmd.lmac_id = if node.is_2ghz || !cdb {
        IWX_LMAC_24G_INDEX
    } else {
        IWX_LMAC_5G_INDEX
    };
    cmd
}

/// iwx_add_sta_cmd for a node without HT: the access point as the firmware's station 0.
pub fn add_sta_cmd(node: &Node, update: bool) -> AddStaCmd {
    let mut cmd: AddStaCmd = zeroed();
    cmd.sta_id = IWX_STATION_ID as u8;
    cmd.station_type = IWX_STA_LINK as u8;
    cmd.mac_id_n_color = MAC_ID_AND_COLOR;
    if !update {
        cmd.addr = node.bssid;
    }
    cmd.add_modify = u8::from(update);
    cmd.station_flags_msk = IWX_STA_FLG_FAT_EN_MSK | IWX_STA_FLG_MIMO_EN_MSK;
    cmd
}

/// iwx_drain_sta: whether the firmware discards what is queued for the station.
pub fn drain_sta_cmd(drain: bool) -> AddStaCmd {
    let mut cmd: AddStaCmd = zeroed();
    cmd.mac_id_n_color = MAC_ID_AND_COLOR;
    cmd.sta_id = IWX_STATION_ID as u8;
    cmd.add_modify = IWX_STA_MODE_MODIFY as u8;
    cmd.station_flags = if drain { IWX_STA_FLG_DRAIN_FLOW } else { 0 };
    cmd.station_flags_msk = IWX_STA_FLG_DRAIN_FLOW;
    cmd
}

/// iwx_enable_txq with version 3 of IWX_SCD_QUEUE_CONFIG_CMD: a transmit queue for the station.
pub fn scd_queue_add(
    tid: u8,
    num_slots: u32,
    bc_tbl_paddr: u64,
    tfdq_paddr: u64,
) -> ScdQueueCfgAdd {
    let mut cmd: ScdQueueCfgAdd = zeroed();
    cmd.operation = IWX_SCD_QUEUE_ADD;
    cmd.tfdq_dram_addr = tfdq_paddr;
    cmd.bc_dram_addr = bc_tbl_paddr;
    // IWX_TFD_QUEUE_CB_SIZE.
    cmd.cb_size = num_slots.ilog2() - 3;
    cmd.flags = 0;
    cmd.sta_mask = 1 << IWX_STATION_ID;
    cmd.tid = tid;
    cmd
}

/// iwx_disable_txq with version 3 of the command.
pub fn scd_queue_remove(tid: u8) -> ScdQueueCfgRemove {
    let mut cmd: ScdQueueCfgRemove = zeroed();
    cmd.operation = IWX_SCD_QUEUE_REMOVE;
    cmd.sta_mask = 1 << IWX_STATION_ID;
    cmd.tid = u32::from(tid);
    cmd
}

/// iwx_schedule_session_protection and iwx_unprotect_session: asks the firmware to stay on
/// the network's channel while the station associates.
pub fn session_prot_cmd(action: u32, duration_tu: u32) -> SessionProtCmd {
    let mut cmd: SessionProtCmd = zeroed();
    cmd.id_and_color = MAC_ID_AND_COLOR;
    cmd.action = action;
    cmd.conf_id = IWX_SESSION_PROTECT_CONF_ASSOC;
    cmd.duration_tu = duration_tu;
    cmd
}

/// if_iwx.c: iwx_sf_full_timeout, the aging and idle timers of a single network.
const SF_FULL_TIMEOUT: [[u32; 2]; 5] = [
    [
        IWX_SF_SINGLE_UNICAST_AGING_TIMER,
        IWX_SF_SINGLE_UNICAST_IDLE_TIMER,
    ],
    [
        IWX_SF_AGG_UNICAST_AGING_TIMER,
        IWX_SF_AGG_UNICAST_IDLE_TIMER,
    ],
    [IWX_SF_MCAST_AGING_TIMER, IWX_SF_MCAST_IDLE_TIMER],
    [IWX_SF_BA_AGING_TIMER, IWX_SF_BA_IDLE_TIMER],
    [IWX_SF_TX_RE_AGING_TIMER, IWX_SF_TX_RE_IDLE_TIMER],
];
/// if_iwx.c: iwx_sf_full_timeout_def, the same in the default configuration.
const SF_FULL_TIMEOUT_DEF: [[u32; 2]; 5] = [
    [
        IWX_SF_SINGLE_UNICAST_AGING_TIMER_DEF,
        IWX_SF_SINGLE_UNICAST_IDLE_TIMER_DEF,
    ],
    [
        IWX_SF_AGG_UNICAST_AGING_TIMER_DEF,
        IWX_SF_AGG_UNICAST_IDLE_TIMER_DEF,
    ],
    [IWX_SF_MCAST_AGING_TIMER_DEF, IWX_SF_MCAST_IDLE_TIMER_DEF],
    [IWX_SF_BA_AGING_TIMER_DEF, IWX_SF_BA_IDLE_TIMER_DEF],
    [IWX_SF_TX_RE_AGING_TIMER_DEF, IWX_SF_TX_RE_IDLE_TIMER_DEF],
];

/// iwx_sf_config with iwx_fill_sf_command ("smart FIFO"): IWX_SF_FULL_ON once associated to a
/// node without HT, IWX_SF_INIT_OFF when leaving it.
pub fn sf_cfg_cmd(new_state: u32) -> SfCfgCmd {
    let associated = new_state == IWX_SF_FULL_ON;
    let mut cmd: SfCfgCmd = zeroed();
    cmd.state = new_state;
    let mut watermark = [0u32; 2];
    watermark[IWX_SF_LONG_DELAY_ON as usize] = IWX_SF_W_MARK_SCAN;
    watermark[IWX_SF_FULL_ON as usize] = if associated {
        IWX_SF_W_MARK_LEGACY
    } else {
        IWX_SF_W_MARK_MIMO2
    };
    cmd.watermark = watermark;
    cmd.long_delay_timeouts = [[IWX_SF_LONG_DELAY_AGING_TIMER; 2]; 5];
    cmd.full_on_timeouts = if associated {
        SF_FULL_TIMEOUT
    } else {
        SF_FULL_TIMEOUT_DEF
    };
    cmd
}

/// iwx_allow_mcast: every group-addressed frame of the network passes.
pub fn mcast_filter_cmd(bssid: &[u8; 6]) -> McastFilterCmd {
    let mut cmd: McastFilterCmd = zeroed();
    cmd.filter_own = 1;
    cmd.port_id = 0;
    cmd.count = 0;
    cmd.pass_all = 1;
    cmd.bssid = *bssid;
    cmd
}

/// The per-network part of iwx_set_pslevel with power saving off (level 0): only how often the
/// firmware sends a frame to keep the association alive.
pub fn mac_power_cmd(node: &Node) -> MacPowerCmd {
    // IWX_POWER_KEEP_ALIVE_PERIOD_SEC.
    const KEEP_ALIVE_PERIOD_SEC: u32 = 25;
    let mut cmd: MacPowerCmd = zeroed();
    cmd.id_and_color = MAC_ID_AND_COLOR;
    let dtim_period = if node.dtim_period != 0 {
        u32::from(node.dtim_period)
    } else {
        1
    };
    let dtim_msec = dtim_period * u32::from(node.beacon_interval);
    let keep_alive = (3 * dtim_msec).max(1000 * KEEP_ALIVE_PERIOD_SEC);
    cmd.keep_alive_seconds = (keep_alive.next_multiple_of(1000) / 1000) as u16;
    cmd
}

/// iwx_rs_init_v4 for a node without HT: the rates the firmware's rate control may use.
/// `None` if a rate is not one of 802.11g's.
pub fn tlc_config_cmd(node: &Node) -> Option<TlcConfigCmdV4> {
    let mut cmd: TlcConfigCmdV4 = zeroed();
    let mut non_ht_rates = 0u16;
    for &rate in &node.rates {
        // iwx_rs_rval2idx.
        let idx = RATESET_11G.iter().position(|&r| r == rate & RATE_VAL)?;
        non_ht_rates |= 1 << idx;
    }
    cmd.non_ht_rates = non_ht_rates;
    cmd.mode = IWX_TLC_MNG_MODE_NON_HT as u8;
    cmd.sta_id = IWX_STATION_ID as u8;
    cmd.max_ch_width = IWX_TLC_MNG_CH_WIDTH_20MHZ as u8;
    cmd.chains = IWX_TLC_MNG_CHAIN_A_MSK as u8;
    cmd.max_mpdu_len = IEEE80211_MAX_LEN;
    Some(cmd)
}

/// iwx_rs_update for a rate that is not an HT or VHT rate: the rate, in 500 kb/s, the firmware
/// now sends at. `ver2` is whether the notification is of version 3 or later.
pub fn tlc_rate(notif: &TlcUpdateNotif, ver2: bool) -> Option<u8> {
    if u32::from(notif.sta_id) != IWX_STATION_ID || notif.flags & IWX_TLC_NOTIF_FLAG_RATE == 0 {
        return None;
    }
    let rate_n_flags = notif.rate;
    if ver2 {
        let mod_type = rate_n_flags & IWX_RATE_MCS_MOD_TYPE_MSK;
        if mod_type == IWX_RATE_MCS_VHT_MSK || mod_type == IWX_RATE_MCS_HT_MSK {
            return None;
        }
        let ridx = (rate_n_flags & IWX_RATE_LEGACY_RATE_MSK) as usize;
        let rs: &[u8] = if rate_n_flags & IWX_RATE_MCS_LEGACY_OFDM_MSK != 0 {
            &RATESET_11A
        } else {
            &RATESET_11B
        };
        rs.get(ridx).copied()
    } else {
        if rate_n_flags & (IWX_RATE_MCS_VHT_MSK_V1 | IWX_RATE_MCS_HT_MSK_V1) != 0 {
            return None;
        }
        let plcp = rate_n_flags & IWX_RATE_LEGACY_RATE_MSK_V1;
        IWX_RATES
            .iter()
            .find(|&&(_, p)| p == plcp)
            .map(|&(rate, _)| rate)
    }
}

/// iwx_mld_set_sta_key_cmd: a CCMP key for the access point's station, or its removal. The
/// reference takes this command whenever the firmware announces IWX_SEC_KEY_CMD at all, as
/// iwlwifi-cc-a0-77.ucode does (version 1).
pub fn sec_key_cmd(key_id: u8, key: &[u8; 16], group: bool, remove: bool) -> SecKeyCmd {
    let mut flags = IWX_SEC_KEY_FLAG_CIPHER_CCMP;
    if group {
        flags |= IWX_SEC_KEY_FLAG_MCAST_KEY;
    }
    let mut cmd: SecKeyCmd = zeroed();
    cmd.sta_mask = 1 << IWX_STATION_ID;
    cmd.key_id = u32::from(key_id);
    cmd.key_flags = flags;
    // The transmit packet number starts at zero.
    cmd.tx_seq = 0;
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(key);
    cmd.key = bytes;
    cmd.action = if remove {
        IWX_FW_CTXT_ACTION_REMOVE
    } else {
        IWX_FW_CTXT_ACTION_ADD
    };
    cmd
}

// ---- Transmitting a frame ----

/// What iwx_tx_fill_cmd decides for a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TxParams {
    /// IWX_TX_FLAGS_*.
    pub flags: u32,
    pub rate_n_flags: u32,
}

/// iwx_fw_rateidx_ofdm and iwx_fw_rateidx_cck.
fn fw_rateidx(rateset: &[u8], rval: u8) -> u32 {
    rateset.iter().position(|&r| r == rval).unwrap_or(0) as u32
}

/// iwx_tx_fill_cmd for a node without HT, and the encryption flag of iwx_tx: frames that are
/// not data, and group-addressed ones, go at the network's lowest basic rate; for the others
/// the firmware chooses. `handshake` is "the pairwise key is being negotiated".
pub fn tx_params(frame: &[u8], node: &Node, rate_n_flags_version: u8, handshake: bool) -> TxParams {
    let fc0 = frame.first().copied().unwrap_or(0);
    let fc1 = frame.get(1).copied().unwrap_or(0);
    let multicast = frame.get(4).is_some_and(|b| b & 1 != 0);
    let mut flags = 0;
    let mut rate_n_flags = 0;

    if multicast || fc0 & FC0_TYPE_MASK != FC0_TYPE_DATA {
        flags |= IWX_TX_FLAGS_CMD_RATE;
        // A basic rate the table does not have falls back on the band's slowest.
        let mut ridx = rval2ridx(min_basic_rate(&node.rates, node.is_2ghz));
        if ridx >= IWX_RATES.len() {
            ridx = if node.is_2ghz { 0 } else { RIDX_OFDM };
        }
        let (rate, plcp) = IWX_RATES[ridx];
        // Forcing a CCK or OFDM rate matters for management frames: association only
        // succeeds if this is right.
        rate_n_flags = IWX_RATE_MCS_ANT_A_MSK;
        if rate_n_flags_version >= 2 {
            if ridx < RIDX_OFDM {
                rate_n_flags |= IWX_RATE_MCS_CCK_MSK
                    | (fw_rateidx(&RATESET_11B, rate) & IWX_RATE_LEGACY_RATE_MSK);
            } else {
                rate_n_flags |= IWX_RATE_MCS_LEGACY_OFDM_MSK
                    | (fw_rateidx(&RATESET_11A, rate) & IWX_RATE_LEGACY_RATE_MSK);
            }
        } else {
            if ridx < RIDX_OFDM {
                rate_n_flags |= IWX_RATE_MCS_CCK_MSK_V1;
            }
            rate_n_flags |= plcp;
        }
    }

    if handshake {
        flags |= IWX_TX_FLAGS_HIGH_PRI;
    }
    // A frame with the Protected bit gets its CCMP header and its packet number from the
    // card; any other is sent as it is.
    if fc1 & FC1_PROTECTED == 0 {
        flags |= IWX_TX_FLAGS_ENCRYPT_DIS;
    }
    TxParams {
        flags,
        rate_n_flags,
    }
}

/// The part of iwx_tx that fills memory: the command that precedes a frame (its header, the
/// transmit command, the frame's own header, padding), which the card reads in two pieces, and
/// how much of the frame is left for a third. `hdrlen` is the length of the frame's 802.11 header.
pub fn tx_device_cmd(qid: u8, idx: u8, frame: &[u8], hdrlen: usize, params: TxParams) -> Vec<u8> {
    let mut offload_assist = (((hdrlen / 2) as u32 & IWX_TX_CMD_OFFLD_MH_MASK) << 8) as u16;
    // The first segment's length must be a multiple of 4.
    let pad = if hdrlen & 3 != 0 {
        offload_assist |= IWX_TX_CMD_OFFLD_PAD as u16;
        4 - (hdrlen & 3)
    } else {
        0
    };
    let hdr = CmdHeader {
        code: IWX_TX_CMD as u8,
        flags: 0,
        idx,
        qid,
    };
    let tx = TxCmdGen2 {
        len: frame.len() as u16,
        offload_assist,
        flags: params.flags,
        pn_low: 0,
        pn_high: 0,
        aux_info: 0,
        rate_n_flags: params.rate_n_flags,
    };
    let mut cmd =
        Vec::with_capacity(size_of::<CmdHeader>() + size_of::<TxCmdGen2>() + hdrlen + pad);
    cmd.extend_from_slice(bytes_of(&hdr));
    cmd.extend_from_slice(bytes_of(&tx));
    cmd.extend_from_slice(&frame[..hdrlen]);
    cmd.resize(cmd.len() + pad, 0);
    cmd
}

/// iwx_tx_update_byte_tbl, before the AX210: what the card's scheduler reads about a queued
/// frame, its length in words and how much of the descriptor is in use.
pub fn byte_count_entry(byte_cnt: u16, num_tbs: u16) -> u16 {
    // offsetof(struct iwx_tfh_tfd, tbs) and sizeof(struct iwx_tfh_tb).
    let filled_tfd_size = 2 + u32::from(num_tbs) * 10;
    let num_fetch_chunks = (filled_tfd_size.div_ceil(64) - 1) as u16;
    byte_cnt.div_ceil(4) | (num_fetch_chunks << 12)
}

/// What iwx_rx_tx_cmd reads of the firmware's word on a transmitted frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TxDone {
    /// IWX_TX_STATUS_*.
    pub status: u32,
    pub failed: bool,
    /// Up to which place of the ring (not including it) frames are done with.
    pub ssn: u32,
    pub initial_rate: u32,
    pub failure_frame: u8,
}

/// iwx_rx_tx_cmd's reading of a frame's fate. `None` for an aggregate or a truncated packet.
pub fn parse_tx_resp(data: &[u8]) -> Option<TxDone> {
    let resp: TxResp = read(data)?;
    if resp.frame_count != 1 {
        return None;
    }
    // The word after the one status is the ring index up to which frames can be freed.
    let ssn = data.get(size_of::<TxResp>()..size_of::<TxResp>() + 4)?;
    let status = u32::from(resp.status) & IWX_TX_STATUS_MSK;
    Some(TxDone {
        status,
        failed: status != IWX_TX_STATUS_SUCCESS && status != IWX_TX_STATUS_DIRECT_DONE,
        ssn: u32::from_le_bytes(ssn.try_into().ok()?),
        initial_rate: resp.initial_rate,
        failure_frame: resp.failure_frame,
    })
}

// ---- Receiving: what the reference checks before a frame goes up ----

/// iwx_detect_duplicate: the last sequence number seen, by traffic identifier (the last place
/// is for frames without one).
#[derive(Debug, Clone, Default)]
pub struct DupData {
    last_seq: [Option<u16>; IWX_MAX_TID_COUNT as usize + 1],
    last_sub_frame: [u8; IWX_MAX_TID_COUNT as usize + 1],
}

impl DupData {
    /// Whether this unicast frame is a retransmission of the one before it. `tid` is the
    /// frame's traffic identifier if it has one, `subframe_idx` its place in an A-MSDU.
    pub fn is_duplicate(
        &mut self,
        retry: bool,
        seq: u16,
        tid: Option<u8>,
        subframe_idx: u8,
    ) -> bool {
        let tid =
            usize::from(tid.unwrap_or(IWX_MAX_TID_COUNT as u8)).min(IWX_MAX_TID_COUNT as usize);
        if retry && self.last_seq[tid] == Some(seq) && self.last_sub_frame[tid] >= subframe_idx {
            return true;
        }
        self.last_seq[tid] = Some(seq);
        self.last_sub_frame[tid] = subframe_idx;
        false
    }
}

/// The receive side of a CCMP key: the last packet number accepted, by traffic identifier
/// (k_rsc), as iwx_ccmp_decap and ieee80211_input_hwdecrypt use it.
#[derive(Debug, Clone)]
pub struct ReplayWindow {
    rsc: [u64; 16],
}

impl ReplayWindow {
    /// A key whose every counter starts at `rsc` (zero for a pairwise key, what the access
    /// point said for a group key).
    pub fn new(rsc: u64) -> ReplayWindow {
        ReplayWindow { rsc: [rsc; 16] }
    }

    /// Accepts a frame's packet number if it is new, and remembers it. (The reference lets the
    /// later subframes of an A-MSDU repeat a number; this driver agrees on no A-MSDUs and takes
    /// none.)
    pub fn accept(&mut self, tid: Option<u8>, pn: u64) -> bool {
        let last = &mut self.rsc[usize::from(tid.unwrap_or(0) & 0x0f)];
        if pn <= *last {
            return false;
        }
        *last = pn;
        true
    }
}

/// iwx_rx_hwdecrypt's two checks on the card's status word for a frame that should have been
/// decrypted with CCMP: that it was CCMP, and that decryption and the integrity check passed.
pub fn ccmp_decrypted_ok(rx_pkt_status: u32) -> bool {
    let done = IWX_RX_MPDU_RES_STATUS_DEC_DONE | IWX_RX_MPDU_RES_STATUS_MIC_OK;
    rx_pkt_status & IWX_RX_MPDU_RES_STATUS_SEC_ENC_MSK == IWX_RX_MPDU_RES_STATUS_SEC_CCM_ENC
        && rx_pkt_status & done == done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn layouts_are_the_references() {
        assert_eq!(size_of::<FwChannelInfo>(), 8);
        assert_eq!(size_of::<PhyContextCmdUhb>(), 32);
        assert_eq!(offset_of!(PhyContextCmdUhb, ci), 8);
        assert_eq!(offset_of!(PhyContextCmdUhb, lmac_id), 16);
        assert_eq!(offset_of!(PhyContextCmdUhb, rxchain_info), 20);
        assert_eq!(size_of::<RlcConfigCmd>(), 32);
        assert_eq!(offset_of!(RlcConfigCmd, chain_a_sad_mode), 12);
        assert_eq!(offset_of!(RlcConfigCmd, flags), 28);
        assert_eq!(size_of::<AcQos>(), 8);
        assert_eq!(size_of::<MacDataSta>(), 44);
        assert_eq!(offset_of!(MacDataSta, dtim_tsf), 8);
        assert_eq!(offset_of!(MacDataSta, assoc_beacon_arrive_time), 40);
        assert_eq!(size_of::<MacCtxCmd>(), 148);
        assert_eq!(offset_of!(MacCtxCmd, node_addr), 16);
        assert_eq!(offset_of!(MacCtxCmd, bssid_addr), 24);
        assert_eq!(offset_of!(MacCtxCmd, cck_rates), 32);
        assert_eq!(offset_of!(MacCtxCmd, filter_flags), 52);
        assert_eq!(offset_of!(MacCtxCmd, qos_flags), 56);
        assert_eq!(offset_of!(MacCtxCmd, ac), 60);
        assert_eq!(offset_of!(MacCtxCmd, sta), 100);
        assert_eq!(size_of::<BindingCmd>(), 28);
        assert_eq!(size_of::<AddStaCmd>(), 48);
        assert_eq!(offset_of!(AddStaCmd, addr), 8);
        assert_eq!(offset_of!(AddStaCmd, sta_id), 16);
        assert_eq!(offset_of!(AddStaCmd, station_flags), 20);
        assert_eq!(offset_of!(AddStaCmd, station_type), 35);
        assert_eq!(offset_of!(AddStaCmd, tfd_queue_msk), 40);
        assert_eq!(size_of::<RmStaCmd>(), 4);
        assert_eq!(size_of::<ScdQueueCfgAdd>(), 36);
        assert_eq!(offset_of!(ScdQueueCfgAdd, cb_size), 16);
        assert_eq!(offset_of!(ScdQueueCfgAdd, bc_dram_addr), 20);
        assert_eq!(offset_of!(ScdQueueCfgAdd, tfdq_dram_addr), 28);
        assert_eq!(size_of::<ScdQueueCfgRemove>(), 36);
        assert_eq!(size_of::<TxQueueCfgRsp>(), 8);
        assert_eq!(size_of::<SessionProtCmd>(), 24);
        assert_eq!(size_of::<SessionProtNotif>(), 16);
        assert_eq!(size_of::<TxCmdGen2>(), 20);
        assert_eq!(offset_of!(TxCmdGen2, rate_n_flags), 16);
        assert_eq!(size_of::<TxResp>(), 44);
        assert_eq!(offset_of!(TxResp, initial_rate), 4);
        assert_eq!(offset_of!(TxResp, tx_queue), 36);
        assert_eq!(offset_of!(TxResp, status), 40);
        assert_eq!(size_of::<TxPathFlushCmd>(), 8);
        assert_eq!(size_of::<FlushQueueInfo>(), 8);
        assert_eq!(size_of::<TxPathFlushCmdRsp>(), 132);
        assert_eq!(size_of::<StatisticsCmd>(), 4);
        assert_eq!(size_of::<SfCfgCmd>(), 92);
        assert_eq!(offset_of!(SfCfgCmd, full_on_timeouts), 52);
        assert_eq!(size_of::<McastFilterCmd>(), 12);
        assert_eq!(size_of::<MacPowerCmd>(), 40);
        assert_eq!(offset_of!(MacPowerCmd, keep_alive_seconds), 6);
        assert_eq!(size_of::<TlcConfigCmdV4>(), 28);
        assert_eq!(offset_of!(TlcConfigCmdV4, non_ht_rates), 10);
        assert_eq!(offset_of!(TlcConfigCmdV4, ht_rates), 12);
        assert_eq!(offset_of!(TlcConfigCmdV4, max_mpdu_len), 24);
        assert_eq!(size_of::<TlcUpdateNotif>(), 20);
        assert_eq!(size_of::<SecKeyCmd>(), 80);
        assert_eq!(offset_of!(SecKeyCmd, key), 16);
        assert_eq!(offset_of!(SecKeyCmd, rx_seq), 64);
        assert_eq!(offset_of!(SecKeyCmd, tx_seq), 72);
        assert_eq!(size_of::<MissedBeaconsNotif>(), 20);
    }

    fn node_2ghz() -> Node {
        Node {
            myaddr: [0x00, 0x11, 0x22, 0x33, 0x44, 0x55],
            bssid: [0x02, 0, 0, 0, 0, 0x09],
            channel: 6,
            is_2ghz: true,
            // 1, 2, 5.5 and 11 Mb/s basic; the OFDM rates not.
            rates: vec![0x82, 0x84, 0x8b, 0x96, 12, 18, 24, 36, 48, 72, 96, 108],
            short_preamble: true,
            short_slot: true,
            erp_protection: false,
            beacon_interval: 100,
            dtim_count: 1,
            dtim_period: 3,
            beacon_tsf: 0x1_0000_0000,
            beacon_rstamp: 5000,
            aid: 0,
        }
    }

    fn node_5ghz() -> Node {
        Node {
            channel: 36,
            is_2ghz: false,
            rates: vec![0x8c, 18, 0x98, 36, 0xb0, 72, 96, 108],
            ..node_2ghz()
        }
    }

    #[test]
    fn rates() {
        // An access point that also lists a membership selector and a rate twice.
        let ap = [
            0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24, 0x30, 0x48, 0x60, 0x6c, 0xff, 0x82,
        ];
        assert_eq!(
            negotiate_rates(&ap, true),
            [0x82, 0x84, 0x8b, 0x96, 12, 18, 24, 36, 48, 72, 96, 108]
        );
        // On 5 GHz the CCK rates are not ours.
        assert_eq!(
            negotiate_rates(&ap, false),
            [12, 18, 24, 36, 48, 72, 96, 108]
        );
        assert_eq!(
            own_rates(&[0x82, 0x84, 12], true),
            [0x82, 0x84, 11, 22, 12, 18, 24, 36, 48, 72, 96, 108]
        );
        assert_eq!(
            own_rates(&[0x8c, 18], false),
            [0x8c, 18, 24, 36, 48, 72, 96, 108]
        );

        assert_eq!(min_basic_rate(&node_2ghz().rates, true), 2);
        assert_eq!(min_basic_rate(&node_5ghz().rates, false), 12);
        assert_eq!(min_basic_rate(&[12, 18], true), 2);
        assert_eq!(min_basic_rate(&[12, 18], false), 12);
        assert_eq!(min_basic_rate(&[0x8b, 0x96], true), 11);

        // All four CCK rates basic: all four acknowledge; OFDM gets its mandatory 6 Mb/s.
        assert_eq!(ack_rates(&node_2ghz().rates, true), (0b1111, 0b1));
        // 6, 12 and 24 Mb/s basic on 5 GHz: indices 0, 2 and 5 from the first OFDM rate.
        assert_eq!(ack_rates(&node_5ghz().rates, false), (0b1, 0b100101));
        // Only 11 Mb/s basic: the slower CCK rates are mandatory below it.
        assert_eq!(ack_rates(&[0x96, 12], true), (0b1111, 0b1));
        // Only 54 Mb/s basic: 24, 12 and 6 are added below it.
        assert_eq!(ack_rates(&[0xec], false).1, 1 << 11 | 1 << 5 | 1 << 2 | 1);
    }

    #[test]
    fn phy_and_binding() {
        let cmd = phy_ctxt_cmd(&node_2ghz(), IWX_FW_CTXT_ACTION_ADD, false, true, 3);
        let bytes = bytes_of(&cmd);
        assert_eq!(&bytes[..8], &[0, 0, 0, 0, 1, 0, 0, 0]);
        // Channel 6, the 2.4 GHz band, 20 MHz.
        assert_eq!(&bytes[8..16], &[6, 0, 0, 0, 1, 0, 0, 0]);
        assert!(bytes[16..].iter().all(|&b| b == 0));

        // Without the separate receive-chain command the chains go here: both antennas valid,
        // one in use.
        let cmd = phy_ctxt_cmd(&node_5ghz(), IWX_FW_CTXT_ACTION_MODIFY, true, false, 3);
        assert_eq!({ cmd.lmac_id }, 1);
        assert_eq!({ cmd.ci.channel }, 36);
        assert_eq!(cmd.ci.band, 0);
        assert_eq!({ cmd.rxchain_info }, 3 << 1 | 1 << 10 | 1 << 12);
        assert_eq!({ phy_ctxt_cmd(&node_5ghz(), 1, false, true, 3).lmac_id }, 0);

        let rlc = rlc_config_cmd(3);
        assert_eq!({ rlc.rx_chain_info }, 3 << 1 | 1 << 10 | 1 << 12);
        assert!(bytes_of(&rlc)[8..].iter().all(|&b| b == 0));

        let cmd = binding_cmd(&node_2ghz(), IWX_FW_CTXT_ACTION_ADD, false);
        let bytes = bytes_of(&cmd);
        assert_eq!(&bytes[4..8], &[1, 0, 0, 0]);
        assert_eq!(
            &bytes[8..20],
            &[0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]
        );
        assert!(bytes[20..].iter().all(|&b| b == 0));
    }

    #[test]
    fn mac_context() {
        let node = node_2ghz();
        let cmd = mac_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_ADD, false);
        assert_eq!({ cmd.mac_type }, 5);
        assert_eq!(cmd.node_addr, node.myaddr);
        assert_eq!(cmd.bssid_addr, node.bssid);
        assert_eq!(({ cmd.cck_rates }, { cmd.ofdm_rates }), (0xf, 1));
        assert_eq!(
            ({ cmd.cck_short_preamble }, { cmd.short_slot }),
            (1 << 5, 1 << 4)
        );
        assert_eq!({ cmd.protection_flags }, 0);
        assert_eq!({ cmd.qos_flags }, 0);
        // Not associated: beacons pass.
        assert_eq!({ cmd.filter_flags }, 1 << 2 | 1 << 6);
        // The four access categories in the firmware's FIFO order: background, best effort,
        // video, voice, from the second place on.
        let ac = cmd.ac;
        assert_eq!(bytes_of(&ac[0]), &[0; 8]);
        assert_eq!(bytes_of(&ac[1]), &[15, 0, 0xff, 3, 7, 1 << 1, 0, 0]);
        assert_eq!(bytes_of(&ac[2]), &[15, 0, 0xff, 3, 3, 1 << 2, 0, 0]);
        assert_eq!(bytes_of(&ac[3]), &[7, 0, 15, 0, 2, 1 << 3, 0xc0, 0x0b]);
        assert_eq!(bytes_of(&ac[4]), &[3, 0, 7, 0, 2, 1 << 4, 0xe0, 0x05]);
        let sta = cmd.sta;
        assert_eq!(
            ({ sta.is_assoc }, { sta.dtim_time }, { sta.dtim_tsf }),
            (0, 0, 0)
        );
        assert_eq!(
            ({ sta.bi }, { sta.dtim_interval }, { sta.listen_interval }),
            (100, 300, 10)
        );

        // Associated, with the DTIM period known: the next DTIM is one beacon interval after
        // the beacon that was heard, and beacons are no longer asked for.
        let node = Node { aid: 5, ..node };
        let cmd = mac_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_MODIFY, true);
        assert_eq!({ cmd.filter_flags }, 1 << 2);
        let sta = cmd.sta;
        assert_eq!(
            ({ sta.is_assoc }, { sta.assoc_id }, {
                sta.assoc_beacon_arrive_time
            }),
            (1, 5, 5000)
        );
        assert_eq!({ sta.dtim_time }, 5000 + 102_400);
        assert_eq!({ sta.dtim_tsf }, 0x1_0000_0000 + 102_400);

        // Associated but with no beacon heard yet: beacons still pass.
        let cmd = mac_ctxt_cmd(
            &Node {
                dtim_period: 0,
                ..node.clone()
            },
            IWX_FW_CTXT_ACTION_MODIFY,
            true,
        );
        assert_eq!({ cmd.filter_flags }, 1 << 2 | 1 << 6);

        let cmd = mac_ctxt_cmd(
            &Node {
                erp_protection: true,
                ..node.clone()
            },
            IWX_FW_CTXT_ACTION_MODIFY,
            true,
        );
        assert_eq!({ cmd.protection_flags }, 1 << 3);

        // A removal is the identifier and the action, nothing else.
        let cmd = mac_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_REMOVE, false);
        assert_eq!(&bytes_of(&cmd)[..8], &[0, 0, 0, 0, 3, 0, 0, 0]);
        assert!(bytes_of(&cmd)[8..].iter().all(|&b| b == 0));
    }

    #[test]
    fn station_and_queue() {
        let node = node_2ghz();
        let cmd = add_sta_cmd(&node, false);
        assert_eq!(cmd.addr, node.bssid);
        assert_eq!((cmd.add_modify, cmd.sta_id, cmd.station_type), (0, 0, 0));
        assert_eq!(
            ({ cmd.station_flags }, { cmd.station_flags_msk }),
            (0, 3 << 26 | 3 << 28)
        );
        let cmd = add_sta_cmd(&node, true);
        assert_eq!((cmd.add_modify, cmd.addr), (1, [0; 6]));

        let cmd = drain_sta_cmd(true);
        assert_eq!(
            (cmd.add_modify, { cmd.station_flags }, {
                cmd.station_flags_msk
            }),
            (1, 1 << 12, 1 << 12)
        );
        assert_eq!({ drain_sta_cmd(false).station_flags }, 0);

        let cmd = scd_queue_add(15, 256, 0x1_2345_6000, 0x7_0000_1000);
        let bytes = bytes_of(&cmd);
        assert_eq!(&bytes[..12], &[0, 0, 0, 0, 1, 0, 0, 0, 15, 0, 0, 0]);
        assert_eq!(&bytes[12..20], &[0, 0, 0, 0, 5, 0, 0, 0]);
        assert_eq!(&bytes[20..28], &0x1_2345_6000u64.to_le_bytes());
        assert_eq!(&bytes[28..36], &0x7_0000_1000u64.to_le_bytes());

        let cmd = scd_queue_remove(15);
        let bytes = bytes_of(&cmd);
        assert_eq!(&bytes[..12], &[1, 0, 0, 0, 1, 0, 0, 0, 15, 0, 0, 0]);
        assert!(bytes[12..].iter().all(|&b| b == 0));

        let cmd = session_prot_cmd(IWX_FW_CTXT_ACTION_ADD, 900);
        assert_eq!(
            bytes_of(&cmd),
            [
                &[0u8; 4][..],
                &[1, 0, 0, 0],
                &[0; 4],
                &[0x84, 3, 0, 0],
                &[0; 8]
            ]
            .concat()
        );
    }

    #[test]
    fn smaller_commands() {
        let cmd = sf_cfg_cmd(IWX_SF_FULL_ON);
        assert_eq!({ cmd.state }, 1);
        assert_eq!({ cmd.watermark }, [4096, 4096]);
        assert_eq!({ cmd.long_delay_timeouts }, [[1_000_000; 2]; 5]);
        assert_eq!(
            { cmd.full_on_timeouts },
            [
                [2016, 320],
                [2016, 320],
                [10016, 2016],
                [2016, 320],
                [2016, 320]
            ]
        );
        let cmd = sf_cfg_cmd(IWX_SF_INIT_OFF);
        assert_eq!({ cmd.state }, 3);
        assert_eq!({ cmd.watermark }, [4096, 8192]);
        assert_eq!({ cmd.full_on_timeouts }, [[400, 160]; 5]);

        let cmd = mcast_filter_cmd(&[2, 0, 0, 0, 0, 9]);
        assert_eq!(bytes_of(&cmd), &[1, 0, 0, 1, 2, 0, 0, 0, 0, 9, 0, 0]);

        // Three DTIM periods of 300 ms are under the 25 s minimum.
        let cmd = mac_power_cmd(&node_2ghz());
        assert_eq!(({ cmd.flags }, { cmd.keep_alive_seconds }), (0, 25));
        assert!(bytes_of(&cmd)[8..].iter().all(|&b| b == 0));
        let slow = Node {
            beacon_interval: 1000,
            dtim_period: 10,
            ..node_2ghz()
        };
        assert_eq!({ mac_power_cmd(&slow).keep_alive_seconds }, 30);

        let cmd = tlc_config_cmd(&node_2ghz()).unwrap();
        assert_eq!({ cmd.non_ht_rates }, 0x0fff);
        assert_eq!(
            (cmd.mode, cmd.max_ch_width, cmd.chains, cmd.sta_id),
            (0, 0, 1, 0)
        );
        assert_eq!({ cmd.max_mpdu_len }, 2312);
        assert_eq!({ cmd.ht_rates }, [[0; 3]; 2]);
        // On 5 GHz the eight OFDM rates are the upper eight of 802.11g's twelve.
        assert_eq!(
            { tlc_config_cmd(&node_5ghz()).unwrap().non_ht_rates },
            0x0ff0
        );
        assert!(tlc_config_cmd(&Node {
            rates: vec![3],
            ..node_2ghz()
        })
        .is_none());

        let key = [7u8; 16];
        let cmd = sec_key_cmd(0, &key, false, false);
        assert_eq!(
            ({ cmd.action }, { cmd.sta_mask }, { cmd.key_id }, {
                cmd.key_flags
            }),
            (1, 1, 0, 2)
        );
        assert_eq!((&cmd.key[..16], &cmd.key[16..]), (&key[..], &[0u8; 16][..]));
        assert_eq!(({ cmd.rx_seq }, { cmd.tx_seq }), (0, 0));
        let cmd = sec_key_cmd(2, &key, true, false);
        assert_eq!(({ cmd.key_id }, { cmd.key_flags }), (2, 2 | 0x40));
        assert_eq!({ sec_key_cmd(2, &key, true, true).action }, 3);
    }

    #[test]
    fn rate_notifications() {
        let mut notif: TlcUpdateNotif = zeroed();
        notif.flags = IWX_TLC_NOTIF_FLAG_RATE;
        // Version 2 of the rate word: OFDM, the sixth rate of 802.11a (36 Mb/s).
        notif.rate = IWX_RATE_MCS_LEGACY_OFDM_MSK | 5;
        assert_eq!(tlc_rate(&notif, true), Some(72));
        // CCK, the third rate (5.5 Mb/s).
        notif.rate = 2;
        assert_eq!(tlc_rate(&notif, true), Some(11));
        notif.rate = IWX_RATE_MCS_HT_MSK | 3;
        assert_eq!(tlc_rate(&notif, true), None);
        // The older rate word carries the PLCP value: 13 is 6 Mb/s.
        notif.rate = 13;
        assert_eq!(tlc_rate(&notif, false), Some(12));
        notif.flags = 0;
        assert_eq!(tlc_rate(&notif, false), None);
    }

    fn mgmt_frame(addr1: [u8; 6]) -> Vec<u8> {
        let mut frame = vec![0xb0, 0, 0, 0];
        frame.extend_from_slice(&addr1);
        frame.extend_from_slice(&[0; 14]);
        frame.extend_from_slice(&[0, 0, 1, 0, 0, 0]);
        frame
    }

    #[test]
    fn transmit_parameters() {
        let ap = [2, 0, 0, 0, 0, 9];
        // A management frame on 2.4 GHz: 1 Mb/s (CCK, first rate), antenna A, not encrypted.
        let p = tx_params(&mgmt_frame(ap), &node_2ghz(), 2, false);
        assert_eq!(p.flags, IWX_TX_FLAGS_CMD_RATE | IWX_TX_FLAGS_ENCRYPT_DIS);
        assert_eq!(p.rate_n_flags, 1 << 14);
        // On 5 GHz: 6 Mb/s (OFDM, first rate).
        let p = tx_params(&mgmt_frame(ap), &node_5ghz(), 2, false);
        assert_eq!(p.rate_n_flags, 1 << 14 | 1 << 8);
        // The older rate word: the CCK bit and the PLCP value.
        let p = tx_params(&mgmt_frame(ap), &node_2ghz(), 1, false);
        assert_eq!(p.rate_n_flags, 1 << 14 | IWX_RATE_MCS_CCK_MSK_V1 | 10);
        assert_eq!(
            tx_params(&mgmt_frame(ap), &node_5ghz(), 1, false).rate_n_flags,
            1 << 14 | 13
        );

        // A data frame to the access point: the firmware chooses the rate.
        let mut data = vec![0x08, 0x01, 0, 0];
        data.extend_from_slice(&ap);
        data.extend_from_slice(&[0; 20]);
        let p = tx_params(&data, &node_2ghz(), 2, false);
        assert_eq!((p.flags, p.rate_n_flags), (IWX_TX_FLAGS_ENCRYPT_DIS, 0));
        // During the handshake it is hurried.
        assert_eq!(
            tx_params(&data, &node_2ghz(), 2, true).flags,
            IWX_TX_FLAGS_ENCRYPT_DIS | IWX_TX_FLAGS_HIGH_PRI
        );
        // With the Protected bit the card encrypts.
        data[1] |= 0x40;
        assert_eq!(tx_params(&data, &node_2ghz(), 2, false).flags, 0);
        // A group-addressed data frame goes at the basic rate.
        data[4] = 0xff;
        let p = tx_params(&data, &node_2ghz(), 2, false);
        assert_eq!((p.flags, p.rate_n_flags), (IWX_TX_FLAGS_CMD_RATE, 1 << 14));
    }

    #[test]
    fn transmit_command() {
        let frame = mgmt_frame([2, 0, 0, 0, 0, 9]);
        let params = TxParams {
            flags: 3,
            rate_n_flags: 1 << 14,
        };
        let cmd = tx_device_cmd(1, 7, &frame, 24, params);
        // The command's header: the transmit command, place 7 of queue 1.
        assert_eq!(&cmd[..4], &[0x1c, 0, 7, 1]);
        // Length 30; the header is 12 words of 16 bits and needs no padding.
        assert_eq!(&cmd[4..8], &[30, 0, 0, 12]);
        assert_eq!(&cmd[8..12], &[3, 0, 0, 0]);
        assert!(cmd[12..20].iter().all(|&b| b == 0));
        assert_eq!(&cmd[20..24], &[0, 0x40, 0, 0]);
        assert_eq!(&cmd[24..], &frame[..24]);
        assert_eq!(cmd.len(), 4 + 20 + 24);

        // A QoS header of 26 bytes is padded to 28, and the card is told so.
        let mut qos = vec![0x88, 0x01];
        qos.extend_from_slice(&[0; 24]);
        qos.extend_from_slice(&[1, 2, 3]);
        let cmd = tx_device_cmd(1, 0, &qos, 26, params);
        assert_eq!(&cmd[4..8], &[29, 0, 0, 13 | 0x20]);
        assert_eq!(cmd.len(), 4 + 20 + 26 + 2);

        // Three pieces of memory use 32 bytes of the descriptor: one chunk. 30 bytes are 8 words.
        assert_eq!(byte_count_entry(30, 3), 8);
        assert_eq!(byte_count_entry(1500, 3), 375);
        // Seven pieces need a second chunk.
        assert_eq!(byte_count_entry(4, 7), 1 | 1 << 12);
        assert_eq!(byte_count_entry(0, 0), 0);
    }

    #[test]
    fn transmit_response() {
        let mut resp: TxResp = zeroed();
        resp.frame_count = 1;
        resp.status = 0x0201;
        resp.initial_rate = 0x4100;
        let mut data = bytes_of(&resp).to_vec();
        assert_eq!(parse_tx_resp(&data), None);
        data.extend_from_slice(&42u32.to_le_bytes());
        let done = parse_tx_resp(&data).unwrap();
        assert_eq!(
            (done.status, done.failed, done.ssn, done.initial_rate),
            (1, false, 42, 0x4100)
        );

        resp.status = 0x83;
        resp.failure_frame = 15;
        let mut data = bytes_of(&resp).to_vec();
        data.extend_from_slice(&43u32.to_le_bytes());
        let done = parse_tx_resp(&data).unwrap();
        assert_eq!(
            (done.status, done.failed, done.failure_frame),
            (0x83, true, 15)
        );

        resp.frame_count = 2;
        let mut data = bytes_of(&resp).to_vec();
        data.extend_from_slice(&[0; 8]);
        assert_eq!(parse_tx_resp(&data), None);
    }

    #[test]
    fn what_an_access_point_says_does_not_overflow() {
        // The largest values the fields of a beacon hold.
        let node = Node {
            aid: 2007,
            beacon_interval: u16::MAX,
            dtim_count: u8::MAX,
            dtim_period: u8::MAX,
            beacon_tsf: u64::MAX,
            beacon_rstamp: u32::MAX,
            ..node_2ghz()
        };
        let cmd = mac_ctxt_cmd(&node, IWX_FW_CTXT_ACTION_MODIFY, true);
        let sta = cmd.sta;
        let dtim_off = 255u64 * 65535 * 1024;
        assert!(dtim_off > u64::from(u32::MAX));
        assert_eq!({ sta.dtim_tsf }, u64::MAX.wrapping_add(dtim_off));
        assert_eq!({ sta.dtim_time }, u32::MAX.wrapping_add(dtim_off as u32));
        assert_eq!({ sta.bi }, 65535);
        assert_eq!({ sta.dtim_interval }, 65535 * 255);
        assert_eq!({ sta.assoc_id }, 2007);

        assert!(!valid_aid(0));
        assert!(valid_aid(1));
        assert!(valid_aid(2007));
        assert!(!valid_aid(2008));
        assert!(!valid_aid(0x3fff));
    }

    #[test]
    fn duplicates_and_replays() {
        let mut dup = DupData::default();
        assert!(!dup.is_duplicate(false, 10, None, 0));
        // The same number again without the retry bit is not held to be a duplicate.
        assert!(!dup.is_duplicate(false, 10, None, 0));
        assert!(dup.is_duplicate(true, 10, None, 0));
        assert!(!dup.is_duplicate(true, 11, None, 0));
        // Each traffic identifier counts for itself.
        assert!(!dup.is_duplicate(true, 11, Some(3), 0));
        assert!(dup.is_duplicate(true, 11, Some(3), 0));
        // A later subframe of the same A-MSDU is not a duplicate of the first.
        assert!(!dup.is_duplicate(true, 11, Some(3), 1));
        // A retried first frame is not mistaken for a duplicate of nothing.
        assert!(!DupData::default().is_duplicate(true, 0, None, 0));

        let mut window = ReplayWindow::new(0);
        assert!(!window.accept(None, 0));
        assert!(window.accept(None, 1));
        assert!(!window.accept(None, 1));
        assert!(window.accept(None, 5));
        assert!(!window.accept(None, 4));
        assert!(!window.accept(None, 5));
        // Another traffic identifier has its own counter.
        assert!(window.accept(Some(6), 2));
        // A group key starts where the access point says it is.
        let mut window = ReplayWindow::new(100);
        assert!(!window.accept(None, 100));
        assert!(window.accept(None, 101));
        // The largest number there is does not wrap into an old one.
        assert!(window.accept(None, u64::MAX));
        assert!(!window.accept(None, 0));

        let ccm = IWX_RX_MPDU_RES_STATUS_SEC_CCM_ENC;
        assert!(ccmp_decrypted_ok(
            ccm | IWX_RX_MPDU_RES_STATUS_DEC_DONE | IWX_RX_MPDU_RES_STATUS_MIC_OK
        ));
        assert!(!ccmp_decrypted_ok(ccm | IWX_RX_MPDU_RES_STATUS_DEC_DONE));
        assert!(!ccmp_decrypted_ok(
            IWX_RX_MPDU_RES_STATUS_DEC_DONE | IWX_RX_MPDU_RES_STATUS_MIC_OK
        ));
    }
}
