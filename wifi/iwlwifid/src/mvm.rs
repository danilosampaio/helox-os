//! What the driver says to the firmware and what it makes of the firmware's packets: starting
//! the firmware, reading the card's data, configuring it, and scanning.
//!
//! Follows OpenBSD's if_iwx.c (iwx_preinit, iwx_init, iwx_init_hw, iwx_run_init_mvm_ucode,
//! iwx_rx_pkt, the iwx_umac_scan functions); each function here names the one it follows. Joining
//! a network and carrying its traffic, which the reference shares with net80211, is in `sta`.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use crate::api::{self, wide_id, ChannelMap, NvmData, ScanMode, ScanSetup};
use crate::fw::Firmware;
use crate::reg::*;
use crate::sta::Station;
use crate::trans::{Error, Packet, Result, Trans};
use crate::wifi::{self, mac, BssTable};

/// How a scan looks for networks: asking any network to answer where the card may transmit, and
/// listening everywhere. `ScanMode::Passive` is what the reference does with no network chosen;
/// both were tried on an AX200 and both find the networks of both bands.
const SCAN_MODE: ScanMode<'static> = ScanMode::ActiveWildcard;
/// iwx_attach sets IEEE80211_F_PMGTON, so that the reference asks for power saving (level 3)
/// in iwx_init_hw and iwx_run. Left off here until the driver has proved itself without it.
pub(crate) const POWER_SAVE: bool = false;
const SCAN_INTERVAL: Duration = Duration::from_secs(30);
/// A scan of both bands takes a few seconds; one that says nothing for this long is given up.
const SCAN_TIMEOUT: Duration = Duration::from_secs(20);
/// How many of the networks a scan heard are listed in the log.
const SCAN_LOG_MAX: usize = 32;
const RESTART_DELAY: Duration = Duration::from_secs(5);
const MAX_RESTARTS: u32 = 3;

pub struct Mvm {
    pub trans: Trans,
    fw: Firmware,
    /// sc_uc.uc_intr, uc_ok: the firmware said ALIVE, and said it was well.
    uc_intr: bool,
    uc_ok: bool,
    /// sc_init_complete.
    init_complete: u32,
    sku_id: [u32; 3],
    /// iwx_preinit ran: the card's data is known.
    attached: bool,
    pub nvm: NvmData,
    pub(crate) channels: ChannelMap,
    /// sc_rate_n_flags_version.
    pub rate_n_flags_version: u8,
    /// The firmware is up and configured.
    pub(crate) running: bool,
    /// IWX_FLAG_SCANNING, with when the scan began.
    pub(crate) scanning: Option<Instant>,
    /// The networks heard, in scans and since.
    pub bss: BssTable,
    /// The access points heard in the scan under way.
    scan_heard: BTreeSet<[u8; 6]>,
    pub(crate) scan_frames: u32,
    scan_count: u32,
    next_scan: Instant,
    restart_at: Option<Instant>,
    restarts: u32,
    /// For the log: how often the driver was woken by the card's interrupt.
    pub irq_events: u64,
    /// The network joined or being joined, and what there is to do about it.
    pub(crate) st: Station,
}

impl Mvm {
    pub fn new(trans: Trans, fw: Firmware, st: Station) -> Mvm {
        Mvm {
            trans,
            fw,
            uc_intr: false,
            uc_ok: false,
            init_complete: 0,
            sku_id: [0; 3],
            attached: false,
            nvm: NvmData::default(),
            channels: ChannelMap::default(),
            rate_n_flags_version: 1,
            running: false,
            scanning: None,
            bss: BssTable::default(),
            scan_heard: BTreeSet::new(),
            scan_frames: 0,
            scan_count: 0,
            next_scan: Instant::now(),
            restart_at: None,
            restarts: 0,
            irq_events: 0,
            st,
        }
    }

    pub(crate) fn fw(&self) -> &Firmware {
        &self.fw
    }

    // ---- Waiting, without interrupts having to arrive ----

    /// Hands every packet the transport has queued to `rx_pkt`.
    fn dispatch(&mut self) {
        while let Some(packet) = self.trans.next_packet() {
            self.rx_pkt(packet);
        }
    }

    /// Looks at the card and handles what it has to say. For the interrupt and for the clock.
    pub fn poll(&mut self) {
        self.trans.intr();
        self.dispatch();
    }

    /// What tsleep_nsec is to the reference: handles the card's packets until the condition
    /// holds, the firmware dies or the time is up.
    pub(crate) fn wait(
        &mut self,
        timeout: Duration,
        what: &'static str,
        cond: impl Fn(&Mvm) -> bool,
    ) -> Result<()> {
        let start = Instant::now();
        loop {
            self.poll();
            if cond(self) {
                return Ok(());
            }
            if self.trans.fatal() {
                return Err(Error::Dead);
            }
            if start.elapsed() > timeout {
                return Err(Error::Timeout(what));
            }
            std::thread::yield_now();
        }
    }

    /// iwx_send_cmd_pdu: a command, waiting for the firmware to take it.
    pub(crate) fn cmd(&mut self, id: u32, payload: &[u8]) -> Result<()> {
        let result = self.trans.send_cmd(id, 0, payload).map(|_| ());
        self.dispatch();
        result
    }

    /// A command whose answer is wanted.
    pub(crate) fn cmd_resp(&mut self, id: u32, payload: &[u8]) -> Result<Packet> {
        let result = self.trans.send_cmd(id, IWX_CMD_WANT_RESP, payload);
        self.dispatch();
        result?.ok_or(Error::CmdFailed(id))
    }

    // ---- Starting the firmware ----

