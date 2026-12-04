//! What the driver and the firmware say to each other: the layouts of commands, responses and
//! notifications, and the code that fills them in or reads them.
//!
//! Every layout is the structure of the same name (without its `iwx_` prefix) in OpenBSD's
//! if_iwxreg.h; the tests hold each to the size and field offsets a C compiler gives the original.
//! Where the reference has several versions of a command, the one here is the one the firmware
//! `iwlwifi-cc-a0-77.ucode` announces, and the name says which. Nothing here touches the card.

use std::mem::size_of;

use crate::reg::*;

// The card and this machine are both little-endian; the layouts are used as they lie in memory.
const _: () = assert!(cfg!(target_endian = "little"));

/// A structure that is plain bytes: no padding, any bit pattern valid.
///
/// # Safety
/// Only for `#[repr(C, packed)]` structures of integers and arrays of them.
pub unsafe trait Pod: Copy + 'static {}

pub fn bytes_of<T: Pod>(value: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts((value as *const T).cast::<u8>(), size_of::<T>()) }
}

/// Reads a structure from the start of `bytes`, if there are enough of them.
pub fn read<T: Pod>(bytes: &[u8]) -> Option<T> {
    if bytes.len() < size_of::<T>() {
        return None;
    }
    Some(unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<T>()) })
}

pub fn zeroed<T: Pod>() -> T {
    unsafe { std::mem::zeroed() }
}

