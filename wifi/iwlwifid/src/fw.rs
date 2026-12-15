//! The firmware file (`iwlwifi-*.ucode`): a header followed by type-length-value records.
//!
//! Follows iwx_read_firmware of OpenBSD's if_iwx.c, including what it refuses. Nothing here touches
//! the card.

use std::fmt;
use std::ops::Range;

use crate::reg::*;

/// if_iwx.c: IWX_DEFAULT_SCAN_CHANNELS, IWX_MAX_SCAN_CHANNELS.
const DEFAULT_SCAN_CHANNELS: u32 = 40;
const MAX_SCAN_CHANNELS: u32 = 67;
/// if_iwx.c: IWX_FW_ADDR_CACHE_CONTROL.
const FW_ADDR_CACHE_CONTROL: u32 = 0xC000_0000;
/// sizeof(struct iwx_tlv_ucode_header): zero, magic, human_readable[64], ver, build, ignore.
const UCODE_HEADER_LEN: usize = 88;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FwError {
    /// Not a TLV firmware file.
    Invalid,
    /// A record the reference refuses, with its type.
    Parse { tlv_type: u32, reason: &'static str },
}

impl fmt::Display for FwError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FwError::Invalid => write!(f, "invalid firmware file"),
            FwError::Parse { tlv_type, reason } => {
                write!(f, "firmware parse error, section type {tlv_type}: {reason}")
            }
        }
    }
}

/// One piece of a firmware image: where it goes in the card's memory and where its bytes are in
/// the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub devoff: u32,
    pub data: Range<usize>,
}

/// struct iwx_fw_cmd_version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CmdVersion {
    pub cmd: u8,
    pub group: u8,
    pub cmd_ver: u8,
    pub notif_ver: u8,
}

/// struct iwx_tlv_calib_ctrl.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CalibCtrl {
    pub flow_trigger: u32,
    pub event_trigger: u32,
}

/// The sections of one image as the card wants them: the first processor's, the second's, and
/// the paging memory (iwx_init_fw_sec).
#[derive(Debug)]
pub struct ImageLayout<'a> {
    pub lmac: &'a [Section],
    pub umac: &'a [Section],
    pub paging: &'a [Section],
}

pub struct Firmware {
    raw: Vec<u8>,
    pub human_readable: String,
    pub version: String,
    pub capaflags: u32,
    pub max_probe_len: u32,
    pub n_scan_channels: u32,
    pub phy_config: u32,
    ucode_api: [u32; (IWX_NUM_UCODE_TLV_API as usize).div_ceil(32)],
    enabled_capa: [u32; (IWX_NUM_UCODE_TLV_CAPA as usize).div_ceil(32)],
    pub cmd_versions: Vec<CmdVersion>,
    pub sects: [Vec<Section>; IWX_UCODE_TYPE_MAX as usize],
    pub default_calib: [CalibCtrl; IWX_UCODE_TYPE_MAX as usize],
    pub umac_error_event_table: u32,
    pub lmac_error_event_table: u32,
    pub error_event_table_tlv_status: u32,
    /// The file names a debug destination (IWX_UCODE_TLV_FW_DBG_DEST). The driver does not
    /// apply one yet.
    pub has_dbg_dest: bool,
    /// Every record type met, with how many of it: for the log and the tests.
    pub tlv_counts: Vec<(u32, u32)>,
}

fn le32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

/// iwx_fw_version_str.
fn version_str(major: u32, minor: u32, api: u32) -> String {
    if major >= 35 {
        format!("{major}.{minor:08x}.{api}")
    } else {
        format!("{major}.{minor}.{api}")
    }
}