    /// iwx_load_ucode_wait_alive with iwx_load_firmware (iwx_read_firmware was done at start).
    fn load_ucode_wait_alive(&mut self) -> Result<()> {
        self.uc_intr = false;
        self.uc_ok = false;

        self.trans
            .start_fw(&self.fw)
            .inspect_err(|_| log::error!("could not init context info"))?;

        // Wait for the firmware to load.
        let waited = self.wait(Duration::from_secs(1), "the firmware's ALIVE", |m| {
            m.uc_intr
        });
        if waited.is_err() || !self.uc_ok {
            log::error!(
                "could not load firmware: {}",
                match waited {
                    Err(error) => error.to_string(),
                    Ok(()) => "the firmware says it is not well".to_string(),
                }
            );
            if !self.trans.fatal() {
                self.trans.dump_boot_state();
                self.trans.nic_error();
            }
            return Err(waited.err().unwrap_or(Error::Invalid("ALIVE status")));
        }

        self.post_alive();
        Ok(())
    }

    /// iwx_post_alive.
    fn post_alive(&mut self) {
        self.trans.ict_reset();

        let txcmd_ver = self.fw.lookup_notif_ver(IWX_LONG_GROUP, IWX_TX_CMD);
        self.rate_n_flags_version =
            if u32::from(txcmd_ver) != IWX_FW_CMD_VER_UNKNOWN && txcmd_ver > 6 {
                2
            } else {
                1
            };
    }

    /// iwx_run_init_mvm_ucode.
    fn run_init_mvm_ucode(&mut self, readnvm: bool) -> Result<()> {
        if self.trans.rfkill() && !readnvm {
            log::error!("radio is disabled by hardware switch");
            return Err(Error::RfKill);
        }

        self.init_complete = 0;
        self.load_ucode_wait_alive()
            .inspect_err(|_| log::error!("failed to load init firmware"))?;

        // The init config command marks that NVM access commands follow.
        let init_cfg = api::InitExtendedCfgCmd {
            init_flags: IWX_INIT_NVM,
        };
        self.cmd(
            wide_id(IWX_SYSTEM_GROUP, IWX_INIT_EXTENDED_CFG_CMD),
            api::bytes_of(&init_cfg),
        )?;

        let nvm_complete = api::ReservedWordCmd { reserved: 0 };
        self.cmd(
            wide_id(IWX_REGULATORY_AND_NVM_GROUP, IWX_NVM_ACCESS_COMPLETE),
            api::bytes_of(&nvm_complete),
        )?;

        // Wait for the init complete notification from the firmware.
        self.wait(
            Duration::from_secs(2),
            "the firmware's INIT_COMPLETE",
            |m| m.init_complete & IWX_INIT_COMPLETE == IWX_INIT_COMPLETE,
        )?;

        if readnvm {
            self.nvm_get()
                .inspect_err(|_| log::error!("failed to read nvm"))?;
        }

        // The reference turns the newer "MLD" commands on only for cards after the AX210,
        // though this firmware also claims them; the AX200 never uses them.
        Ok(())
    }

    /// iwx_nvm_get: what the card is, from the firmware, and its address, from its registers.
    fn nvm_get(&mut self) -> Result<()> {
        // The answer's layout went from version 3 to 4 with this bit; the firmware has it.
        if !self.fw.has_api(IWX_UCODE_TLV_API_REGULATORY_NVM_INFO) {
            return Err(Error::Unsupported("NVM information before version 4"));
        }
        let cmd = api::ReservedWordCmd { reserved: 0 };
        let resp = self.cmd_resp(
            wide_id(IWX_REGULATORY_AND_NVM_GROUP, IWX_NVM_GET_INFO),
            api::bytes_of(&cmd),
        )?;
        if resp.data.len() != std::mem::size_of::<api::NvmGetInfoRsp>() {
            log::error!(
                "NVM information of {} bytes, expected {}",
                resp.data.len(),
                std::mem::size_of::<api::NvmGetInfoRsp>()
            );
            return Err(Error::Invalid("size of the NVM information"));
        }
        let rsp: api::NvmGetInfoRsp = api::read(&resp.data).unwrap();

        let hw_addr = self.trans.mac_addr_from_csr();
        if !api::is_valid_mac_addr(&hw_addr) {
            log::error!("no valid mac address was found");
            return Err(Error::Invalid("mac address"));
        }

        self.nvm = NvmData::from_rsp(&rsp, self.fw.has_capa(IWX_UCODE_TLV_CAPA_LAR_SUPPORT));
        self.nvm.hw_addr = hw_addr;

        let profile = rsp.channel_profile;
        self.channels = ChannelMap::default();
        self.channels
            .init(&profile, self.nvm.sku_cap_band_52ghz_enable);
        Ok(())
    }

    /// iwx_preinit and the logging of iwx_attach: starts the firmware once to learn about the card.
    pub fn preinit(&mut self) -> Result<()> {
        self.trans
            .prepare_card_hw()
            .inspect_err(|_| log::error!("could not initialize hardware"))?;
        if self.attached {
            return Ok(());
        }

        self.trans
            .start_hw()
            .inspect_err(|_| log::error!("could not initialize hardware"))?;

        let result = self.run_init_mvm_ucode(true);
        self.stop_device();
        result?;

        self.attached = true;
        log::info!(
            "hw rev {:#x}, fw {}, address {}",
            self.trans.hw_rev & IWX_CSR_HW_REV_TYPE_MSK,
            self.fw.version,
            mac(&self.nvm.hw_addr)
        );
        let nvm = &self.nvm;
        log::info!(
            "nvm version {:#x}: 2.4GHz {} 5GHz {} 11n {} 11ac {} 11ax {} mimo {} antennas tx {:#x} rx {:#x} lar {}",
            nvm.nvm_version,
            nvm.sku_cap_band_24ghz_enable,
            nvm.sku_cap_band_52ghz_enable,
            nvm.sku_cap_11n_enable,
            nvm.sku_cap_11ac_enable,
            nvm.sku_cap_11ax_enable,
            !nvm.sku_cap_mimo_disable,
            nvm.valid_tx_ant,
            nvm.valid_rx_ant,
            nvm.lar_enabled
        );
        self.log_channels();
        Ok(())
    }