macro_rules! pod {
    ($($(#[$meta:meta])* pub struct $name:ident { $($(#[$fmeta:meta])* pub $field:ident : $ty:ty),* $(,)? })*) => {
        $(
            $(#[$meta])*
            #[repr(C, packed)]
            #[derive(Clone, Copy)]
            pub struct $name { $($(#[$fmeta])* pub $field: $ty),* }
            unsafe impl $crate::api::Pod for $name {}
        )*
    };
}

pub(crate) use pod;

// ---- Command identifiers (if_iwxreg.h: iwx_cmd_opcode and friends, IWX_WIDE_ID) ----

pub const fn wide_id(group: u32, opcode: u32) -> u32 {
    (group << 8) | opcode
}
pub const fn cmd_opcode(id: u32) -> u8 {
    (id & 0xff) as u8
}
pub const fn cmd_groupid(id: u32) -> u8 {
    ((id & 0xff00) >> 8) as u8
}
pub const fn cmd_version(id: u32) -> u8 {
    ((id & 0xff0000) >> 16) as u8
}
pub const fn cmd_id(opcode: u32, group: u32, version: u32) -> u32 {
    opcode + (group << 8) + (version << 16)
}

// ---- Transport layouts ----

pod! {
    /// struct iwx_cmd_header: what starts every packet the firmware sends.
    pub struct CmdHeader {
        pub code: u8,
        /// The command group; IWX_CMD_FAILED_MSK in a response to a failed command.
        pub flags: u8,
        pub idx: u8,
        pub qid: u8,
    }

    /// struct iwx_cmd_header_wide: what starts every command the driver sends.
    pub struct CmdHeaderWide {
        pub opcode: u8,
        pub group_id: u8,
        pub idx: u8,
        pub qid: u8,
        pub length: u16,
        pub reserved: u8,
        pub version: u8,
    }

    /// struct iwx_tfh_tb: one piece of memory of a transmit descriptor.
    pub struct TfhTb {
        pub tb_len: u16,
        pub addr: u64,
    }

    /// struct iwx_tfh_tfd: a transmit descriptor.
    pub struct TfhTfd {
        pub num_tbs: u16,
        pub tbs: [TfhTb; IWX_TFH_NUM_TBS as usize],
        pub pad: u32,
    }

    /// struct iwx_rb_status: where the card says how far it has filled the receive ring.
    pub struct RbStatus {
        pub closed_rb_num: u16,
        pub closed_fr_num: u16,
        pub finished_rb_num: u16,
        pub finished_fr_nam: u16,
        pub unused: u32,
    }

    /// struct iwx_context_info_version.
    pub struct ContextInfoVersion {
        pub mac_id: u16,
        pub version: u16,
        pub size: u16,
        pub reserved: u16,
    }

    /// struct iwx_context_info_control.
    pub struct ContextInfoControl {
        pub control_flags: u32,
        pub reserved: u32,
    }

    /// struct iwx_context_info_rbd_cfg.
    pub struct ContextInfoRbdCfg {
        pub free_rbd_addr: u64,
        pub used_rbd_addr: u64,
        pub status_wr_ptr: u64,
    }

    /// struct iwx_context_info_hcmd_cfg.
    pub struct ContextInfoHcmdCfg {
        pub cmd_queue_addr: u64,
        pub cmd_queue_size: u8,
        pub reserved: [u8; 7],
    }

    /// struct iwx_context_info_dump_cfg, _early_dbg_cfg and _pnvm_cfg: an address and a size.
    pub struct ContextInfoAddrSize {
        pub addr: u64,
        pub size: u32,
        pub reserved: u32,
    }

    /// struct iwx_context_info_dram: where the firmware's sections are in the host's memory.
    pub struct ContextInfoDram {
        pub umac_img: [u64; IWX_MAX_DRAM_ENTRY as usize],
        pub lmac_img: [u64; IWX_MAX_DRAM_ENTRY as usize],
        pub virtual_img: [u64; IWX_MAX_DRAM_ENTRY as usize],
    }

    /// struct iwx_context_info: what the card reads to start its firmware ("gen2" boot).
    pub struct ContextInfo {
        pub version: ContextInfoVersion,
        pub control: ContextInfoControl,
        pub reserved0: u64,
        pub rbd_cfg: ContextInfoRbdCfg,
        pub hcmd_cfg: ContextInfoHcmdCfg,
        pub reserved1: [u32; 4],
        pub dump_cfg: ContextInfoAddrSize,
        pub edbg_cfg: ContextInfoAddrSize,
        pub pnvm_cfg: ContextInfoAddrSize,
        pub reserved2: [u32; 16],
        pub dram: ContextInfoDram,
        pub reserved3: [u32; 16],
    }
}

/// The header of a received packet: struct iwx_rx_packet without its data.
pub const RX_PACKET_HDR_LEN: usize = 8;

// ---- ALIVE (notification version 6, which is also 7) ----

pod! {
    /// struct iwx_lmac_debug_addrs.
    pub struct LmacDebugAddrs {
        pub error_event_table_ptr: u32,
        pub log_event_table_ptr: u32,
        pub cpu_register_ptr: u32,
        pub dbgm_config_ptr: u32,
        pub alive_counter_ptr: u32,
        pub scd_base_ptr: u32,
        pub st_fwrd_addr: u32,
        pub st_fwrd_size: u32,
    }

    /// struct iwx_umac_debug_addrs.
    pub struct UmacDebugAddrs {
        pub error_info_addr: u32,
        pub dbg_print_buff_addr: u32,
    }

    /// struct iwx_lmac_alive.
    pub struct LmacAlive {
        pub ucode_major: u32,
        pub ucode_minor: u32,
        pub ver_subtype: u8,
        pub ver_type: u8,
        pub mac: u8,
        pub opt: u8,
        pub timestamp: u32,
        pub dbg_ptrs: LmacDebugAddrs,
    }

    /// struct iwx_umac_alive.
    pub struct UmacAlive {
        pub umac_major: u32,
        pub umac_minor: u32,
        pub dbg_ptrs: UmacDebugAddrs,
    }

    /// struct iwx_alive_resp_v6 (UCODE_ALIVE_NTFY_API_S_VER_6 / VER_7).
    pub struct AliveRespV6 {
        pub status: u16,
        pub flags: u16,
        pub lmac_data: [LmacAlive; 2],
        pub umac_data: UmacAlive,
        pub sku_id: [u32; 3],
        pub imr_base_addr: u64,
        pub imr_size: u32,
        pub imr_enabled: u32,
    }
}

// ---- Commands of the start-up ----

pod! {
    /// struct iwx_init_extended_cfg_cmd.
    pub struct InitExtendedCfgCmd {
        pub init_flags: u32,
    }

    /// struct iwx_nvm_access_complete_cmd and struct iwx_nvm_get_info: one reserved word.
    pub struct ReservedWordCmd {
        pub reserved: u32,
    }

    /// struct iwx_nvm_get_info_rsp (REGULATORY_NVM_GET_INFO_RSP_API_S_VER_4): general, MAC SKU,
    /// PHY SKU and regulatory parts, one after the other.
    pub struct NvmGetInfoRsp {
        pub flags: u32,
        pub nvm_version: u16,
        pub board_type: u8,
        pub n_hw_addrs: u8,
        pub mac_sku_flags: u32,
        pub tx_chains: u32,
        pub rx_chains: u32,
        pub lar_enabled: u32,
        pub n_channels: u32,
        pub channel_profile: [u32; IWX_NUM_CHANNELS as usize],
    }

    /// struct iwx_tx_ant_cfg_cmd.
    pub struct TxAntCfgCmd {
        pub valid: u32,
    }

    /// struct iwx_bt_coex_cmd (BT_COEX_CMD_API_S_VER_6).
    pub struct BtCoexCmd {
        pub mode: u32,
        pub enabled_modules: u32,
    }

    /// struct iwx_soc_configuration_cmd.
    pub struct SocConfigurationCmd {
        pub flags: u32,
        pub latency: u32,
    }

    /// struct iwx_dqa_enable_cmd.
    pub struct DqaEnableCmd {
        pub cmd_queue: u32,
    }

    /// struct iwx_ltr_config_cmd (LTR_CAPABLE_API_S_VER_2).
    pub struct LtrConfigCmd {
        pub flags: u32,
        pub static_long: u32,
        pub static_short: u32,
        pub ltr_cfg_values: [u32; IWX_LTR_VALID_STATES_NUM as usize],
        pub ltr_short_idle_timeout: u32,
    }

    /// struct iwx_temp_report_ths_cmd.
    pub struct TempReportThsCmd {
        pub num_temps: u32,
        pub thresholds: [u16; IWX_MAX_DTS_TRIPS as usize],
    }

    /// struct iwx_device_power_cmd.
    pub struct DevicePowerCmd {
        pub flags: u16,
        pub reserved: u16,
    }

    /// struct iwx_mcc_update_cmd (LAR_UPDATE_MCC_CMD_API_S_VER_2).
    pub struct MccUpdateCmd {
        pub mcc: u16,
        pub source_id: u8,
        pub reserved: u8,
        pub key: u32,
        pub reserved2: [u32; 5],
    }

    /// struct iwx_mcc_update_resp, the same as _resp_v4 (LAR_UPDATE_MCC_CMD_RESP_S_VER_4),
    /// without the channel words that follow it.
    pub struct MccUpdateResp {
        pub status: u32,
        pub mcc: u16,
        pub cap: u16,
        pub time: u16,
        pub geo_info: u16,
        pub source_id: u8,
        pub reserved: [u8; 3],
        pub n_channels: u32,
    }

    /// struct iwx_scan_config (SCAN_CONFIG_DB_CMD_API_S_5): the "reduced" scan configuration.
    pub struct ScanConfig {
        pub enable_cam_mode: u8,
        pub enable_promiscuous_mode: u8,
        pub bcast_sta_id: u8,
        pub reserved: u8,
        pub tx_chains: u32,
        pub rx_chains: u32,
    }

    /// struct iwx_beacon_filter_cmd (BEACON_FILTER_CONFIG_API_S_VER_4).
    pub struct BeaconFilterCmd {
        pub bf_energy_delta: u32,
        pub bf_roaming_energy_delta: u32,
        pub bf_roaming_state: u32,
        pub bf_temp_threshold: u32,
        pub bf_temp_fast_filter: u32,
        pub bf_temp_slow_filter: u32,
        pub bf_enable_beacon_filter: u32,
        pub bf_debug_flag: u32,
        pub bf_escape_timer: u32,
        pub ba_escape_timer: u32,
        pub ba_enable_beacon_abort: u32,
        pub bf_threshold_absolute_low: [u32; 2],
        pub bf_threshold_absolute_high: [u32; 2],
    }

    /// struct iwx_error_resp: the firmware refusing a command.
    pub struct ErrorResp {
        pub error_type: u32,
        pub cmd_id: u8,
        pub reserved1: u8,
        pub bad_cmd_seq_num: u16,
        pub error_service: u32,
        pub timestamp: u64,
    }

    /// struct iwx_mcc_chub_notif.
    pub struct MccChubNotif {
        pub mcc: u16,
        pub source_id: u8,
        pub reserved1: u8,
    }

    /// struct iwx_ct_kill_notif.
    pub struct CtKillNotif {
        pub temperature: u16,
        pub reserved: u16,
    }
}

// ---- Scan (SCAN_REQUEST_CMD_UMAC_API_S_VER_14) ----

// if_iwx.c, above iwx_scan_umac_dwell_v10.
const SCAN_DWELL_ACTIVE: u8 = 10;
const SCAN_DWELL_PASSIVE: u8 = 110;
const SCAN_ADWELL_MAX_BUDGET_FULL_SCAN: u16 = 300;
const SCAN_ADWELL_DEFAULT_HB_N_APS: u8 = 8;
const SCAN_ADWELL_DEFAULT_LB_N_APS: u8 = 2;
const SCAN_ADWELL_DEFAULT_N_APS_SOCIAL: u8 = 10;
const SCAN_ADWELL_N_APS_GO_FRIENDLY: u8 = 10;
const SCAN_ADWELL_N_APS_SOCIAL_CHS: u8 = 2;

// IEEE 802.11: element identifiers and the frame control field, as far as the driver needs them.
pub const ELEMID_SSID: u8 = 0;
pub const ELEMID_RATES: u8 = 1;
pub const ELEMID_DSPARMS: u8 = 3;
pub const ELEMID_XRATES: u8 = 50;
pub const FC0_TYPE_MASK: u8 = 0x0c;
pub const FC0_TYPE_MGT: u8 = 0x00;
pub const FC0_TYPE_CTL: u8 = 0x04;
pub const FC0_TYPE_DATA: u8 = 0x08;
pub const FC0_SUBTYPE_MASK: u8 = 0xf0;
pub const FC0_SUBTYPE_PROBE_REQ: u8 = 0x40;
const FC0_SUBTYPE_QOS: u8 = 0x80;
const FC0_SUBTYPE_CTS: u8 = 0xc0;
const FC0_SUBTYPE_ACK: u8 = 0xd0;
const FC1_DIR_MASK: u8 = 0x03;
const FC1_DIR_DSTODS: u8 = 0x03;
const FC1_ORDER: u8 = 0x80;
/// sizeof(struct ieee80211_frame): the header of a management frame.
pub const IEEE80211_FRAME_LEN: usize = 24;
const IEEE80211_RATE_SIZE: usize = 8;
const IEEE80211_CCMP_HDRLEN: usize = 8;

/// net80211's ieee80211_std_rateset_11g and _11a, in units of 500 kb/s.
const RATESET_11G: [u8; 12] = [2, 4, 11, 22, 12, 18, 24, 36, 48, 72, 96, 108];
const RATESET_11A: [u8; 8] = [12, 18, 24, 36, 48, 72, 96, 108];

pod! {
    /// struct iwx_scan_general_params_v10.
    pub struct ScanGeneralParamsV10 {
        pub flags: u16,
        pub reserved: u8,
        pub scan_start_mac_id: u8,
        pub active_dwell: [u8; IWX_SCAN_TWO_LMACS as usize],
        pub adwell_default_2g: u8,
        pub adwell_default_5g: u8,
        pub adwell_default_social_chn: u8,
        pub reserved1: u8,
        pub adwell_max_budget: u16,
        pub max_out_of_time: [u32; IWX_SCAN_TWO_LMACS as usize],
        pub suspend_time: [u32; IWX_SCAN_TWO_LMACS as usize],
        pub scan_priority: u32,
        pub passive_dwell: [u8; IWX_SCAN_TWO_LMACS as usize],
        pub num_of_fragments: [u8; IWX_SCAN_TWO_LMACS as usize],
    }

    /// struct iwx_scan_channel_cfg_umac. The four bytes after the flags are, with
    /// IWX_UCODE_TLV_API_SCAN_EXT_CHAN_VER, channel number, band, iteration count and interval;
    /// without it, channel number, iteration count and a 16-bit interval.
    pub struct ScanChannelCfgUmac {
        pub flags: u32,
        pub v: [u8; 4],
    }

    /// struct iwx_scan_channel_params_v6.
    pub struct ScanChannelParamsV6 {
        pub flags: u8,
        pub count: u8,
        pub n_aps_override: [u8; 2],
        pub channel_config: [ScanChannelCfgUmac; 67],
    }

    /// struct iwx_scan_umac_schedule.
    pub struct ScanUmacSchedule {
        pub interval: u16,
        pub iter_count: u8,
        pub reserved: u8,
    }

    /// struct iwx_scan_periodic_parms_v1.
    pub struct ScanPeriodicParmsV1 {
        pub schedule: [ScanUmacSchedule; IWX_MAX_SCHED_SCAN_PLANS as usize],
        pub delay: u16,
        pub reserved: u16,
    }

    /// struct iwx_scan_probe_segment.
    pub struct ScanProbeSegment {
        pub offset: u16,
        pub len: u16,
    }

    /// struct iwx_scan_probe_req: the probe request the firmware sends, and which parts of it
    /// go on which band.
    pub struct ScanProbeReq {
        pub mac_header: ScanProbeSegment,
        pub band_data: [ScanProbeSegment; 3],
        pub common_data: ScanProbeSegment,
        pub buf: [u8; IWX_SCAN_OFFLOAD_PROBE_REQ_SIZE as usize],
    }

    /// struct iwx_ssid_ie.
    pub struct SsidIe {
        pub id: u8,
        pub len: u8,
        pub ssid: [u8; 32],
    }

    /// struct iwx_scan_probe_params_v4.
    pub struct ScanProbeParamsV4 {
        pub preq: ScanProbeReq,
        pub short_ssid_num: u8,
        pub bssid_num: u8,
        pub reserved: u16,
        pub direct_scan: [SsidIe; IWX_PROBE_OPTION_MAX as usize],
        pub short_ssid: [u32; IWX_SCAN_SHORT_SSID_MAX_SIZE as usize],
        pub bssid_array: [[u8; 6]; IWX_SCAN_BSSID_MAX_SIZE as usize],
    }

    /// struct iwx_scan_req_params_v14.
    pub struct ScanReqParamsV14 {
        pub general_params: ScanGeneralParamsV10,
        pub channel_params: ScanChannelParamsV6,
        pub periodic_params: ScanPeriodicParmsV1,
        pub probe_params: ScanProbeParamsV4,
    }

    /// struct iwx_scan_req_umac_v14.
    pub struct ScanReqUmacV14 {
        pub uid: u32,
        pub ooc_priority: u32,
        pub scan_params: ScanReqParamsV14,
    }

    /// struct iwx_umac_scan_complete.
    pub struct UmacScanComplete {
        pub uid: u32,
        pub last_schedule: u8,
        pub last_iter: u8,
        pub status: u8,
        pub ebs_status: u8,
        pub time_from_last_iter: u32,
        pub reserved: u32,
    }

    /// struct iwx_umac_scan_iter_complete_notif, without the per-channel results after it.
    pub struct UmacScanIterCompleteNotif {
        pub uid: u32,
        pub scanned_channels: u8,
        pub status: u8,
        pub bt_status: u8,
        pub last_channel: u8,
        pub tsf_low: u32,
        pub tsf_high: u32,
    }
}

// ---- Received frames (the multi-queue descriptor of the 22000 family) ----

pod! {
    /// struct iwx_rx_mpdu_desc with its `v1` part: what precedes a received frame on cards
    /// before the AX210 (IWX_RX_DESC_SIZE_V1 bytes).
    pub struct RxMpduDescV1 {
        pub mpdu_len: u16,
        pub mac_flags1: u8,
        pub mac_flags2: u8,
        pub amsdu_info: u8,
        pub phy_info: u16,
        pub mac_phy_idx: u8,
        pub raw_csum: u16,
        pub l3l4_flags: u16,
        pub status: u32,
        pub reorder_data: u32,
        pub rss_hash: u32,
        pub filter_match: u32,
        pub rate_n_flags: u32,
        pub energy_a: u8,
        pub energy_b: u8,
        pub channel: u8,
        pub mac_context: u8,
        pub gp2_on_air_rise: u32,
        pub tsf_on_air_rise0: u32,
        pub tsf_on_air_rise1: u32,
    }
}

// ---- The card's own data: channels, antennas ----

/// if_iwx.c: iwx_nvm_channels_8000, the channel each word of a channel profile is about.
pub const NVM_CHANNELS: [u8; 51] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, // 2.4 GHz
    36, 40, 44, 48, 52, 56, 60, 64, 68, 72, 76, 80, 84, 88, 92, 96, 100, 104, 108, 112, 116, 120,
    124, 128, 132, 136, 140, 144, 149, 153, 157, 161, 165, 169, 173, 177, 181,
];
/// if_iwx.c: IWX_NUM_2GHZ_CHANNELS, IWX_NUM_5GHZ_CHANNELS.
pub const NUM_2GHZ_CHANNELS: usize = 14;
pub const NUM_5GHZ_CHANNELS: usize = 37;

/// A channel the card may use, as the firmware's channel profile describes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Channel {
    pub number: u8,
    pub is_5ghz: bool,
    /// The IWX_NVM_CHANNEL_* bits.
    pub nvm_flags: u32,
}

impl Channel {
    /// The driver must not transmit here before it has heard an access point.
    pub fn passive(&self) -> bool {
        self.nvm_flags & IWX_NVM_CHANNEL_ACTIVE == 0
    }
}

/// The channels in use, by channel number: what net80211's ic_channels is to the reference.
#[derive(Clone)]
pub struct ChannelMap {
    by_number: [Option<Channel>; 256],
}

impl Default for ChannelMap {
    fn default() -> Self {
        ChannelMap {
            by_number: [None; 256],
        }
    }
}

impl ChannelMap {
    /// iwx_init_channel_map for a card without the 6 GHz band and 32-bit profile words: takes
    /// each channel's flags from the profile, and drops the channels that are not valid.
    pub fn init(&mut self, channel_profile: &[u32], band_52ghz_enabled: bool) {
        for (ch_idx, &profile) in channel_profile.iter().enumerate().take(NVM_CHANNELS.len()) {
            if ch_idx >= NUM_2GHZ_CHANNELS + NUM_5GHZ_CHANNELS {
                break;
            }
            let mut ch_flags = profile;
            let is_5ghz = ch_idx >= NUM_2GHZ_CHANNELS;
            if is_5ghz && !band_52ghz_enabled {
                ch_flags &= !IWX_NVM_CHANNEL_VALID;
            }
            let number = NVM_CHANNELS[ch_idx];
            self.by_number[usize::from(number)] = if ch_flags & IWX_NVM_CHANNEL_VALID == 0 {
                None
            } else {
                Some(Channel {
                    number,
                    is_5ghz,
                    nvm_flags: ch_flags,
                })
            };
        }
    }

    /// The channels in increasing number, as the reference walks ic_channels.
    pub fn iter(&self) -> impl Iterator<Item = &Channel> {
        self.by_number.iter().skip(1).flatten()
    }
}

/// What the firmware tells about the card (struct iwx_nvm_data, as far as iwx_nvm_get fills it).
#[derive(Debug, Clone, Default)]
pub struct NvmData {
    pub nvm_version: u16,
    #[allow(dead_code)]
    pub n_hw_addrs: u8,
    pub sku_cap_band_24ghz_enable: bool,
    pub sku_cap_band_52ghz_enable: bool,
    pub sku_cap_11n_enable: bool,
    pub sku_cap_11ac_enable: bool,
    pub sku_cap_11ax_enable: bool,
    pub sku_cap_mimo_disable: bool,
    pub valid_tx_ant: u8,
    pub valid_rx_ant: u8,
    pub lar_enabled: bool,
    pub hw_addr: [u8; 6],
}

impl NvmData {
    /// The part of iwx_nvm_get after the response has come: everything but the address, which
    /// is read from the card's registers. `lar_capa` is IWX_UCODE_TLV_CAPA_LAR_SUPPORT.
    pub fn from_rsp(rsp: &NvmGetInfoRsp, lar_capa: bool) -> NvmData {
        let mac_flags = rsp.mac_sku_flags;
        NvmData {
            nvm_version: rsp.nvm_version,
            n_hw_addrs: rsp.n_hw_addrs,
            sku_cap_11ac_enable: mac_flags & IWX_NVM_MAC_SKU_FLAGS_802_11AC_ENABLED != 0,
            sku_cap_11n_enable: mac_flags & IWX_NVM_MAC_SKU_FLAGS_802_11N_ENABLED != 0,
            sku_cap_11ax_enable: mac_flags & IWX_NVM_MAC_SKU_FLAGS_802_11AX_ENABLED != 0,
            sku_cap_band_24ghz_enable: mac_flags & IWX_NVM_MAC_SKU_FLAGS_BAND_2_4_ENABLED != 0,
            sku_cap_band_52ghz_enable: mac_flags & IWX_NVM_MAC_SKU_FLAGS_BAND_5_2_ENABLED != 0,
            sku_cap_mimo_disable: mac_flags & IWX_NVM_MAC_SKU_FLAGS_MIMO_DISABLED != 0,
            valid_tx_ant: rsp.tx_chains as u8,
            valid_rx_ant: rsp.rx_chains as u8,
            lar_enabled: rsp.lar_enabled != 0 && lar_capa,
            hw_addr: [0; 6],
        }
    }
}

/// iwx_fw_valid_tx_ant: the transmit antennas both the firmware file and the card allow.
pub fn fw_valid_tx_ant(fw_phy_config: u32, nvm_valid_tx_ant: u8) -> u8 {
    let ant = ((fw_phy_config & IWX_FW_PHY_CFG_TX_CHAIN) >> IWX_FW_PHY_CFG_TX_CHAIN_POS) as u8;
    if nvm_valid_tx_ant != 0 {
        ant & nvm_valid_tx_ant
    } else {
        ant
    }
}

/// iwx_fw_valid_rx_ant.
pub fn fw_valid_rx_ant(fw_phy_config: u32, nvm_valid_rx_ant: u8) -> u8 {
    let ant = ((fw_phy_config & IWX_FW_PHY_CFG_RX_CHAIN) >> IWX_FW_PHY_CFG_RX_CHAIN_POS) as u8;
    if nvm_valid_rx_ant != 0 {
        ant & nvm_valid_rx_ant
    } else {
        ant
    }
}

/// iwx_flip_hw_address: the address as the card's two registers hold it.
pub fn flip_hw_address(mac_addr0: u32, mac_addr1: u32) -> [u8; 6] {
    let a = mac_addr0.to_le_bytes();
    let b = mac_addr1.to_le_bytes();
    [a[3], a[2], a[1], a[0], b[1], b[0]]
}

/// iwx_is_valid_mac_addr.
pub fn is_valid_mac_addr(addr: &[u8; 6]) -> bool {
    const RESERVED: [u8; 6] = [0x02, 0xcc, 0xaa, 0xff, 0xee, 0x00];
    *addr != RESERVED && *addr != [0xff; 6] && *addr != [0; 6] && addr[0] & 1 == 0
}

// ---- Building a scan ----

/// How the scan looks for networks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ScanMode<'a> {
    /// Only listen. What the reference does when no network name is wanted.
    Passive,
    /// Ask every network to answer (a probe request with an empty name) where the firmware may
    /// transmit, and listen everywhere. Not in the reference, which never asks without a name:
    /// it is the reference's named scan with a name of length zero, as Linux's iwlwifi sends it.
    ActiveWildcard,
    /// Ask for one network by name: the reference's scan when a name is wanted. For joining
    /// a network, which the driver does not do yet.
    Directed(&'a [u8]),
}

pub struct ScanSetup<'a> {
    pub channels: &'a ChannelMap,
    /// sc_capa_n_scan_channels.
    pub n_scan_channels: u32,
    /// IWX_UCODE_TLV_API_SCAN_EXT_CHAN_VER.
    pub ext_chan_ver: bool,
    pub myaddr: [u8; 6],
    pub band_52ghz_enabled: bool,
    /// IWX_UCODE_TLV_CAPA_DS_PARAM_SET_IE_SUPPORT.
    pub ds_param_set_ie: bool,
    pub mode: ScanMode<'a>,
}

/// iwx_fill_probe_req, without the HT and VHT capability elements (the driver has none to
/// announce yet): the frame's header and an empty name, the rates of each band.
pub fn fill_probe_req(
    preq: &mut ScanProbeReq,
    myaddr: &[u8; 6],
    band_52ghz_enabled: bool,
    ds_param_set_ie: bool,
) {
    *preq = zeroed();
    let mut buf = [0u8; IWX_SCAN_OFFLOAD_PROBE_REQ_SIZE as usize];
    let mut frm = 0;
    let mut put = |bytes: &[u8]| {
        buf[frm..frm + bytes.len()].copy_from_slice(bytes);
        frm += bytes.len();
        frm
    };
    let rates = |put: &mut dyn FnMut(&[u8]) -> usize, rs: &[u8]| {
        // ieee80211_add_rates, and ieee80211_add_xrates for what does not fit in it.
        let nrates = rs.len().min(IEEE80211_RATE_SIZE);
        put(&[ELEMID_RATES, nrates as u8]);
        let mut end = put(&rs[..nrates]);
        if rs.len() > IEEE80211_RATE_SIZE {
            put(&[ELEMID_XRATES, (rs.len() - IEEE80211_RATE_SIZE) as u8]);
            end = put(&rs[IEEE80211_RATE_SIZE..]);
        }
        end
    };

    // struct ieee80211_frame: frame control, duration, three addresses, sequence.
    put(&[FC0_TYPE_MGT | FC0_SUBTYPE_PROBE_REQ, 0, 0, 0]);
    put(&[0xff; 6]);
    put(myaddr);
    put(&[0xff; 6]);
    put(&[0, 0]);
    // The name is put in by the firmware.
    let mut at = put(&[ELEMID_SSID, 0]);
    preq.mac_header = ScanProbeSegment {
        offset: 0,
        len: at as u16,
    };

    let pos = at;
    at = rates(&mut put, &RATESET_11G);
    if ds_param_set_ie {
        at = put(&[ELEMID_DSPARMS, 1, 0]);
    }
    preq.band_data[0] = ScanProbeSegment {
        offset: pos as u16,
        len: (at - pos) as u16,
    };

    if band_52ghz_enabled {
        let pos = at;
        at = rates(&mut put, &RATESET_11A);
        preq.band_data[1] = ScanProbeSegment {
            offset: pos as u16,
            len: (at - pos) as u16,
        };
    }

    preq.common_data = ScanProbeSegment {
        offset: at as u16,
        len: 0,
    };
    preq.buf = buf;
}

/// iwx_umac_scan_v14 with what it calls: one scan of every channel in the map.
pub fn build_scan_v14(setup: &ScanSetup<'_>) -> Box<ScanReqUmacV14> {
    let mut cmd: Box<ScanReqUmacV14> = Box::new(zeroed());
    cmd.ooc_priority = IWX_SCAN_PRIORITY_EXT_6;
    cmd.uid = 0;

    // iwx_scan_umac_flags_v2.
    let mut gen_flags = IWX_UMAC_SCAN_GEN_FLAGS_V2_PASS_ALL
        | IWX_UMAC_SCAN_GEN_FLAGS_V2_NTFY_ITER_COMPLETE
        | IWX_UMAC_SCAN_GEN_FLAGS_V2_ADAPTIVE_DWELL;
    if setup.mode == ScanMode::Passive {
        gen_flags |= IWX_UMAC_SCAN_GEN_FLAGS_V2_FORCE_PASSIVE;
    }

    // iwx_scan_umac_fill_general_p_v10 and iwx_scan_umac_dwell_v10, not a background scan.
    let lb = IWX_SCAN_LB_LMAC_IDX as usize;
    let hb = IWX_SCAN_HB_LMAC_IDX as usize;
    let mut gp: ScanGeneralParamsV10 = zeroed();
    gp.adwell_default_social_chn = SCAN_ADWELL_DEFAULT_N_APS_SOCIAL;
    gp.adwell_default_2g = SCAN_ADWELL_DEFAULT_LB_N_APS;
    gp.adwell_default_5g = SCAN_ADWELL_DEFAULT_HB_N_APS;
    gp.adwell_max_budget = SCAN_ADWELL_MAX_BUDGET_FULL_SCAN;
    gp.scan_priority = IWX_SCAN_PRIORITY_EXT_6;
    gp.max_out_of_time = [0; 2];
    gp.suspend_time = [0; 2];
    let mut active_dwell = [0u8; 2];
    let mut passive_dwell = [0u8; 2];
    active_dwell[lb] = SCAN_DWELL_ACTIVE;
    active_dwell[hb] = SCAN_DWELL_ACTIVE;
    passive_dwell[lb] = SCAN_DWELL_PASSIVE;
    passive_dwell[hb] = SCAN_DWELL_PASSIVE;
    gp.active_dwell = active_dwell;
    gp.passive_dwell = passive_dwell;
    gp.flags = gen_flags as u16;
    let mut num_of_fragments = [0u8; 2];
    if gen_flags & IWX_UMAC_SCAN_GEN_FLAGS_V2_FRAGMENTED_LMAC1 != 0 {
        num_of_fragments[lb] = 3;
    }
    if gen_flags & IWX_UMAC_SCAN_GEN_FLAGS_V2_FRAGMENTED_LMAC2 != 0 {
        num_of_fragments[hb] = 3;
    }
    gp.num_of_fragments = num_of_fragments;
    gp.scan_start_mac_id = 0;
    cmd.scan_params.general_params = gp;

    let mut schedule: [ScanUmacSchedule; IWX_MAX_SCHED_SCAN_PLANS as usize] =
        [zeroed(); IWX_MAX_SCHED_SCAN_PLANS as usize];
    schedule[0].interval = 0;
    schedule[0].iter_count = 1;
    cmd.scan_params.periodic_params.schedule = schedule;

    let mut preq: ScanProbeReq = zeroed();
    fill_probe_req(
        &mut preq,
        &setup.myaddr,
        setup.band_52ghz_enabled,
        setup.ds_param_set_ie,
    );
    cmd.scan_params.probe_params.preq = preq;

    // Which names to ask for; each channel then says which of them by its bitmap.
    let mut bitmap_ssid = 0u32;
    let name = match setup.mode {
        ScanMode::Passive => None,
        ScanMode::ActiveWildcard => Some(&[][..]),
        ScanMode::Directed(ssid) => Some(&ssid[..ssid.len().min(32)]),
    };
    if let Some(ssid) = name {
        let mut direct: SsidIe = zeroed();
        direct.id = ELEMID_SSID;
        direct.len = ssid.len() as u8;
        direct.ssid[..ssid.len()].copy_from_slice(ssid);
        let mut direct_scan = cmd.scan_params.probe_params.direct_scan;
        direct_scan[0] = direct;
        cmd.scan_params.probe_params.direct_scan = direct_scan;
        bitmap_ssid |= 1 << 0;
    }

    // iwx_scan_umac_fill_ch_p_v6 and iwx_umac_scan_fill_channels.
    let mut cp: ScanChannelParamsV6 = zeroed();
    cp.flags = IWX_SCAN_CHANNEL_FLAG_ENABLE_CHAN_ORDER as u8;
    let mut channel_config = cp.channel_config;
    let mut nchan = 0usize;
    for c in setup.channels.iter() {
        if nchan >= channel_config.len() || nchan >= setup.n_scan_channels as usize {
            break;
        }
        let v = if setup.ext_chan_ver {
            let band = if c.is_5ghz {
                IWX_PHY_BAND_5
            } else {
                IWX_PHY_BAND_24
            };
            [c.number, band as u8, 1, 0]
        } else {
            [c.number, 1, 0, 0]
        };
        channel_config[nchan] = ScanChannelCfgUmac {
            flags: bitmap_ssid,
            v,
        };
        nchan += 1;
    }
    cp.channel_config = channel_config;
    cp.count = nchan as u8;
    cp.n_aps_override = [SCAN_ADWELL_N_APS_GO_FRIENDLY, SCAN_ADWELL_N_APS_SOCIAL_CHS];
    cmd.scan_params.channel_params = cp;

    cmd
}

// ---- Reading a received frame ----

/// A frame as the card received it, with what the card says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RxFrame {
    /// The 802.11 frame, from its frame control field, without the check sequence.
    pub frame: Vec<u8>,
    pub channel: u8,
    /// The stronger of the two antennas, in dBm.
    pub signal_dbm: i32,
    pub rate_n_flags: u32,
    pub device_timestamp: u32,
    pub status: u32,
    pub phy_info: u16,
    /// The card took an A-MSDU apart and this is one of its subframes (IWX_RX_MPDU_MFLG2_AMSDU),
    /// and which.
    pub amsdu: bool,
    pub subframe_idx: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxDrop {
    TooShortForDescriptor,
    /// Bad check sequence or receiver overrun.
    BadStatus,
    FrameTooShort,
    FrameLongerThanPacket,
}

/// The length of a frame's header (ieee80211_get_hdrlen, and the fixed sizes of the control
/// frames as iwx_rx_mpdu_mq picks them).
fn hdrlen(frame: &[u8]) -> usize {
    let fc0 = frame[0];
    let fc1 = frame[1];
    if fc0 & FC0_TYPE_MASK == FC0_TYPE_CTL {
        return match fc0 & FC0_SUBTYPE_MASK {
            FC0_SUBTYPE_CTS | FC0_SUBTYPE_ACK => 10,
            _ => 16,
        };
    }
    let mut size = IEEE80211_FRAME_LEN;
    let has_qos = fc0 & (FC0_TYPE_MASK | FC0_SUBTYPE_QOS) == FC0_TYPE_DATA | FC0_SUBTYPE_QOS;
    if fc1 & FC1_DIR_MASK == FC1_DIR_DSTODS {
        size += 6;
    }
    if has_qos {
        size += 2;
    }
    if fc1 & FC1_ORDER != 0 && (has_qos || fc0 & FC0_TYPE_MASK == FC0_TYPE_MGT) {
        size += 4;
    }
    size
}

/// iwx_rx_mpdu_mq up to where it hands the frame to net80211: `payload` is what follows the
/// header of an IWX_REPLY_RX_MPDU_CMD packet.
pub fn parse_mpdu(payload: &[u8]) -> Result<RxFrame, RxDrop> {
    let desc_size = IWX_RX_DESC_SIZE_V1 as usize;
    let desc: RxMpduDescV1 = read(payload).ok_or(RxDrop::TooShortForDescriptor)?;
    let status = desc.status;
    if status & IWX_RX_MPDU_RES_STATUS_CRC_OK == 0
        || status & IWX_RX_MPDU_RES_STATUS_OVERRUN_OK == 0
    {
        return Err(RxDrop::BadStatus);
    }
    let len = usize::from(desc.mpdu_len);
    if len < IEEE80211_FRAME_LEN {
        return Err(RxDrop::FrameTooShort);
    }
    if len > payload.len() - desc_size {
        return Err(RxDrop::FrameLongerThanPacket);
    }
    let data = &payload[desc_size..desc_size + len];

    // The card may put two bytes after the header, so that what follows is aligned.
    let frame = if u32::from(desc.mac_flags2) & IWX_RX_MPDU_MFLG2_PAD != 0 {
        let mut hdr = hdrlen(data);
        if status & IWX_RX_MPDU_RES_STATUS_SEC_ENC_MSK == IWX_RX_MPDU_RES_STATUS_SEC_CCM_ENC {
            hdr += IEEE80211_CCMP_HDRLEN;
        }
        if hdr + 2 > data.len() {
            return Err(RxDrop::FrameTooShort);
        }
        let mut frame = Vec::with_capacity(data.len() - 2);
        frame.extend_from_slice(&data[..hdr]);
        frame.extend_from_slice(&data[hdr + 2..]);
        frame
    } else {
        data.to_vec()
    };

    // iwx_rxmq_get_signal_strength.
    let energy = |e: u8| if e != 0 { -i32::from(e) } else { -256 };
    Ok(RxFrame {
        frame,
        channel: desc.channel,
        signal_dbm: energy(desc.energy_a).max(energy(desc.energy_b)),
        rate_n_flags: desc.rate_n_flags,
        device_timestamp: desc.gp2_on_air_rise,
        status,
        phy_info: desc.phy_info,
        amsdu: u32::from(desc.mac_flags2) & IWX_RX_MPDU_MFLG2_AMSDU != 0,
        subframe_idx: (u32::from(desc.amsdu_info) & IWX_RX_MPDU_AMSDU_SUBFRAME_IDX_MASK) as u8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// Sizes and offsets as gcc gives them for the structures of if_iwxreg.h.
    #[test]
    fn layouts_are_the_references() {
        assert_eq!(size_of::<CmdHeader>(), 4);
        assert_eq!(size_of::<CmdHeaderWide>(), 8);
        assert_eq!(size_of::<TfhTb>(), 10);
        assert_eq!(size_of::<TfhTfd>(), 256);
        assert_eq!(size_of::<RbStatus>(), 12);

        assert_eq!(size_of::<ContextInfo>(), 1792);
        assert_eq!(offset_of!(ContextInfo, control), 8);
        assert_eq!(offset_of!(ContextInfo, rbd_cfg), 24);
        assert_eq!(offset_of!(ContextInfo, hcmd_cfg), 48);
        assert_eq!(offset_of!(ContextInfo, dump_cfg), 80);
        assert_eq!(offset_of!(ContextInfo, edbg_cfg), 96);
        assert_eq!(offset_of!(ContextInfo, pnvm_cfg), 112);
        assert_eq!(offset_of!(ContextInfo, dram), 192);
        assert_eq!(offset_of!(ContextInfo, reserved3), 1728);
        assert_eq!(offset_of!(ContextInfoDram, lmac_img), 512);
        assert_eq!(offset_of!(ContextInfoDram, virtual_img), 1024);

        assert_eq!(size_of::<AliveRespV6>(), 144);
        assert_eq!(offset_of!(AliveRespV6, lmac_data), 4);
        assert_eq!(offset_of!(AliveRespV6, umac_data), 100);
        assert_eq!(offset_of!(AliveRespV6, sku_id), 116);
        assert_eq!(offset_of!(AliveRespV6, imr_base_addr), 128);
        assert_eq!(size_of::<LmacAlive>(), 48);
        assert_eq!(offset_of!(LmacAlive, dbg_ptrs), 16);
        assert_eq!(size_of::<UmacAlive>(), 16);
        assert_eq!(size_of::<LmacDebugAddrs>(), 32);
        assert_eq!(size_of::<UmacDebugAddrs>(), 8);

        assert_eq!(size_of::<ReservedWordCmd>(), 4);
        assert_eq!(size_of::<InitExtendedCfgCmd>(), 4);
        assert_eq!(size_of::<NvmGetInfoRsp>(), 468);
        assert_eq!(offset_of!(NvmGetInfoRsp, mac_sku_flags), 8);
        assert_eq!(offset_of!(NvmGetInfoRsp, tx_chains), 12);
        assert_eq!(offset_of!(NvmGetInfoRsp, lar_enabled), 20);
        assert_eq!(offset_of!(NvmGetInfoRsp, channel_profile), 20 + 8);
        assert_eq!(size_of::<TxAntCfgCmd>(), 4);
        assert_eq!(size_of::<DqaEnableCmd>(), 4);
        assert_eq!(size_of::<BtCoexCmd>(), 8);
        assert_eq!(size_of::<SocConfigurationCmd>(), 8);
        assert_eq!(size_of::<LtrConfigCmd>(), 32);
        assert_eq!(size_of::<TempReportThsCmd>(), 20);
        assert_eq!(size_of::<DevicePowerCmd>(), 4);
        assert_eq!(size_of::<MccUpdateCmd>(), 28);
        assert_eq!(size_of::<MccUpdateResp>(), 20);
        assert_eq!(offset_of!(MccUpdateResp, source_id), 12);
        assert_eq!(offset_of!(MccUpdateResp, n_channels), 16);
        assert_eq!(size_of::<ScanConfig>(), 12);
        assert_eq!(size_of::<BeaconFilterCmd>(), 60);
        assert_eq!(size_of::<ErrorResp>(), 20);
        assert_eq!(size_of::<MccChubNotif>(), 4);
        assert_eq!(size_of::<CtKillNotif>(), 4);
        assert_eq!(size_of::<UmacScanComplete>(), 16);
        assert_eq!(size_of::<UmacScanIterCompleteNotif>(), 16);

        assert_eq!(size_of::<ScanReqUmacV14>(), 1940);
        assert_eq!(offset_of!(ScanReqUmacV14, scan_params), 8);
        assert_eq!(size_of::<ScanReqParamsV14>(), 1932);
        assert_eq!(offset_of!(ScanReqParamsV14, channel_params), 36);
        assert_eq!(offset_of!(ScanReqParamsV14, periodic_params), 576);
        assert_eq!(offset_of!(ScanReqParamsV14, probe_params), 588);
        assert_eq!(size_of::<ScanGeneralParamsV10>(), 36);
        assert_eq!(offset_of!(ScanGeneralParamsV10, active_dwell), 4);
        assert_eq!(offset_of!(ScanGeneralParamsV10, adwell_max_budget), 10);
        assert_eq!(offset_of!(ScanGeneralParamsV10, max_out_of_time), 12);
        assert_eq!(offset_of!(ScanGeneralParamsV10, scan_priority), 28);
        assert_eq!(offset_of!(ScanGeneralParamsV10, passive_dwell), 32);
        assert_eq!(offset_of!(ScanGeneralParamsV10, num_of_fragments), 34);
        assert_eq!(size_of::<ScanChannelParamsV6>(), 540);
        assert_eq!(size_of::<ScanChannelCfgUmac>(), 8);
        assert_eq!(size_of::<ScanPeriodicParmsV1>(), 12);
        assert_eq!(size_of::<ScanProbeParamsV4>(), 1344);
        assert_eq!(offset_of!(ScanProbeParamsV4, short_ssid_num), 532);
        assert_eq!(offset_of!(ScanProbeParamsV4, direct_scan), 536);
        assert_eq!(offset_of!(ScanProbeParamsV4, short_ssid), 1216);
        assert_eq!(offset_of!(ScanProbeParamsV4, bssid_array), 1248);
        assert_eq!(size_of::<ScanProbeReq>(), 532);
        assert_eq!(offset_of!(ScanProbeReq, buf), 20);
        assert_eq!(size_of::<SsidIe>(), 34);

        assert_eq!(size_of::<RxMpduDescV1>(), IWX_RX_DESC_SIZE_V1 as usize);
        assert_eq!(size_of::<RxMpduDescV1>(), 48);
        assert_eq!(offset_of!(RxMpduDescV1, phy_info), 5);
        assert_eq!(offset_of!(RxMpduDescV1, status), 12);
        assert_eq!(offset_of!(RxMpduDescV1, rate_n_flags), 20 + 8);
        assert_eq!(offset_of!(RxMpduDescV1, energy_a), 20 + 12);
        assert_eq!(offset_of!(RxMpduDescV1, channel), 20 + 14);
        assert_eq!(offset_of!(RxMpduDescV1, gp2_on_air_rise), 20 + 16);

        // A command with its header fits one page, as the command ring gives each.
        assert!(size_of::<CmdHeaderWide>() + IWX_MAX_CMD_PAYLOAD_SIZE as usize <= 4096);
        assert!(size_of::<ScanReqUmacV14>() <= IWX_MAX_CMD_PAYLOAD_SIZE as usize);
    }

    #[test]
    fn command_identifiers() {
        let id = wide_id(IWX_REGULATORY_AND_NVM_GROUP, IWX_NVM_GET_INFO);
        assert_eq!(id, 0x0c02);
        assert_eq!(
            (cmd_groupid(id), cmd_opcode(id), cmd_version(id)),
            (0x0c, 0x02, 0)
        );
        assert_eq!(cmd_id(IWX_SCAN_REQ_UMAC, IWX_LONG_GROUP, 0), 0x010d);
        assert_eq!(cmd_groupid(IWX_TX_ANT_CONFIGURATION_CMD), 0);
    }

    fn profile_all_valid() -> [u32; IWX_NUM_CHANNELS as usize] {
        let mut profile = [0u32; IWX_NUM_CHANNELS as usize];
        for word in profile.iter_mut().take(51) {
            *word = IWX_NVM_CHANNEL_VALID | IWX_NVM_CHANNEL_ACTIVE;
        }
        profile
    }

    #[test]
    fn channel_map_follows_the_profile() {
        let mut profile = profile_all_valid();
        profile[13] = 0; // channel 14 is not valid
        profile[14 + 4] = IWX_NVM_CHANNEL_VALID | IWX_NVM_CHANNEL_RADAR; // channel 52: listen only
        let mut map = ChannelMap::default();
        map.init(&profile, true);
        let numbers: Vec<u8> = map.iter().map(|c| c.number).collect();
        assert_eq!(numbers.len(), 50);
        assert_eq!(
            &numbers[..14],
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 36]
        );
        assert_eq!(*numbers.last().unwrap(), 181);
        let ch52 = map.iter().find(|c| c.number == 52).unwrap();
        assert!(ch52.is_5ghz && ch52.passive());
        assert!(!map.iter().find(|c| c.number == 6).unwrap().passive());

        // A card without the 5 GHz band.
        let mut map = ChannelMap::default();
        map.init(&profile, false);
        assert_eq!(map.iter().count(), 13);

        // A later, shorter profile (the regulatory update) replaces the channels it speaks of.
        let mut map = ChannelMap::default();
        map.init(&profile_all_valid(), true);
        map.init(&[0, IWX_NVM_CHANNEL_VALID], true);
        assert!(map.iter().all(|c| c.number != 1));
        assert!(map.iter().find(|c| c.number == 2).unwrap().passive());
        assert_eq!(map.iter().count(), 50);
    }

    #[test]
    fn nvm_response() {
        let mut rsp: NvmGetInfoRsp = zeroed();
        rsp.nvm_version = 0x0a1d;
        rsp.n_hw_addrs = 1;
        rsp.mac_sku_flags = IWX_NVM_MAC_SKU_FLAGS_BAND_2_4_ENABLED
            | IWX_NVM_MAC_SKU_FLAGS_BAND_5_2_ENABLED
            | IWX_NVM_MAC_SKU_FLAGS_802_11N_ENABLED
            | IWX_NVM_MAC_SKU_FLAGS_802_11AX_ENABLED;
        rsp.tx_chains = 3;
        rsp.rx_chains = 3;
        rsp.lar_enabled = 1;
        let bytes = bytes_of(&rsp).to_vec();
        assert!(read::<NvmGetInfoRsp>(&bytes[..467]).is_none());
        let nvm = NvmData::from_rsp(&read(&bytes).unwrap(), true);
        assert_eq!(nvm.nvm_version, 0x0a1d);
        assert!(nvm.sku_cap_band_24ghz_enable && nvm.sku_cap_band_52ghz_enable);
        assert!(nvm.sku_cap_11n_enable && nvm.sku_cap_11ax_enable && !nvm.sku_cap_11ac_enable);
        assert!(!nvm.sku_cap_mimo_disable);
        assert_eq!((nvm.valid_tx_ant, nvm.valid_rx_ant), (3, 3));
        assert!(nvm.lar_enabled);
        assert!(!NvmData::from_rsp(&rsp, false).lar_enabled);
    }

    #[test]
    fn antennas_and_addresses() {
        // The PHY configuration of iwlwifi-cc-a0-77.ucode.
        let phy_config = 0x0033_0018;
        assert_eq!(fw_valid_tx_ant(phy_config, 0), 3);
        assert_eq!(fw_valid_rx_ant(phy_config, 0), 3);
        assert_eq!(fw_valid_tx_ant(phy_config, 1), 1);
        assert_eq!(
            flip_hw_address(0x0011_2233, 0x0000_4455),
            [0x00, 0x11, 0x22, 0x33, 0x44, 0x55]
        );
        assert!(is_valid_mac_addr(&[0x00, 0x11, 0x22, 0x33, 0x44, 0x55]));
        assert!(!is_valid_mac_addr(&[0; 6]));
        assert!(!is_valid_mac_addr(&[0xff; 6]));
        assert!(!is_valid_mac_addr(&[0x01, 0, 0, 0, 0, 1]));
        assert!(!is_valid_mac_addr(&[0x02, 0xcc, 0xaa, 0xff, 0xee, 0x00]));
    }

    #[test]
    fn probe_request() {
        let myaddr = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55];
        let mut preq: ScanProbeReq = zeroed();
        fill_probe_req(&mut preq, &myaddr, true, true);
        let buf = preq.buf;
        assert_eq!(&buf[..4], &[0x40, 0, 0, 0]);
        assert_eq!(&buf[4..10], &[0xff; 6]);
        assert_eq!(&buf[10..16], &myaddr);
        assert_eq!(&buf[16..22], &[0xff; 6]);
        assert_eq!(&buf[24..26], &[0, 0]);
        let seg = |s: ScanProbeSegment| (s.offset, s.len);
        assert_eq!(seg(preq.mac_header), (0, 26));
        // Eight rates, four more, the channel element.
        assert_eq!(seg(preq.band_data[0]), (26, 10 + 6 + 3));
        assert_eq!(&buf[26..36], &[1, 8, 2, 4, 11, 22, 12, 18, 24, 36]);
        assert_eq!(&buf[36..42], &[50, 4, 48, 72, 96, 108]);
        assert_eq!(&buf[42..45], &[3, 1, 0]);
        assert_eq!(seg(preq.band_data[1]), (45, 10));
        assert_eq!(&buf[45..55], &[1, 8, 12, 18, 24, 36, 48, 72, 96, 108]);
        assert_eq!(seg(preq.band_data[2]), (0, 0));
        assert_eq!(seg(preq.common_data), (55, 0));
        assert!(buf[55..].iter().all(|&b| b == 0));

        fill_probe_req(&mut preq, &myaddr, false, false);
        assert_eq!(seg(preq.band_data[0]), (26, 16));
        assert_eq!(seg(preq.band_data[1]), (0, 0));
        assert_eq!(seg(preq.common_data), (42, 0));
    }

    fn setup<'a>(channels: &'a ChannelMap, mode: ScanMode<'a>) -> ScanSetup<'a> {
        ScanSetup {
            channels,
            n_scan_channels: 67,
            ext_chan_ver: true,
            myaddr: [0x00, 0x11, 0x22, 0x33, 0x44, 0x55],
            band_52ghz_enabled: true,
            ds_param_set_ie: true,
            mode,
        }
    }

    #[test]
    fn scan_request() {
        let mut channels = ChannelMap::default();
        channels.init(&profile_all_valid(), true);

        let cmd = build_scan_v14(&setup(&channels, ScanMode::Passive));
        let bytes = bytes_of(&*cmd);
        assert_eq!(bytes.len(), 1940);
        // uid, then the priority.
        assert_eq!(&bytes[..8], &[0, 0, 0, 0, 6, 0, 0, 0]);
        // General parameters: flags (pass all, tell of each iteration, adaptive dwell, passive).
        let gp = &bytes[8..44];
        assert_eq!(
            u16::from_le_bytes([gp[0], gp[1]]),
            1 << 1 | 1 << 2 | 1 << 7 | 1 << 11
        );
        assert_eq!(&gp[2..12], &[0, 0, 10, 10, 2, 8, 10, 0, 0x2c, 0x01]);
        assert!(gp[12..28].iter().all(|&b| b == 0));
        assert_eq!(&gp[28..36], &[6, 0, 0, 0, 110, 110, 0, 0]);
        // Channel parameters: keep the order, 51 channels, the two overrides.
        let cp = &bytes[44..584];
        assert_eq!(&cp[..4], &[1 << 5, 51, 10, 2]);
        assert_eq!(&cp[4..12], &[0, 0, 0, 0, 1, 1, 1, 0]); // channel 1, 2.4 GHz, once
        assert_eq!(&cp[4 + 14 * 8..4 + 15 * 8], &[0, 0, 0, 0, 36, 0, 1, 0]); // channel 36, 5 GHz
        assert_eq!(&cp[4 + 50 * 8..4 + 51 * 8], &[0, 0, 0, 0, 181, 0, 1, 0]);
        assert!(cp[4 + 51 * 8..].iter().all(|&b| b == 0));
        // One plan: once, at once.
        assert_eq!(&bytes[584..596], &[0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // The probe request and no name.
        let pp = &bytes[596..];
        assert_eq!(&pp[..4], &[0, 0, 26, 0]);
        assert_eq!(pp[20], 0x40);
        assert!(pp[532..].iter().all(|&b| b == 0));

        // By name: not passive, the name first in the list, every channel asks for it.
        let cmd = build_scan_v14(&setup(&channels, ScanMode::Directed(b"casa")));
        let bytes = bytes_of(&*cmd);
        assert_eq!(
            u16::from_le_bytes([bytes[8], bytes[9]]),
            1 << 1 | 1 << 2 | 1 << 7
        );
        assert_eq!(
            &bytes[596 + 536..596 + 536 + 6],
            &[0, 4, b'c', b'a', b's', b'a']
        );
        assert_eq!(&bytes[48..56], &[1, 0, 0, 0, 1, 1, 1, 0]);
        assert_eq!(
            &bytes[48 + 50 * 8..48 + 51 * 8],
            &[1, 0, 0, 0, 181, 0, 1, 0]
        );

        // Any network: an empty name, asked on every channel.
        let cmd = build_scan_v14(&setup(&channels, ScanMode::ActiveWildcard));
        let bytes = bytes_of(&*cmd);
        assert_eq!(
            u16::from_le_bytes([bytes[8], bytes[9]]),
            1 << 1 | 1 << 2 | 1 << 7
        );
        assert!(bytes[596 + 532..].iter().all(|&b| b == 0));
        assert_eq!(&bytes[48..56], &[1, 0, 0, 0, 1, 1, 1, 0]);

        // Firmware that takes fewer channels, in the older channel layout.
        let mut few = setup(&channels, ScanMode::Passive);
        few.n_scan_channels = 3;
        few.ext_chan_ver = false;
        let cmd = build_scan_v14(&few);
        let bytes = bytes_of(&*cmd);
        assert_eq!(bytes[45], 3);
        assert_eq!(&bytes[48 + 2 * 8..48 + 3 * 8], &[0, 0, 0, 0, 3, 1, 0, 0]);
        assert!(bytes[48 + 3 * 8..584].iter().all(|&b| b == 0));
    }

    fn mpdu(frame: &[u8], mac_flags2: u8, status: u32) -> Vec<u8> {
        let mut desc: RxMpduDescV1 = zeroed();
        desc.mpdu_len = frame.len() as u16;
        desc.mac_flags2 = mac_flags2;
        desc.status = status;
        desc.energy_a = 61;
        desc.energy_b = 0;
        desc.channel = 11;
        desc.rate_n_flags = 0x1234;
        desc.gp2_on_air_rise = 99;
        let mut packet = bytes_of(&desc).to_vec();
        packet.extend_from_slice(frame);
        packet
    }

    #[test]
    fn received_frames() {
        let ok = IWX_RX_MPDU_RES_STATUS_CRC_OK | IWX_RX_MPDU_RES_STATUS_OVERRUN_OK;
        let mut beacon = vec![0x80, 0];
        beacon.extend_from_slice(&[0u8; 22]);
        beacon.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);

        let rx = parse_mpdu(&mpdu(&beacon, 0, ok)).unwrap();
        assert_eq!(rx.frame, beacon);
        assert_eq!(
            (
                rx.channel,
                rx.signal_dbm,
                rx.rate_n_flags,
                rx.device_timestamp
            ),
            (11, -61, 0x1234, 99)
        );

        // Two bytes of padding after the 24-byte header are taken out.
        let mut padded = beacon[..24].to_vec();
        padded.extend_from_slice(&[0xaa, 0xbb]);
        padded.extend_from_slice(&beacon[24..]);
        let rx = parse_mpdu(&mpdu(&padded, IWX_RX_MPDU_MFLG2_PAD as u8, ok)).unwrap();
        assert_eq!(rx.frame, beacon);

        // A QoS data frame's header is two bytes longer.
        let mut qos = vec![0x88, 0x01];
        qos.extend_from_slice(&[0u8; 24]);
        qos.extend_from_slice(&[0xaa, 0xbb, 9, 9, 9]);
        let rx = parse_mpdu(&mpdu(&qos, IWX_RX_MPDU_MFLG2_PAD as u8, ok)).unwrap();
        assert_eq!(rx.frame.len(), qos.len() - 2);
        assert_eq!(&rx.frame[26..], &[9, 9, 9]);

        assert_eq!(parse_mpdu(&[0; 47]), Err(RxDrop::TooShortForDescriptor));
        assert_eq!(
            parse_mpdu(&mpdu(&beacon, 0, IWX_RX_MPDU_RES_STATUS_CRC_OK)),
            Err(RxDrop::BadStatus)
        );
        assert_eq!(
            parse_mpdu(&mpdu(&beacon[..20], 0, ok)),
            Err(RxDrop::FrameTooShort)
        );
        let mut cut = mpdu(&beacon, 0, ok);
        cut.truncate(60);
        assert_eq!(parse_mpdu(&cut), Err(RxDrop::FrameLongerThanPacket));
        // Padding flagged on a frame too short to hold it.
        assert_eq!(
            parse_mpdu(&mpdu(&beacon[..24], IWX_RX_MPDU_MFLG2_PAD as u8, ok)),
            Err(RxDrop::FrameTooShort)
        );
    }
}