impl Firmware {
    pub fn parse(raw: Vec<u8>) -> Result<Firmware, FwError> {
        if raw.len() < UCODE_HEADER_LEN
            || le32(&raw, 0) != 0
            || le32(&raw, 4) != IWX_TLV_UCODE_MAGIC
        {
            return Err(FwError::Invalid);
        }
        let human = &raw[8..72];
        let human_end = human.iter().position(|&b| b == 0).unwrap_or(human.len());
        let ver = le32(&raw, 72);

        let mut fw = Firmware {
            human_readable: String::from_utf8_lossy(&human[..human_end]).into_owned(),
            version: version_str(
                (ver & 0xFF00_0000) >> 24,
                (ver & 0x00FF_0000) >> 16,
                (ver & 0x0000_FF00) >> 8,
            ),
            capaflags: 0,
            max_probe_len: 0,
            n_scan_channels: DEFAULT_SCAN_CHANNELS,
            phy_config: 0,
            ucode_api: Default::default(),
            enabled_capa: Default::default(),
            cmd_versions: Vec::new(),
            sects: Default::default(),
            default_calib: Default::default(),
            umac_error_event_table: 0,
            lmac_error_event_table: 0,
            error_event_table_tlv_status: 0,
            has_dbg_dest: false,
            tlv_counts: Vec::new(),
            raw: Vec::new(),
        };

        let mut at = UCODE_HEADER_LEN;
        let mut len = raw.len() - UCODE_HEADER_LEN;
        while len >= 8 {
            let tlv_type = le32(&raw, at);
            let tlv_len = le32(&raw, at + 4) as usize;
            len -= 8;
            at += 8;
            let err = |reason| FwError::Parse { tlv_type, reason };
            if len < tlv_len {
                return Err(err("firmware too short"));
            }
            let data = &raw[at..at + tlv_len];
            match fw.tlv_counts.iter_mut().find(|(t, _)| *t == tlv_type) {
                Some((_, count)) => *count += 1,
                None => fw.tlv_counts.push((tlv_type, 1)),
            }

            match tlv_type {
                IWX_UCODE_TLV_PROBE_MAX_LEN => {
                    if tlv_len < 4 {
                        return Err(err("short"));
                    }
                    fw.max_probe_len = le32(data, 0);
                    if fw.max_probe_len > IWX_SCAN_OFFLOAD_PROBE_REQ_SIZE {
                        return Err(err("probe length too large"));
                    }
                }
                IWX_UCODE_TLV_PAN => {
                    if tlv_len != 0 {
                        return Err(err("length"));
                    }
                    fw.capaflags |= IWX_UCODE_TLV_FLAGS_PAN;
                }
                IWX_UCODE_TLV_FLAGS => {
                    if tlv_len < 4 {
                        return Err(err("short"));
                    }
                    // Only the first word, as the reference (and Linux) do.
                    fw.capaflags = le32(data, 0);
                }
                IWX_UCODE_TLV_CSCHEME => {
                    // iwx_store_cscheme: a count and that many entries of 13 bytes (struct
                    // iwx_fw_cipher_scheme); nothing is kept.
                    if tlv_len < 1 || tlv_len < 1 + usize::from(data[0]) * 13 {
                        return Err(err("cipher scheme list"));
                    }
                }
                IWX_UCODE_TLV_NUM_OF_CPU => {
                    if tlv_len != 4 {
                        return Err(err("length"));
                    }
                    let num_cpu = le32(data, 0);
                    if !(1..=2).contains(&num_cpu) {
                        return Err(err("number of processors"));
                    }
                }
                IWX_UCODE_TLV_SEC_RT => fw
                    .store_section(IWX_UCODE_TYPE_REGULAR, data, at)
                    .map_err(err)?,
                IWX_UCODE_TLV_SEC_INIT => fw
                    .store_section(IWX_UCODE_TYPE_INIT, data, at)
                    .map_err(err)?,
                IWX_UCODE_TLV_SEC_WOWLAN => fw
                    .store_section(IWX_UCODE_TYPE_WOW, data, at)
                    .map_err(err)?,
                IWX_UCODE_TLV_DEF_CALIB => {
                    // struct iwx_tlv_calib_data: ucode_type, flow_trigger, event_trigger.
                    if tlv_len != 12 {
                        return Err(err("length"));
                    }
                    let ucode_type = le32(data, 0);
                    if ucode_type >= IWX_UCODE_TYPE_MAX {
                        return Err(err("image type"));
                    }
                    fw.default_calib[ucode_type as usize] = CalibCtrl {
                        flow_trigger: le32(data, 4),
                        event_trigger: le32(data, 8),
                    };
                }
                IWX_UCODE_TLV_PHY_SKU => {
                    if tlv_len != 4 {
                        return Err(err("length"));
                    }
                    fw.phy_config = le32(data, 0);
                }
                IWX_UCODE_TLV_API_CHANGES_SET => {
                    if tlv_len != 8 {
                        return Err(err("length"));
                    }
                    let idx = le32(data, 0) as usize;
                    if idx >= fw.ucode_api.len() {
                        return Err(err("index"));
                    }
                    fw.ucode_api[idx] |= le32(data, 4);
                }
                IWX_UCODE_TLV_ENABLED_CAPABILITIES => {
                    if tlv_len != 8 {
                        return Err(err("length"));
                    }
                    let idx = le32(data, 0) as usize;
                    if idx >= fw.enabled_capa.len() {
                        return Err(err("index"));
                    }
                    fw.enabled_capa[idx] |= le32(data, 4);
                }
                IWX_UCODE_TLV_SDIO_ADMA_ADDR | IWX_UCODE_TLV_FW_GSCAN_CAPA => {}
                IWX_UCODE_TLV_SEC_RT_USNIFFER => fw
                    .store_section(IWX_UCODE_TYPE_REGULAR_USNIFFER, data, at)
                    .map_err(err)?,
                IWX_UCODE_TLV_PAGING => {
                    if tlv_len != 4 {
                        return Err(err("length"));
                    }
                }
                IWX_UCODE_TLV_N_SCAN_CHANNELS => {
                    if tlv_len != 4 {
                        return Err(err("length"));
                    }
                    fw.n_scan_channels = le32(data, 0);
                    if fw.n_scan_channels > MAX_SCAN_CHANNELS {
                        return Err(err("too many scan channels"));
                    }
                }
                IWX_UCODE_TLV_FW_VERSION => {
                    if tlv_len != 12 {
                        return Err(err("length"));
                    }
                    fw.version = version_str(le32(data, 0), le32(data, 4), le32(data, 8));
                }
                IWX_UCODE_TLV_FW_DBG_DEST => {
                    if tlv_len < 1 || data[0] != 0 {
                        return Err(err("debug destination version"));
                    }
                    fw.has_dbg_dest = true;
                }
                IWX_UCODE_TLV_FW_DBG_CONF => {}
                IWX_UCODE_TLV_UMAC_DEBUG_ADDRS => {
                    // struct iwx_umac_debug_addrs: error_info_addr, dbg_print_buff_addr.
                    if tlv_len != 8 {
                        return Err(err("length"));
                    }
                    fw.umac_error_event_table = le32(data, 0) & !FW_ADDR_CACHE_CONTROL;
                    fw.error_event_table_tlv_status |= IWX_ERROR_EVENT_TABLE_UMAC;
                }
                IWX_UCODE_TLV_LMAC_DEBUG_ADDRS => {
                    // struct iwx_lmac_debug_addrs: eight words, the first is the error table.
                    if tlv_len != 32 {
                        return Err(err("length"));
                    }
                    fw.lmac_error_event_table = le32(data, 0) & !FW_ADDR_CACHE_CONTROL;
                    fw.error_event_table_tlv_status |= IWX_ERROR_EVENT_TABLE_LMAC1;
                }
                IWX_UCODE_TLV_FW_MEM_SEG => {}
                // The image loader of the AX210 and later; the AX200 does not use it.
                IWX_UCODE_TLV_IML => {}
                IWX_UCODE_TLV_CMD_VERSIONS => {
                    let usable = tlv_len / 4 * 4;
                    if !fw.cmd_versions.is_empty() {
                        return Err(err("second command version table"));
                    }
                    if usable > IWX_MAX_FW_CMD_VERSIONS as usize * 4 {
                        return Err(err("command version table too large"));
                    }
                    fw.cmd_versions = data[..usable]
                        .chunks_exact(4)
                        .map(|e| CmdVersion {
                            cmd: e[0],
                            group: e[1],
                            cmd_ver: e[2],
                            notif_ver: e[3],
                        })
                        .collect();
                }
                IWX_UCODE_TLV_FW_RECOVERY_INFO => {}
                // Platform data of the AX210 and later.
                IWX_UCODE_TLV_PNVM_DATA => {}
                IWX_UCODE_TLV_FW_FSEQ_VERSION
                | IWX_UCODE_TLV_PHY_INTEGRATION_VERSION
                | IWX_UCODE_TLV_FW_NUM_STATIONS
                | IWX_UCODE_TLV_FW_NUM_BEACONS => {}
                // Undocumented records the reference lists by number, image by image.
                58 | 0x1000003 | 0x1000004 | 0x1000000 | 0x1000002 => {}
                IWX_UCODE_TLV_TYPE_DEBUG_INFO
                | IWX_UCODE_TLV_TYPE_BUFFER_ALLOCATION
                | IWX_UCODE_TLV_TYPE_HCMD
                | IWX_UCODE_TLV_TYPE_REGIONS
                | IWX_UCODE_TLV_TYPE_TRIGGERS
                | IWX_UCODE_TLV_TYPE_CONF_SET
                | IWX_UCODE_TLV_SEC_TABLE_ADDR
                | IWX_UCODE_TLV_D3_KEK_KCK_ADDR
                | IWX_UCODE_TLV_CURRENT_PC => {}
                0x100000b | 0x101 | 0x100000c | 65 | 69 | 1092 => {}
                _ => return Err(err("unknown record")),
            }

            // A missing padding at the very end of the file is let through.
            let padded = tlv_len.next_multiple_of(4);
            if padded > len {
                break;
            }
            len -= padded;
            at += padded;
        }

        fw.raw = raw;
        Ok(fw)
    }