    fn log_channels(&self) {
        let list = |passive: bool| {
            self.channels
                .iter()
                .filter(|c| c.passive() == passive)
                .map(|c| c.number.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        };
        log::info!("channels to transmit on: {}", list(false));
        log::info!("channels to listen on only: {}", list(true));
    }

    // ---- Configuring the firmware (iwx_init_hw and what it calls) ----

    fn valid_tx_ant(&self) -> u8 {
        api::fw_valid_tx_ant(self.fw.phy_config, self.nvm.valid_tx_ant)
    }

    pub(crate) fn valid_rx_ant(&self) -> u8 {
        api::fw_valid_rx_ant(self.fw.phy_config, self.nvm.valid_rx_ant)
    }

    /// iwx_send_tx_ant_cfg.
    fn send_tx_ant_cfg(&mut self) -> Result<()> {
        let cmd = api::TxAntCfgCmd {
            valid: u32::from(self.valid_tx_ant()),
        };
        self.cmd(IWX_TX_ANT_CONFIGURATION_CMD, api::bytes_of(&cmd))
    }

    /// iwx_send_bt_init_conf.
    fn send_bt_init_conf(&mut self) -> Result<()> {
        let cmd = api::BtCoexCmd {
            mode: IWX_BT_COEX_WIFI,
            enabled_modules: 0,
        };
        self.cmd(IWX_BT_CONFIG, api::bytes_of(&cmd))
    }

    /// iwx_send_soc_conf.
    fn send_soc_conf(&mut self) -> Result<()> {
        let cfg = self.trans.cfg;
        let mut flags = 0;
        if !cfg.integrated {
            // VER_1: the value is an integer; in VER_2 a bitmask. The same for these two.
            flags = IWX_SOC_CONFIG_CMD_FLAGS_DISCRETE;
        } else {
            if cfg.ltr_delay != IWX_SOC_FLAGS_LTR_APPLY_DELAY_NONE {
                flags |= cfg.ltr_delay & IWX_SOC_FLAGS_LTR_APPLY_DELAY_MASK;
            }
            let scan_cmd_ver = u32::from(self.fw.lookup_cmd_ver(IWX_LONG_GROUP, IWX_SCAN_REQ_UMAC));
            if scan_cmd_ver != IWX_FW_CMD_VER_UNKNOWN && scan_cmd_ver >= 2 && cfg.low_latency_xtal {
                flags |= IWX_SOC_CONFIG_CMD_FLAGS_LOW_LATENCY;
            }
        }
        let cmd = api::SocConfigurationCmd {
            flags,
            latency: cfg.xtal_latency,
        };
        self.cmd(
            api::cmd_id(IWX_SOC_CONFIGURATION_CMD, IWX_SYSTEM_GROUP, 0),
            api::bytes_of(&cmd),
        )
        .inspect_err(|error| log::error!("failed to set soc latency: {error}"))
    }

    /// iwx_send_dqa_cmd.
    fn send_dqa_cmd(&mut self) -> Result<()> {
        let cmd = api::DqaEnableCmd {
            cmd_queue: IWX_DQA_CMD_QUEUE,
        };
        self.cmd(
            api::cmd_id(IWX_DQA_ENABLE_CMD, IWX_DATA_PATH_GROUP, 0),
            api::bytes_of(&cmd),
        )
    }

    /// iwx_config_ltr.
    fn config_ltr(&mut self) -> Result<()> {
        if !self.trans.ltr_enabled {
            return Ok(());
        }
        let mut cmd: api::LtrConfigCmd = api::zeroed();
        cmd.flags = IWX_LTR_CFG_FLAG_FEATURE_ENABLE;
        self.cmd(IWX_LTR_CONFIG, api::bytes_of(&cmd))
    }

    /// iwx_send_temp_report_ths_cmd: an empty command gives the firmware the responsibility for
    /// stopping at a critical temperature.
    fn send_temp_report_ths_cmd(&mut self) -> Result<()> {
        let cmd: api::TempReportThsCmd = api::zeroed();
        self.cmd(
            wide_id(IWX_PHY_OPS_GROUP, IWX_TEMP_REPORTING_THRESHOLDS_CMD),
            api::bytes_of(&cmd),
        )
        .inspect_err(|error| log::error!("TEMP_REPORT_THS_CMD command failed ({error})"))
    }

    /// iwx_set_pslevel, as far as it goes with no network joined: the card-wide power command.
    fn set_pslevel(&mut self, level: u32) -> Result<()> {
        let mut cmd: api::DevicePowerCmd = api::zeroed();
        if level != 0 {
            cmd.flags = IWX_DEVICE_POWER_FLAGS_POWER_SAVE_ENA_MSK as u16;
        }
        self.cmd(IWX_POWER_TABLE_CMD, api::bytes_of(&cmd))
    }

    /// iwx_send_update_mcc_cmd: asks the firmware which country's rules it applies; the answer
    /// brings the channels' flags under those rules.
    fn send_update_mcc_cmd(&mut self, alpha2: &[u8; 2]) -> Result<()> {
        let resp_version = self.fw.lookup_notif_ver(IWX_LONG_GROUP, IWX_MCC_UPDATE_CMD);
        if resp_version >= 8 {
            log::error!("unsupported MCC update command response version {resp_version}");
            return Err(Error::Unsupported("MCC update response version"));
        }

        let mut cmd: api::MccUpdateCmd = api::zeroed();
        cmd.mcc = u16::from(alpha2[0]) << 8 | u16::from(alpha2[1]);
        cmd.source_id = if self.fw.has_api(IWX_UCODE_TLV_API_WIFI_MCC_UPDATE)
            || self.fw.has_capa(IWX_UCODE_TLV_CAPA_LAR_MULTI_MCC)
        {
            IWX_MCC_SOURCE_GET_CURRENT as u8
        } else {
            IWX_MCC_SOURCE_OLD_FW as u8
        };

        let resp = self.cmd_resp(IWX_MCC_UPDATE_CMD, api::bytes_of(&cmd))?;
        // With or without IWX_UCODE_TLV_CAPA_MCC_UPDATE_11AX_SUPPORT the answer has one layout.
        let hdr: api::MccUpdateResp =
            api::read(&resp.data).ok_or(Error::Invalid("MCC update response"))?;
        let hdr_len = std::mem::size_of::<api::MccUpdateResp>();
        let n_channels = hdr.n_channels as usize;
        if resp.data.len() != hdr_len + n_channels * 4 {
            return Err(Error::Invalid("size of the MCC update response"));
        }
        let channels: Vec<u32> = resp.data[hdr_len..]
            .chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
            .collect();

        let mcc = hdr.mcc;
        log::info!(
            "regulatory domain '{}{}' ({:#x}), status {:#x}, source {}, {} channels",
            char::from((mcc >> 8) as u8),
            char::from(mcc as u8),
            mcc,
            { hdr.status },
            hdr.source_id,
            n_channels
        );

        // Update the channel map and with it the scan configuration.
        self.channels
            .init(&channels, self.nvm.sku_cap_band_52ghz_enable);
        Ok(())
    }

    /// iwx_config_umac_scan_reduced.
    fn config_umac_scan_reduced(&mut self) -> Result<()> {
        if !self.fw.has_api(IWX_UCODE_TLV_API_REDUCED_SCAN_CONFIG) {
            log::error!("firmware does not support reduced scan config");
            return Err(Error::Unsupported("full scan configuration"));
        }
        let mut scan_cfg: api::ScanConfig = api::zeroed();
        // From version 5 of the command the broadcast station is no longer named.
        let cmdver = u32::from(self.fw.lookup_cmd_ver(IWX_LONG_GROUP, IWX_SCAN_CFG_CMD));
        if cmdver == IWX_FW_CMD_VER_UNKNOWN || cmdver < 5 {
            scan_cfg.bcast_sta_id = 0xff;
        }
        scan_cfg.tx_chains = u32::from(self.valid_tx_ant());
        scan_cfg.rx_chains = u32::from(self.valid_rx_ant());
        self.cmd(
            api::cmd_id(IWX_SCAN_CFG_CMD, IWX_LONG_GROUP, 0),
            api::bytes_of(&scan_cfg),
        )
    }

    /// iwx_disable_beacon_filter.
    pub(crate) fn disable_beacon_filter(&mut self) -> Result<()> {
        let cmd: api::BeaconFilterCmd = api::zeroed();
        self.cmd(IWX_REPLY_BEACON_FILTERING_CMD, api::bytes_of(&cmd))
    }

    /// iwx_init_hw.
    fn init_hw(&mut self) -> Result<()> {
        self.run_init_mvm_ucode(false)?;

        if !self.trans.nic_lock() {
            return Err(Error::Busy);
        }
        let result = self.init_hw_locked();
        self.trans.nic_unlock();
        result
    }

    fn init_hw_locked(&mut self) -> Result<()> {
        self.send_tx_ant_cfg()
            .inspect_err(|error| log::error!("could not init tx ant config ({error})"))?;

        if self.trans.cfg.tx_with_siso_diversity {
            // iwx_send_phy_cfg_cmd is for cards that are not the AX200.
            return Err(Error::Unsupported("PHY configuration command"));
        }

        self.send_bt_init_conf()
            .inspect_err(|error| log::error!("could not init bt coex ({error})"))?;

        self.send_soc_conf()?;

        if self.fw.has_capa(IWX_UCODE_TLV_CAPA_DQA_SUPPORT) {
            self.send_dqa_cmd()?;
        }

        if let Err(error) = self.config_ltr() {
            log::error!("PCIe LTR configuration failed ({error})");
        }

        if self.fw.has_capa(IWX_UCODE_TLV_CAPA_CT_KILL_BY_FW) {
            self.send_temp_report_ths_cmd()?;
        }

        self.set_pslevel(if POWER_SAVE { 3 } else { 0 })
            .inspect_err(|error| log::error!("could not send power command ({error})"))?;

        if self.nvm.lar_enabled {
            self.send_update_mcc_cmd(b"ZZ")
                .inspect_err(|error| log::error!("could not init LAR ({error})"))?;
        }

        self.config_umac_scan_reduced()
            .inspect_err(|error| log::error!("could not configure scan ({error})"))?;

        self.disable_beacon_filter()
            .inspect_err(|error| log::error!("could not disable beacon filter ({error})"))
    }

    /// iwx_init up to where it asks net80211 to scan.
    pub fn init(&mut self) -> Result<()> {
        self.preinit()?;

        self.trans
            .start_hw()
            .inspect_err(|_| log::error!("could not initialize hardware"))?;

        if let Err(error) = self.init_hw() {
            self.stop_device();
            return Err(error);
        }
        self.running = true;
        log::info!(
            "firmware configured; {} channels to scan",
            self.channels.iter().count()
        );
        self.log_channels();
        Ok(())
    }

    /// iwx_stop_device and the state iwx_stop resets: the firmware is gone, and with it
    /// whatever network was joined.
    pub(crate) fn stop_device(&mut self) {
        self.trans.stop_device();
        self.running = false;
        self.scanning = None;
        self.card_stopped();
    }

    // ---- Scanning ----

    /// iwx_scan and iwx_initiate_scan: one scan of every channel.
    pub fn scan(&mut self) -> Result<()> {
        let version = self.fw.lookup_cmd_ver(IWX_LONG_GROUP, IWX_SCAN_REQ_UMAC);
        // The reference has two layouts: version 17's, and version 14's for every other version.
        // iwlwifi-cc-a0-77.ucode says 15, whose layout is 14's.
        if version == 17 {
            return Err(Error::Unsupported("scan request version 17"));
        }
        let cmd = api::build_scan_v14(&ScanSetup {
            channels: &self.channels,
            n_scan_channels: self.fw.n_scan_channels,
            ext_chan_ver: self.fw.has_api(IWX_UCODE_TLV_API_SCAN_EXT_CHAN_VER),
            myaddr: self.nvm.hw_addr,
            band_52ghz_enabled: self.nvm.sku_cap_band_52ghz_enable,
            ds_param_set_ie: self.fw.has_capa(IWX_UCODE_TLV_CAPA_DS_PARAM_SET_IE_SUPPORT),
            mode: SCAN_MODE,
        });

        self.scan_heard.clear();
        self.scan_frames = 0;
        self.scan_count = self.scan_count.wrapping_add(1);
        log::info!(
            "scan {}: {} channels, {:?}, command version {} (layout 14)",
            self.scan_count,
            { cmd.scan_params.channel_params.count },
            SCAN_MODE,
            version
        );
        // Frames may come before the command's answer is back.
        self.scanning = Some(Instant::now());
        self.cmd(
            api::cmd_id(IWX_SCAN_REQ_UMAC, IWX_LONG_GROUP, 0),
            api::bytes_of(&*cmd),
        )
        .inspect_err(|_| {
            log::error!("could not initiate scan");
            self.scanning = None;
        })
    }

    /// iwx_endscan, and in place of net80211's choosing among them, the list of networks.
    fn endscan(&mut self) {
        let Some(started) = self.scanning.take() else {
            return;
        };
        let mut heard: Vec<&wifi::Bss> = self
            .scan_heard
            .iter()
            .filter_map(|bssid| self.bss.get(bssid))
            .collect();
        heard.sort_by_key(|bss| std::cmp::Reverse(bss.signal_dbm));
        log::info!(
            "scan {} done in {} ms: {} networks from {} frames (so far {} interrupts, {} times with a cause)",
            self.scan_count,
            started.elapsed().as_millis(),
            heard.len(),
            self.scan_frames,
            self.irq_events,
            self.trans.intr_count
        );
        // The strongest are told; who sends beacons under many names does not fill the log.
        for bss in heard.into_iter().take(SCAN_LOG_MAX) {
            log::info!(
                "  {} ch {:3} {:4} dBm {:11} {}",
                mac(&bss.beacon.bssid),
                bss.channel(),
                bss.signal_dbm,
                bss.security().as_str(),
                wifi::ssid_for_log(&bss.beacon.ssid)
            );
        }
        self.next_scan = Instant::now() + SCAN_INTERVAL;
    }

    /// A beacon or an answer to a probe goes into the list of networks. Returns the access
    /// point's address if the frame was one.
    pub(crate) fn note_bss(&mut self, rx: &api::RxFrame) -> Option<[u8; 6]> {
        let bssid = self.bss.update(
            &rx.frame,
            rx.channel,
            rx.signal_dbm,
            rx.device_timestamp,
            Instant::now(),
        )?;
        if self.scanning.is_some() && self.scan_heard.len() < wifi::NETWORKS_MAX {
            self.scan_heard.insert(bssid);
        }
        Some(bssid)
    }

    /// iwx_rx_mpdu_mq: a frame the card received.
    fn rx_mpdu(&mut self, packet: &Packet) {
        match api::parse_mpdu(&packet.data) {
            Ok(rx) => {
                self.scan_frames = self.scan_frames.saturating_add(1);
                self.rx_frame(rx);
            }
            Err(drop) => log::debug!("received frame dropped: {drop:?}"),
        }
    }

    // ---- What the firmware sends (iwx_rx_pkt) ----

    fn rx_pkt(&mut self, packet: Packet) {
        let code = packet.code;
        if code == IWX_REPLY_RX_MPDU_CMD {
            self.rx_mpdu(&packet);
            return;
        }
        // A frame's fate is not a line each.
        if code == IWX_TX_CMD {
            self.rx_tx_cmd(&packet);
            return;
        }
        // Nor are the statistics the firmware sends ten times a second once a network is joined
        // (the second is one the reference calls undocumented), nor frames it heard but does not
        // pass on.
        let periodic = [
            IWX_STATISTICS_NOTIFICATION,
            wide_id(IWX_DATA_PATH_GROUP, 0xf8),
            wide_id(IWX_DATA_PATH_GROUP, IWX_RX_NO_DATA_NOTIF),
        ];
        if periodic.contains(&code) {
            return;
        }
        // Every other command and notification is logged while the driver is being brought up.
        log::info!(
            "fw: {} ({:#x}) {} {} bytes{}",
            code_name(code),
            code,
            if packet.unsolicited() {
                "notification"
            } else {
                "answer"
            },
            packet.data.len(),
            if u32::from(packet.hdr_flags) & IWX_CMD_FAILED_MSK != 0 && !packet.unsolicited() {
                " FAILED"
            } else {
                ""
            }
        );

        const SYSTEM: u32 = IWX_SYSTEM_GROUP;
        const MAC_CONF: u32 = IWX_MAC_CONF_GROUP;
        const PHY_OPS: u32 = IWX_PHY_OPS_GROUP;
        const DATA_PATH: u32 = IWX_DATA_PATH_GROUP;
        const NVM: u32 = IWX_REGULATORY_AND_NVM_GROUP;
        const LONG: u32 = IWX_LONG_GROUP;

        match code {
            IWX_REPLY_RX_PHY_CMD => {}

            IWX_ALIVE => self.rx_alive(&packet),

            IWX_INIT_COMPLETE_NOTIF => self.init_complete |= IWX_INIT_COMPLETE,

            IWX_SCAN_COMPLETE_UMAC => {
                if let Some(notif) = api::read::<api::UmacScanComplete>(&packet.data) {
                    log::info!(
                        "scan complete: status {} (1 is completed, 2 aborted), ebs status {}",
                        notif.status,
                        notif.ebs_status
                    );
                }
                self.endscan();
            }

            IWX_SCAN_ITERATION_COMPLETE_UMAC => {
                if let Some(notif) = api::read::<api::UmacScanIterCompleteNotif>(&packet.data) {
                    log::info!(
                        "scan iteration complete: {} channels scanned, status {}, last channel {}",
                        notif.scanned_channels,
                        notif.status,
                        notif.last_channel
                    );
                }
                self.endscan();
            }

            IWX_MCC_CHUB_UPDATE_CMD => {
                // iwx_mcc_update.
                if let Some(notif) = api::read::<api::MccChubNotif>(&packet.data) {
                    let mcc = notif.mcc;
                    log::info!(
                        "firmware has detected regulatory domain '{}{}' ({:#x})",
                        char::from((mcc >> 8) as u8),
                        char::from(mcc as u8),
                        mcc
                    );
                }
            }

            IWX_REPLY_ERROR => {
                if let Some(resp) = api::read::<api::ErrorResp>(&packet.data) {
                    log::error!(
                        "firmware error {:#x}, cmd {:#x}",
                        { resp.error_type },
                        resp.cmd_id
                    );
                }
            }

            code if code == wide_id(PHY_OPS, IWX_CT_KILL_NOTIFICATION) => {
                if let Some(notif) = api::read::<api::CtKillNotif>(&packet.data) {
                    log::error!(
                        "device at critical temperature ({} degC), stopping device",
                        { notif.temperature }
                    );
                }
                self.stop_device();
            }

            code if code == wide_id(NVM, IWX_PNVM_INIT_COMPLETE) => {
                self.init_complete |= IWX_PNVM_COMPLETE
            }

            IWX_MISSED_BEACONS_NOTIFICATION => self.rx_bmiss(&packet),
            code if code == wide_id(MAC_CONF, IWX_MISSED_BEACONS_NOTIF) => self.rx_bmiss(&packet),

            code if code == wide_id(MAC_CONF, IWX_SESSION_PROTECTION_NOTIF) => {
                self.rx_session_prot(&packet)
            }

            code if code == wide_id(DATA_PATH, IWX_TLC_MNG_UPDATE_NOTIF) => {
                self.rx_tlc_update(&packet)
            }

            // Block acknowledgements are for aggregation, which is not negotiated.
            IWX_BAR_FRAME_RELEASE | IWX_BA_NOTIF => {}

            // Answers to commands, taken by whoever sent the command, and notifications the
            // reference knows and does nothing about.
            IWX_MFUART_LOAD_NOTIFICATION
            | IWX_STATISTICS_NOTIFICATION
            | IWX_DTS_MEASUREMENT_NOTIFICATION
            | IWX_ADD_STA_KEY
            | IWX_MGMT_MCAST_KEY
            | IWX_PHY_CONFIGURATION_CMD
            | IWX_TX_ANT_CONFIGURATION_CMD
            | IWX_ADD_STA
            | IWX_MAC_CONTEXT_CMD
            | IWX_REPLY_SF_CFG_CMD
            | IWX_POWER_TABLE_CMD
            | IWX_LTR_CONFIG
            | IWX_PHY_CONTEXT_CMD
            | IWX_BINDING_CONTEXT_CMD
            | IWX_REPLY_BEACON_FILTERING_CMD
            | IWX_MAC_PM_POWER_TABLE
            | IWX_TIME_QUOTA_CMD
            | IWX_REMOVE_STA
            | IWX_TXPATH_FLUSH
            | IWX_BT_CONFIG
            | IWX_MCC_UPDATE_CMD
            | IWX_TIME_EVENT_CMD
            | IWX_STATISTICS_CMD
            | IWX_SCD_QUEUE_CFG
            | IWX_DEBUG_LOG_MSG
            | IWX_MCAST_FILTER_CMD => {}
            code if [
                wide_id(PHY_OPS, IWX_DTS_MEASUREMENT_NOTIF_WIDE),
                wide_id(PHY_OPS, IWX_TEMP_REPORTING_THRESHOLDS_CMD),
                wide_id(DATA_PATH, IWX_SCD_QUEUE_CONFIG_CMD),
                wide_id(DATA_PATH, IWX_RX_BAID_ALLOCATION_CONFIG_CMD),
                wide_id(DATA_PATH, IWX_SEC_KEY_CMD),
                wide_id(MAC_CONF, IWX_SESSION_PROTECTION_CMD),
                wide_id(MAC_CONF, IWX_MAC_CONFIG_CMD),
                wide_id(MAC_CONF, IWX_LINK_CONFIG_CMD),
                wide_id(MAC_CONF, IWX_STA_CONFIG_CMD),
                wide_id(MAC_CONF, IWX_STA_REMOVE_CMD),
                wide_id(NVM, IWX_NVM_GET_INFO),
                wide_id(LONG, IWX_SCAN_CFG_CMD),
                wide_id(LONG, IWX_SCAN_REQ_UMAC),
                wide_id(LONG, IWX_SCAN_ABORT_UMAC),
                wide_id(SYSTEM, IWX_FSEQ_VER_MISMATCH_NOTIFICATION),
                wide_id(DATA_PATH, IWX_DQA_ENABLE_CMD),
                wide_id(SYSTEM, IWX_SOC_CONFIGURATION_CMD),
                wide_id(SYSTEM, IWX_INIT_EXTENDED_CFG_CMD),
                wide_id(NVM, IWX_NVM_ACCESS_COMPLETE),
                wide_id(DATA_PATH, IWX_RX_NO_DATA_NOTIF),
                wide_id(DATA_PATH, IWX_TLC_MNG_CONFIG_CMD),
                wide_id(DATA_PATH, IWX_RLC_CONFIG_CMD),
                wide_id(DATA_PATH, IWX_THERMAL_DUAL_CHAIN_REQUEST),
                wide_id(DATA_PATH, 0xf8),
                wide_id(SYSTEM, 0xfc),
                wide_id(SYSTEM, IWX_SYSTEM_STATISTICS_CMD),
                wide_id(SYSTEM, IWX_SYSTEM_STATISTICS_END_NOTIF),
                wide_id(IWX_STATISTICS_GROUP, IWX_STATISTICS_OPER_NOTIF),
                wide_id(IWX_STATISTICS_GROUP, IWX_STATISTICS_OPER_PART1_NOTIF),
                wide_id(IWX_BT_COEX_GROUP, IWX_PROFILE_NOTIF),
            ]
            .contains(&code) => {}

            // Of the reference's list these are left: IWX_TIME_EVENT_NOTIFICATION (the driver uses
            // session protection, not time events), IWX_PSM_UAPSD_AP_MISBEHAVING_NOTIFICATION
            // (no power saving) and the channel switch notification.
            _ => log::warn!(
                "unhandled firmware response {:#x}/{:#x} rx ring {}[{}]",
                code,
                packet.len_n_flags,
                packet.qid & !0x80,
                packet.idx
            ),
        }
    }

    /// The ALIVE notification, in the version the firmware file says it sends.
    fn rx_alive(&mut self, packet: &Packet) {
        let notif_ver = self.fw.lookup_notif_ver(IWX_LEGACY_GROUP, IWX_ALIVE);
        self.uc_ok = false;
        // Versions 4 and 5 of the reference are for older firmware than the driver loads.
        if notif_ver != 6 && notif_ver != 7 {
            log::error!("ALIVE notification version {notif_ver} is not supported");
        } else if packet.data.len() != std::mem::size_of::<api::AliveRespV6>() {
            log::error!(
                "ALIVE notification of {} bytes, expected {}",
                packet.data.len(),
                std::mem::size_of::<api::AliveRespV6>()
            );
        } else {
            let resp: api::AliveRespV6 = api::read(&packet.data).unwrap();
            let lmac = resp.lmac_data;
            let umac = resp.umac_data;
            self.trans.error_tables.lmac = [
                lmac[0].dbg_ptrs.error_event_table_ptr,
                lmac[1].dbg_ptrs.error_event_table_ptr,
            ];
            self.trans.error_tables.umac = umac.dbg_ptrs.error_info_addr;
            self.sku_id = resp.sku_id;
            let status = resp.status;
            if u32::from(status) == IWX_ALIVE_STATUS_OK {
                self.uc_ok = true;
            }
            log::info!(
                "firmware alive: status {:#x} ({}), flags {:#x}, lmac {}.{:#x} (type {} subtype {}), umac {}.{:#x}, sku {:#x} {:#x} {:#x}",
                status,
                if self.uc_ok { "ok" } else { "NOT ok" },
                { resp.flags },
                { lmac[0].ucode_major },
                { lmac[0].ucode_minor },
                lmac[0].ver_type,
                lmac[0].ver_subtype,
                { umac.umac_major },
                { umac.umac_minor },
                self.sku_id[0],
                self.sku_id[1],
                self.sku_id[2]
            );
            log::info!(
                "error tables: lmac {:#x} {:#x}, umac {:#x}",
                self.trans.error_tables.lmac[0],
                self.trans.error_tables.lmac[1],
                self.trans.error_tables.umac
            );
        }
        self.uc_intr = true;
    }

    // ---- For the driver's loop ----

    /// Everything from a card at rest to the first scan on its way.
    pub fn bring_up(&mut self) -> Result<()> {
        self.init()?;
        self.scan()
    }

    /// Called about once a second: looks at the card in case an interrupt was missed, starts
    /// the next scan when it is due, and starts the card again after a fatal error.
    pub fn tick(&mut self) {
        self.poll();
        let now = Instant::now();
        // Whatever the driver is doing, joined to a network or not.
        self.bss.expire(now);

        if (self.trans.fatal() || self.st.restart_wanted) && self.restart_at.is_none() {
            log::error!("stopping the card to start it again");
            self.stop_device();
            self.schedule_restart();
            return;
        }

        if let Some(at) = self.restart_at {
            if now >= at {
                self.restart_at = None;
                log::info!("starting the card again");
                match self.bring_up() {
                    Ok(()) => self.restarts = 0,
                    Err(error) => {
                        log::error!("start failed: {error}");
                        if self.running {
                            self.stop_device();
                        }
                        self.schedule_restart();
                    }
                }
            }
            return;
        }

        if !self.running {
            return;
        }

        if let Some(started) = self.scanning {
            if now.duration_since(started) > SCAN_TIMEOUT {
                log::warn!("scan {} did not complete; giving it up", self.scan_count);
                self.endscan();
            }
        } else if now >= self.next_scan && self.st.is_idle() {
            // While a network is joined there are no scans: one in the background is for later.
            if let Err(error) = self.scan() {
                log::error!("scan failed: {error}");
                self.next_scan = now + SCAN_INTERVAL;
            }
        }
    }

    /// A restart of the card is on its way.
    pub(crate) fn restart_pending(&self) -> bool {
        self.restart_at.is_some()
    }

    /// For the driver's start: when the first start fails, it is tried again like any other.
    pub fn schedule_restart(&mut self) {
        if self.restarts >= MAX_RESTARTS {
            log::error!(
                "giving up on the card after {} failed starts",
                self.restarts
            );
            return;
        }
        self.restarts += 1;
        self.restart_at = Some(Instant::now() + RESTART_DELAY);
    }
}

/// Names for the log.
fn code_name(code: u32) -> &'static str {
    const NAMES: [(u32, &str); 42] = [
        (IWX_PHY_CONTEXT_CMD, "PHY_CONTEXT_CMD"),
        (IWX_MAC_CONTEXT_CMD, "MAC_CONTEXT_CMD"),
        (IWX_BINDING_CONTEXT_CMD, "BINDING_CONTEXT_CMD"),
        (IWX_ADD_STA, "ADD_STA"),
        (IWX_REMOVE_STA, "REMOVE_STA"),
        (IWX_TXPATH_FLUSH, "TXPATH_FLUSH"),
        (IWX_STATISTICS_CMD, "STATISTICS_CMD"),
        (IWX_REPLY_SF_CFG_CMD, "REPLY_SF_CFG_CMD"),
        (IWX_MCAST_FILTER_CMD, "MCAST_FILTER_CMD"),
        (IWX_MAC_PM_POWER_TABLE, "MAC_PM_POWER_TABLE"),
        (
            IWX_MISSED_BEACONS_NOTIFICATION,
            "MISSED_BEACONS_NOTIFICATION",
        ),
        (
            wide_id(IWX_DATA_PATH_GROUP, IWX_RLC_CONFIG_CMD),
            "RLC_CONFIG_CMD",
        ),
        (
            wide_id(IWX_DATA_PATH_GROUP, IWX_SCD_QUEUE_CONFIG_CMD),
            "SCD_QUEUE_CONFIG_CMD",
        ),
        (wide_id(IWX_DATA_PATH_GROUP, IWX_SEC_KEY_CMD), "SEC_KEY_CMD"),
        (
            wide_id(IWX_DATA_PATH_GROUP, IWX_TLC_MNG_CONFIG_CMD),
            "TLC_MNG_CONFIG_CMD",
        ),
        (
            wide_id(IWX_DATA_PATH_GROUP, IWX_TLC_MNG_UPDATE_NOTIF),
            "TLC_MNG_UPDATE_NOTIF",
        ),
        (
            wide_id(IWX_MAC_CONF_GROUP, IWX_SESSION_PROTECTION_CMD),
            "SESSION_PROTECTION_CMD",
        ),
        (
            wide_id(IWX_MAC_CONF_GROUP, IWX_SESSION_PROTECTION_NOTIF),
            "SESSION_PROTECTION_NOTIF",
        ),
        (
            wide_id(IWX_MAC_CONF_GROUP, IWX_MISSED_BEACONS_NOTIF),
            "MISSED_BEACONS_NOTIF",
        ),
        (IWX_ALIVE, "ALIVE"),
        (IWX_REPLY_ERROR, "REPLY_ERROR"),
        (IWX_INIT_COMPLETE_NOTIF, "INIT_COMPLETE_NOTIF"),
        (IWX_REPLY_RX_PHY_CMD, "REPLY_RX_PHY_CMD"),
        (IWX_TX_ANT_CONFIGURATION_CMD, "TX_ANT_CONFIGURATION_CMD"),
        (IWX_BT_CONFIG, "BT_CONFIG"),
        (IWX_LTR_CONFIG, "LTR_CONFIG"),
        (IWX_POWER_TABLE_CMD, "POWER_TABLE_CMD"),
        (IWX_MCC_UPDATE_CMD, "MCC_UPDATE_CMD"),
        (IWX_MCC_CHUB_UPDATE_CMD, "MCC_CHUB_UPDATE_CMD"),
        (IWX_REPLY_BEACON_FILTERING_CMD, "REPLY_BEACON_FILTERING_CMD"),
        (IWX_SCAN_COMPLETE_UMAC, "SCAN_COMPLETE_UMAC"),
        (
            IWX_SCAN_ITERATION_COMPLETE_UMAC,
            "SCAN_ITERATION_COMPLETE_UMAC",
        ),
        (IWX_MFUART_LOAD_NOTIFICATION, "MFUART_LOAD_NOTIFICATION"),
        (IWX_STATISTICS_NOTIFICATION, "STATISTICS_NOTIFICATION"),
        (IWX_DEBUG_LOG_MSG, "DEBUG_LOG_MSG"),
        (wide_id(IWX_LONG_GROUP, IWX_SCAN_CFG_CMD), "SCAN_CFG_CMD"),
        (wide_id(IWX_LONG_GROUP, IWX_SCAN_REQ_UMAC), "SCAN_REQ_UMAC"),
        (
            wide_id(IWX_SYSTEM_GROUP, IWX_INIT_EXTENDED_CFG_CMD),
            "INIT_EXTENDED_CFG_CMD",
        ),
        (
            wide_id(IWX_SYSTEM_GROUP, IWX_SOC_CONFIGURATION_CMD),
            "SOC_CONFIGURATION_CMD",
        ),
        (
            wide_id(IWX_REGULATORY_AND_NVM_GROUP, IWX_NVM_ACCESS_COMPLETE),
            "NVM_ACCESS_COMPLETE",
        ),
        (
            wide_id(IWX_REGULATORY_AND_NVM_GROUP, IWX_NVM_GET_INFO),
            "NVM_GET_INFO",
        ),
        (
            wide_id(IWX_PHY_OPS_GROUP, IWX_TEMP_REPORTING_THRESHOLDS_CMD),
            "TEMP_REPORTING_THRESHOLDS_CMD",
        ),
    ];
    NAMES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or("?", |(_, name)| name)
}