    /// iwx_firmware_store_section: the first word is where the section goes, the rest is it.
    /// `at` is where the record's data starts in the file.
    fn store_section(
        &mut self,
        ucode_type: u32,
        data: &[u8],
        at: usize,
    ) -> Result<(), &'static str> {
        if data.len() < 4 {
            return Err("section too short");
        }
        let sects = &mut self.sects[ucode_type as usize];
        if sects.len() >= IWX_UCODE_SECT_MAX as usize {
            return Err("too many sections");
        }
        sects.push(Section {
            devoff: le32(data, 0),
            data: at + 4..at + data.len(),
        });
        Ok(())
    }

    pub fn section_data(&self, section: &Section) -> &[u8] {
        &self.raw[section.data.clone()]
    }

    /// isset(sc->sc_ucode_api, bit).
    pub fn has_api(&self, bit: u32) -> bool {
        self.ucode_api
            .get((bit / 32) as usize)
            .is_some_and(|word| word & (1 << (bit % 32)) != 0)
    }

    /// isset(sc->sc_enabled_capa, bit).
    pub fn has_capa(&self, bit: u32) -> bool {
        self.enabled_capa
            .get((bit / 32) as usize)
            .is_some_and(|word| word & (1 << (bit % 32)) != 0)
    }

    /// iwx_lookup_cmd_ver: the version of a command the firmware takes, or IWX_FW_CMD_VER_UNKNOWN.
    pub fn lookup_cmd_ver(&self, group: u32, cmd: u32) -> u8 {
        self.cmd_versions
            .iter()
            .find(|e| u32::from(e.group) == group && u32::from(e.cmd) == cmd)
            .map_or(IWX_FW_CMD_VER_UNKNOWN as u8, |e| e.cmd_ver)
    }

    /// iwx_lookup_notif_ver: the version of a notification (or response) the firmware sends.
    pub fn lookup_notif_ver(&self, group: u32, cmd: u32) -> u8 {
        self.cmd_versions
            .iter()
            .find(|e| u32::from(e.group) == group && u32::from(e.cmd) == cmd)
            .map_or(IWX_FW_CMD_VER_UNKNOWN as u8, |e| e.notif_ver)
    }

    /// iwx_get_num_sections and the counting of iwx_init_fw_sec: sections up to the first
    /// separator are the first processor's, up to the second the other's, the rest is paging.
    pub fn image_layout(&self, ucode_type: u32) -> ImageLayout<'_> {
        let sects = &self.sects[ucode_type as usize];
        let count_from = |start: usize| {
            sects
                .iter()
                .skip(start)
                .take_while(|s| {
                    s.devoff != IWX_CPU1_CPU2_SEPARATOR_SECTION
                        && s.devoff != IWX_PAGING_SEPARATOR_SECTION
                })
                .count()
        };
        let lmac_cnt = count_from(0);
        let umac_start = (lmac_cnt + 1).min(sects.len());
        let umac_cnt = count_from(umac_start);
        let paging_start = (lmac_cnt + umac_cnt + 2).min(sects.len());
        let paging_cnt = count_from(paging_start);
        ImageLayout {
            lmac: &sects[..lmac_cnt],
            umac: &sects[umac_start..umac_start + umac_cnt],
            paging: &sects[paging_start..paging_start + paging_cnt],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real_firmware() -> Firmware {
        let path = std::env::var("IWLWIFI_UCODE").unwrap_or_else(|_| {
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../../firmware/iwlwifi-cc-a0-77.ucode").into()
        });
        let raw =
            std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e} (set IWLWIFI_UCODE)"));
        Firmware::parse(raw).expect("the firmware file parses")
    }

    #[test]
    fn rejects_what_is_not_firmware() {
        assert_eq!(Firmware::parse(vec![0; 16]).err(), Some(FwError::Invalid));
        let mut raw = vec![0u8; UCODE_HEADER_LEN];
        raw[4..8].copy_from_slice(&IWX_TLV_UCODE_MAGIC.to_le_bytes());
        assert!(Firmware::parse(raw.clone()).is_ok());
        // A record of a type nobody knows.
        raw.extend_from_slice(&0x7777u32.to_le_bytes());
        raw.extend_from_slice(&0u32.to_le_bytes());
        assert!(matches!(
            Firmware::parse(raw),
            Err(FwError::Parse {
                tlv_type: 0x7777,
                ..
            })
        ));
    }

    #[test]
    fn a_record_longer_than_the_file_is_refused() {
        let mut raw = vec![0u8; UCODE_HEADER_LEN];
        raw[4..8].copy_from_slice(&IWX_TLV_UCODE_MAGIC.to_le_bytes());
        raw.extend_from_slice(&IWX_UCODE_TLV_PHY_SKU.to_le_bytes());
        raw.extend_from_slice(&400u32.to_le_bytes());
        raw.extend_from_slice(&[0; 4]);
        assert!(matches!(
            Firmware::parse(raw),
            Err(FwError::Parse {
                reason: "firmware too short",
                ..
            })
        ));
    }

    #[test]
    fn the_real_firmware_file() {
        let fw = real_firmware();
        println!("firmware {} ({})", fw.version, fw.human_readable);
        println!(
            "flags {:#x}, phy config {:#x}, probe length {}, scan channels {}",
            fw.capaflags, fw.phy_config, fw.max_probe_len, fw.n_scan_channels
        );
        println!("records by type: {:?}", fw.tlv_counts);
        for (name, ucode_type) in [
            ("regular", IWX_UCODE_TYPE_REGULAR),
            ("init", IWX_UCODE_TYPE_INIT),
            ("wowlan", IWX_UCODE_TYPE_WOW),
            ("usniffer", IWX_UCODE_TYPE_REGULAR_USNIFFER),
        ] {
            let layout = fw.image_layout(ucode_type);
            println!(
                "{name} image: {} sections, lmac {} umac {} paging {}",
                fw.sects[ucode_type as usize].len(),
                layout.lmac.len(),
                layout.umac.len(),
                layout.paging.len()
            );
            for (part, sections) in [
                ("lmac", layout.lmac),
                ("umac", layout.umac),
                ("paging", layout.paging),
            ] {
                for s in sections {
                    println!("  {part} at {:#010x}, {} bytes", s.devoff, s.data.len());
                }
            }
        }
        let bits =
            |has: &dyn Fn(u32) -> bool, n: u32| (0..n).filter(|&b| has(b)).collect::<Vec<_>>();
        println!(
            "api bits {:?}",
            bits(&|b| fw.has_api(b), IWX_NUM_UCODE_TLV_API)
        );
        println!(
            "capability bits {:?}",
            bits(&|b| fw.has_capa(b), IWX_NUM_UCODE_TLV_CAPA)
        );
        println!(
            "error tables: lmac {:#x} umac {:#x} (status {:#x})",
            fw.lmac_error_event_table, fw.umac_error_event_table, fw.error_event_table_tlv_status
        );
        println!("{} command versions:", fw.cmd_versions.len());
        for e in &fw.cmd_versions {
            println!(
                "  group {:#04x} cmd {:#04x}: command v{} notification v{}",
                e.group, e.cmd, e.cmd_ver, e.notif_ver
            );
        }

        assert_eq!(fw.version, "77.563a6e92.0");
        assert_eq!(fw.human_readable, "release/core74::563a6e92");
        assert_eq!(fw.max_probe_len, 512);
        assert_eq!(fw.n_scan_channels, 67);
        assert!(!fw.has_dbg_dest);

        // The regular image: 14 sections, a separator, 15, a separator, 19 of paging.
        let layout = fw.image_layout(IWX_UCODE_TYPE_REGULAR);
        assert_eq!(fw.sects[IWX_UCODE_TYPE_REGULAR as usize].len(), 50);
        assert_eq!(
            (layout.lmac.len(), layout.umac.len(), layout.paging.len()),
            (14, 15, 19)
        );
        assert_eq!(layout.lmac[0].devoff, 0x0043_3000);
        assert_eq!(layout.lmac[0].data.len(), 1660 - 4);
        assert_eq!(layout.umac[0].devoff, 0x8043_3000);
        assert_eq!(layout.paging[1].devoff, 0x0100_0000);
        assert!(layout.lmac.len() <= IWX_MAX_DRAM_ENTRY as usize);
        assert!(layout.paging.len() <= IWX_MAX_DRAM_ENTRY as usize);

        // What the driver's choices hang on.
        assert_eq!(fw.lookup_cmd_ver(IWX_LONG_GROUP, IWX_SCAN_REQ_UMAC), 15);
        assert_eq!(fw.lookup_cmd_ver(IWX_LONG_GROUP, IWX_SCAN_CFG_CMD), 5);
        assert_eq!(fw.lookup_notif_ver(IWX_LEGACY_GROUP, IWX_ALIVE), 6);
        assert_eq!(fw.lookup_notif_ver(IWX_LONG_GROUP, IWX_TX_CMD), 7);
        assert_eq!(fw.lookup_notif_ver(IWX_LONG_GROUP, IWX_MCC_UPDATE_CMD), 5);
        assert_eq!(fw.lookup_cmd_ver(0x7f, 0x7f), IWX_FW_CMD_VER_UNKNOWN as u8);
        assert!(fw.has_api(IWX_UCODE_TLV_API_REGULATORY_NVM_INFO));
        assert!(fw.has_api(IWX_UCODE_TLV_API_REDUCED_SCAN_CONFIG));
        assert!(fw.has_api(IWX_UCODE_TLV_API_SCAN_EXT_CHAN_VER));
        assert!(fw.has_capa(IWX_UCODE_TLV_CAPA_LAR_SUPPORT));
        assert!(fw.has_capa(IWX_UCODE_TLV_CAPA_DS_PARAM_SET_IE_SUPPORT));
        assert!(fw.has_capa(IWX_UCODE_TLV_CAPA_CT_KILL_BY_FW));
        assert!(!fw.has_capa(IWX_UCODE_TLV_CAPA_DQA_SUPPORT));
        assert_eq!(fw.section_data(&layout.lmac[0]).len(), 1656);
        assert_ne!(fw.lmac_error_event_table, 0);
        assert_ne!(fw.umac_error_event_table, 0);
    }
}
