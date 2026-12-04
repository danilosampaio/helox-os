//! The transport: the card's registers, the rings of memory it shares with the driver, its
//! interrupts, starting its firmware, and sending the firmware commands and taking its packets.
//!
//! Follows OpenBSD's if_iwx.c for the 22000 family (the AX200), function by function; each
//! function here names the one it follows. Where the reference asks which family the card is, the
//! branch of the AX210 and later is left out. What the firmware's packets mean is not decided
//! here: they are queued for the layer above (`mvm`).

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{fence, Ordering};
use std::time::{Duration, Instant};

use common::dma::Dma;
use pcid_interface::PciFunctionHandle;

use crate::api::{
    self, CmdHeader, CmdHeaderWide, ContextInfo, RbStatus, TfhTb, TfhTfd, RX_PACKET_HDR_LEN,
};
use crate::fw::Firmware;
use crate::reg::*;

const RX_RING_COUNT: usize = IWX_RX_MQ_RING_COUNT as usize;
const TX_RING_COUNT: usize = IWX_TX_RING_COUNT as usize;
const RBUF_SIZE: usize = IWX_RBUF_SIZE as usize;
/// A command with its header fits one page; each place of a transmit ring has one.
const CMD_BUF_SIZE: usize = 4096;
/// How many packets from the card wait to be looked at, at most (answers to commands apart).
const PACKETS_MAX: usize = 1024;
/// Where in its page the body of a frame to transmit lies, after the transmit command.
const TX_PAYLOAD_OFFSET: usize = 256;
/// if_iwx.c, iwx_attach: where the card's address registers are, before the "Bz" family.
const MAC_ADDR_FROM_CSR: u32 = 0x380;
/// if_iwx.c, iwx_prph_addr_mask, before the AX210.
const PRPH_ADDR_MASK: u32 = 0x000f_ffff;

// PCI Express, by the specification: the capability's identifier, and in it the link control
// register with its "L0s" and "L1" bits and the second device control register with "LTR enabled".
const PCI_CAP_PCIEXPRESS: u8 = 0x10;
const PCI_PCIE_LCSR: u16 = 0x10;
const PCI_PCIE_LCSR_ASPM_L0S: u32 = 0x1;
const PCI_PCIE_LCSR_ASPM_L1: u32 = 0x2;
const PCI_PCIE_DCSR2: u16 = 0x28;
const PCI_PCIE_DCSR2_LTREN: u32 = 0x400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The card did not do in time what the name says.
    Timeout(&'static str),
    /// The card could not be woken for register access.
    Busy,
    /// The firmware or the card reported a fatal error; the card must be restarted.
    Dead,
    /// The firmware answered that the command failed, or did not answer as expected.
    CmdFailed(u32),
    NoSpace,
    NoMemory,
    Invalid(&'static str),
    Unsupported(&'static str),
    RfKill,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Timeout(what) => write!(f, "timeout: {what}"),
            Error::Busy => write!(f, "acquiring device failed"),
            Error::Dead => write!(f, "the firmware is dead"),
            Error::CmdFailed(id) => write!(f, "command {id:#x} failed"),
            Error::NoSpace => write!(f, "no room in the command ring"),
            Error::NoMemory => write!(f, "no memory"),
            Error::Invalid(what) => write!(f, "invalid: {what}"),
            Error::Unsupported(what) => write!(f, "not supported: {what}"),
            Error::RfKill => write!(f, "radio is disabled by hardware switch"),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// What the reference keeps per card model in iwx_attach.
#[derive(Debug)]
pub struct DeviceCfg {
    pub name: &'static str,
    pub fw_path: &'static str,
    pub integrated: bool,
    pub ltr_delay: u32,
    pub low_latency_xtal: bool,
    pub xtal_latency: u32,
    pub tx_with_siso_diversity: bool,
}

/// PCI_PRODUCT_INTEL_WL_22500_1 (8086:2723): IWX_CC_A_FW, IWX_DEVICE_FAMILY_22000, no 6 GHz band
/// (sc_uhb_supported). No entry of the reference's iwx_dev_info_table is for this card.
pub const AX200: DeviceCfg = DeviceCfg {
    name: "Wi-Fi 6 AX200",
    fw_path: "/usr/lib/firmware/iwlwifi-cc-a0-77.ucode",
    integrated: false,
    ltr_delay: IWX_SOC_FLAGS_LTR_APPLY_DELAY_NONE,
    low_latency_xtal: false,
    xtal_latency: 0,
    tx_with_siso_diversity: false,
};

/// A packet from the firmware: an answer to a command, or something it tells of its own accord.
#[derive(Debug, Clone)]
pub struct Packet {
    /// Group and opcode (IWX_WIDE_ID), with the group taken off again for answers to commands
    /// the driver sent without one, as the reference does.
    pub code: u32,
    /// The queue of the command this answers; bit 7 set when the firmware speaks unasked.
    pub qid: u8,
    pub idx: u8,
    /// IWX_CMD_FAILED_MSK and the group, as they came.
    pub hdr_flags: u8,
    pub len_n_flags: u32,
    pub data: Vec<u8>,
}

impl Packet {
    pub fn unsolicited(&self) -> bool {
        self.qid & 0x80 != 0
    }
}

/// What one look at the card's interrupt causes found.
#[derive(Debug, Clone, Copy, Default)]
pub struct IntrOutcome {
    pub any: bool,
    pub rx: bool,
    pub alive: bool,
    pub rfkill: bool,
    pub fatal: bool,
}

/// Where the firmware keeps its error logs (sc_uc.uc_lmac_error_event_table and friends).
#[derive(Debug, Clone, Copy, Default)]
pub struct ErrorTables {
    pub lmac: [u32; 2],
    pub umac: u32,
}

struct Regs {
    base: *mut u8,
    len: usize,
}

impl Regs {
    fn read(&self, reg: u32) -> u32 {
        assert!(reg as usize + 4 <= self.len);
        unsafe { std::ptr::read_volatile(self.base.add(reg as usize).cast::<u32>()) }
    }
    fn write(&self, reg: u32, value: u32) {
        assert!(reg as usize + 4 <= self.len);
        unsafe { std::ptr::write_volatile(self.base.add(reg as usize).cast::<u32>(), value) }
    }
    fn write8(&self, reg: u32, value: u8) {
        assert!((reg as usize) < self.len);
        unsafe { std::ptr::write_volatile(self.base.add(reg as usize), value) }
    }
    fn setbits(&self, reg: u32, mask: u32) {
        self.write(reg, self.read(reg) | mask);
    }
    fn clrbits(&self, reg: u32, mask: u32) {
        self.write(reg, self.read(reg) & !mask);
    }
}

/// DELAY(): no sleeping (a short sleep in a driver was seen never to return on this kernel).
fn delay_us(us: u64) {
    let start = Instant::now();
    let wait = Duration::from_micros(us);
    while start.elapsed() < wait {
        if us >= 1000 {
            std::thread::yield_now();
        } else {
            std::hint::spin_loop();
        }
    }
}

fn dma_bytes(len: usize) -> Result<Dma<[u8]>> {
    Ok(unsafe {
        Dma::<[u8]>::zeroed_slice(len)
            .map_err(|_| Error::NoMemory)?
            .assume_init()
    })
}

fn dma_slice<T>(count: usize) -> Result<Dma<[T]>> {
    Ok(unsafe {
        Dma::<[T]>::zeroed_slice(count)
            .map_err(|_| Error::NoMemory)?
            .assume_init()
    })
}

/// struct iwx_rx_ring. The ring of free buffers never changes: place `i` is always buffer `i`,
/// because frames are copied out of the buffers and not taken away with them.
struct RxRing {
    free_desc: Dma<[u64]>,
    stat: Dma<RbStatus>,
    used_desc: Dma<[u32]>,
    bufs: Vec<Dma<[u8]>>,
    cur: usize,
}

impl RxRing {
    /// iwx_alloc_rx_ring.
    fn new() -> Result<RxRing> {
        let mut ring = RxRing {
            free_desc: dma_slice(RX_RING_COUNT)?,
            stat: unsafe {
                Dma::<RbStatus>::zeroed()
                    .map_err(|_| Error::NoMemory)?
                    .assume_init()
            },
            used_desc: dma_slice(RX_RING_COUNT)?,
            bufs: Vec::with_capacity(RX_RING_COUNT),
            cur: 0,
        };
        for idx in 0..RX_RING_COUNT {
            ring.bufs.push(dma_bytes(RBUF_SIZE)?);
            ring.update_desc(idx);
        }
        Ok(ring)
    }

    /// iwx_update_rx_desc: the buffer's address, with its number in the low bits.
    fn update_desc(&mut self, idx: usize) {
        let addr = self.bufs[idx].physical() as u64;
        debug_assert_eq!(addr & 0xfff, 0);
        self.free_desc[idx] = addr | (idx as u64 & 0x0fff);
    }

    /// iwx_reset_rx_ring.
    fn reset(&mut self) {
        self.cur = 0;
        *self.stat = api::zeroed();
    }

    /// How far the card has filled the ring (closed_rb_num), read as the card last wrote it.
    fn closed_rb_num(&self) -> usize {
        let stat = self.stat.virt().cast::<u16>();
        usize::from(unsafe { std::ptr::read_volatile(stat) }) & 0xfff
    }
}

/// struct iwx_tx_ring. There are two: the command ring, and the one ring for frames a station
/// without aggregation needs (the reference has eight more, one per traffic identifier, for
/// aggregation). Each place of a ring has one page: a command, or a frame's transmit command at
/// its start and the frame's body from `TX_PAYLOAD_OFFSET` on.
struct TxRing {
    qid: usize,
    desc: Dma<[TfhTfd]>,
    /// The byte count table the firmware reads for rings that carry frames.
    bc_tbl: Dma<[u16]>,
    cmd: Vec<Dma<[u8]>>,
    /// The places that hold a frame on its way (data->m of the reference).
    in_use: Vec<bool>,
    queued: usize,
    cur: usize,
    cur_hw: usize,
    tail: usize,
    tail_hw: usize,
}

impl TxRing {
    /// iwx_alloc_tx_ring.
    fn new(qid: usize) -> Result<TxRing> {
        let mut ring = TxRing {
            qid,
            desc: dma_slice(TX_RING_COUNT)?,
            bc_tbl: dma_slice(IWX_TFD_QUEUE_BC_SIZE as usize)?,
            cmd: Vec::with_capacity(TX_RING_COUNT),
            in_use: vec![false; TX_RING_COUNT],
            queued: 0,
            cur: 0,
            cur_hw: 0,
            tail: 0,
            tail_hw: 0,
        };
        for _ in 0..TX_RING_COUNT {
            ring.cmd.push(dma_bytes(CMD_BUF_SIZE)?);
        }
        Ok(ring)
    }

    /// iwx_reset_tx_ring.
    fn reset(&mut self) {
        self.bc_tbl.fill(0);
        self.desc.fill(api::zeroed());
        self.in_use.fill(false);
        self.queued = 0;
        self.cur = 0;
        self.cur_hw = 0;
        self.tail = 0;
        self.tail_hw = 0;
    }
}

/// What the driver remembers of a command it sent, by its place in the command ring.
#[derive(Default)]
struct CmdSlot {
    /// IWX_TXDATA_FLAG_CMD_IS_NARROW: sent in the "long" group though it has none.
    narrow: bool,
    want_resp: bool,
    done: bool,
    failed: bool,
    resp: Option<Packet>,
}

/// The firmware's sections in memory the card reads them from (struct iwx_self_init_dram).
/// Unlike the reference, the memory is kept from one start of the firmware to the next and only
/// filled again: a driver in the null namespace should not have to ask for memory at a bad time.
struct Dram {
    lmac: Vec<Dma<[u8]>>,
    umac: Vec<Dma<[u8]>>,
    paging: Vec<Dma<[u8]>>,
}

pub struct Trans {
    regs: Regs,
    pci: PciFunctionHandle,
    pub cfg: &'static DeviceCfg,
    msix: bool,
    pcie_cap_off: u16,
    /// sc_hw_rev, in the old format the reference keeps it in.
    pub hw_rev: u32,
    pub hw_rf_id: u32,
    pub hw_crf_id: u32,
    pub hw_cnv_id: u32,
    pub ltr_enabled: bool,
    pub pm_support: bool,
    /// IWX_FLAG_USE_ICT, IWX_FLAG_RFKILL.
    flags: u32,
    nic_locks: i32,
    intmask: u32,
    fh_init_mask: u32,
    hw_init_mask: u32,
    fh_mask: u32,
    hw_mask: u32,
    ict: Dma<[u32]>,
    ict_cur: usize,
    ctxt_info: Dma<ContextInfo>,
    rxq: RxRing,
    txq: Vec<TxRing>,
    dram: Dram,
    cmd_slots: Vec<CmdSlot>,
    events: VecDeque<Packet>,
    /// Packets lost because `PACKETS_MAX` were waiting.
    rx_overrun: u64,
    pub error_tables: ErrorTables,
    /// A fatal error was seen; nothing more can be asked of the firmware until a restart.
    fatal: bool,
    /// For the log: how often an interrupt cause was found pending.
    pub intr_count: u64,
}

impl Trans {
    /// The part of iwx_attach that is about the card: everything the driver needs of memory is
    /// asked for here, once.
    ///
    /// # Safety
    /// `regs` must be the card's first memory region, mapped, `regs_len` bytes long.
    pub unsafe fn new(
        regs: *mut u8,
        regs_len: usize,
        pci: PciFunctionHandle,
        msix: bool,
        cfg: &'static DeviceCfg,
        fw: &Firmware,
    ) -> Result<Trans> {
        let layout = fw.image_layout(IWX_UCODE_TYPE_REGULAR);
        if layout.lmac.len() > IWX_MAX_DRAM_ENTRY as usize
            || layout.umac.len() > IWX_MAX_DRAM_ENTRY as usize
            || layout.paging.len() > IWX_MAX_DRAM_ENTRY as usize
        {
            return Err(Error::Invalid("too many firmware sections"));
        }
        let alloc = |sections: &[crate::fw::Section]| {
            sections
                .iter()
                .map(|s| dma_bytes(s.data.len().max(1)))
                .collect::<Result<Vec<_>>>()
        };
        let dram = Dram {
            lmac: alloc(layout.lmac)?,
            umac: alloc(layout.umac)?,
            paging: alloc(layout.paging)?,
        };

        let mut sc = Trans {
            regs: Regs {
                base: regs,
                len: regs_len,
            },
            pci,
            cfg,
            msix,
            pcie_cap_off: 0,
            hw_rev: 0,
            hw_rf_id: 0,
            hw_crf_id: 0,
            hw_cnv_id: 0,
            ltr_enabled: false,
            pm_support: false,
            flags: 0,
            nic_locks: 0,
            intmask: 0,
            fh_init_mask: 0,
            hw_init_mask: 0,
            fh_mask: 0,
            hw_mask: 0,
            ict: dma_slice(IWX_ICT_SIZE as usize / 4)?,
            ict_cur: 0,
            ctxt_info: Dma::<ContextInfo>::zeroed()
                .map_err(|_| Error::NoMemory)?
                .assume_init(),
            rxq: RxRing::new()?,
            txq: vec![
                TxRing::new(IWX_DQA_CMD_QUEUE as usize)?,
                TxRing::new(IWX_DQA_MGMT_QUEUE as usize)?,
            ],
            dram,
            cmd_slots: (0..TX_RING_COUNT).map(|_| CmdSlot::default()).collect(),
            events: VecDeque::new(),
            rx_overrun: 0,
            error_tables: ErrorTables {
                lmac: [fw.lmac_error_event_table, 0],
                umac: fw.umac_error_event_table,
            },
            fatal: false,
            intr_count: 0,
        };

        sc.pcie_cap_off = sc
            .find_pcie_capability()
            .ok_or(Error::Invalid("PCIe capability structure not found"))?;

        // The RETRY_TIMEOUT register (0x41) is cleared, to keep PCI Tx retries from interfering
        // with C3 CPU state.
        let reg = sc.pci.read_config(0x40);
        sc.pci.write_config(0x40, reg & !0xff00);

        // Clear pending interrupts.
        sc.regs.write(IWX_CSR_INT_MASK, 0);
        sc.regs.write(IWX_CSR_INT, !0);
        sc.regs.write(IWX_CSR_FH_INT_STATUS, !0);

        sc.hw_rev = sc.regs.read(IWX_CSR_HW_REV);
        sc.hw_rf_id = sc.regs.read(IWX_CSR_HW_RF_ID);
        // The revision step also includes bits 0-1 since the 8000 family; kept in the old format.
        sc.hw_rev = (sc.hw_rev & 0xfff0) | ((((sc.hw_rev << 2) & 0x0000_000C) >> 2) << 2);

        if sc.apm_init().is_ok() && sc.nic_lock() {
            sc.get_crf_id();
            sc.nic_unlock();
            sc.apm_stop();
        }
        Ok(sc)
    }

    /// pci_get_capability(PCI_CAP_PCIEXPRESS): walks the list of capabilities in the card's
    /// configuration space.
    fn find_pcie_capability(&mut self) -> Option<u16> {
        let status = unsafe { self.pci.read_config(0x04) } >> 16;
        if status & 0x10 == 0 {
            return None;
        }
        let mut ptr = (unsafe { self.pci.read_config(0x34) } & 0xfc) as u16;
        for _ in 0..48 {
            if ptr < 0x40 {
                return None;
            }
            let cap = unsafe { self.pci.read_config(ptr) };
            if cap as u8 == PCI_CAP_PCIEXPRESS {
                return Some(ptr);
            }
            ptr = ((cap >> 8) & 0xfc) as u16;
        }
        None
    }

    pub fn rfkill(&self) -> bool {
        self.flags & IWX_FLAG_RFKILL != 0
    }

    pub fn fatal(&self) -> bool {
        self.fatal
    }

    /// The next packet the firmware sent, oldest first.
    pub fn next_packet(&mut self) -> Option<Packet> {
        self.events.pop_front()
    }

    // ---- Registers behind the bus ("periphery") and the card's memory ----

    /// iwx_read_prph_unlocked.
    fn read_prph_unlocked(&self, addr: u32) -> u32 {
        self.regs.write(
            IWX_HBUS_TARG_PRPH_RADDR,
            (addr & PRPH_ADDR_MASK) | (3 << 24),
        );
        fence(Ordering::SeqCst);
        self.regs.read(IWX_HBUS_TARG_PRPH_RDAT)
    }

    /// iwx_read_prph.
    pub fn read_prph(&self, addr: u32) -> u32 {
        self.nic_assert_locked();
        self.read_prph_unlocked(addr)
    }

    /// iwx_write_prph_unlocked.
    fn write_prph_unlocked(&self, addr: u32, value: u32) {
        self.regs.write(
            IWX_HBUS_TARG_PRPH_WADDR,
            (addr & PRPH_ADDR_MASK) | (3 << 24),
        );
        fence(Ordering::SeqCst);
        self.regs.write(IWX_HBUS_TARG_PRPH_WDAT, value);
    }

    /// iwx_write_prph.
    pub fn write_prph(&self, addr: u32, value: u32) {
        self.nic_assert_locked();
        self.write_prph_unlocked(addr, value);
    }

    // iwx_read_umac_prph and iwx_write_umac_prph: sc_umac_prph_offset is zero before the AX210.

    /// iwx_read_mem: words of the card's own memory.
    pub fn read_mem(&mut self, addr: u32, dwords: usize) -> Result<Vec<u32>> {
        if !self.nic_lock() {
            return Err(Error::Busy);
        }
        self.regs.write(IWX_HBUS_TARG_MEM_RADDR, addr);
        let values = (0..dwords)
            .map(|_| self.regs.read(IWX_HBUS_TARG_MEM_RDAT))
            .collect();
        self.nic_unlock();
        Ok(values)
    }

    /// iwx_poll_bit: waits, `timo` microseconds at most, for the bits to read as wanted.
    fn poll_bit(&self, reg: u32, bits: u32, mask: u32, mut timo: i64) -> bool {
        loop {
            if self.regs.read(reg) & mask == bits & mask {
                return true;
            }
            if timo < 10 {
                return false;
            }
            timo -= 10;
            delay_us(10);
        }
    }

    /// iwx_nic_lock: asks the card to stay awake so that the registers behind the bus answer.
    pub fn nic_lock(&mut self) -> bool {
        if self.nic_locks > 0 {
            self.nic_locks += 1;
            return true;
        }
        self.regs
            .setbits(IWX_CSR_GP_CNTRL, IWX_CSR_GP_CNTRL_REG_FLAG_MAC_ACCESS_REQ);
        delay_us(2);
        if self.poll_bit(
            IWX_CSR_GP_CNTRL,
            IWX_CSR_GP_CNTRL_REG_VAL_MAC_ACCESS_EN,
            IWX_CSR_GP_CNTRL_REG_FLAG_MAC_CLOCK_READY | IWX_CSR_GP_CNTRL_REG_FLAG_GOING_TO_SLEEP,
            150_000,
        ) {
            self.nic_locks += 1;
            return true;
        }
        log::error!("acquiring device failed");
        false
    }

    /// iwx_nic_assert_locked.
    fn nic_assert_locked(&self) {
        assert!(self.nic_locks > 0, "nic locks counter {}", self.nic_locks);
    }

    /// iwx_nic_unlock.
    pub fn nic_unlock(&mut self) {
        if self.nic_locks > 0 {
            self.nic_locks -= 1;
            if self.nic_locks == 0 {
                self.regs
                    .clrbits(IWX_CSR_GP_CNTRL, IWX_CSR_GP_CNTRL_REG_FLAG_MAC_ACCESS_REQ);
            }
        } else {
            log::warn!("NIC already unlocked");
        }
    }

    /// iwx_set_bits_mask_prph.
    fn set_bits_mask_prph(&mut self, reg: u32, bits: u32, mask: u32) -> Result<()> {
        if !self.nic_lock() {
            return Err(Error::Busy);
        }
        let value = (self.read_prph(reg) & mask) | bits;
        self.write_prph(reg, value);
        self.nic_unlock();
        Ok(())
    }

    fn set_bits_prph(&mut self, reg: u32, bits: u32) -> Result<()> {
        self.set_bits_mask_prph(reg, bits, !0)
    }

    fn clear_bits_prph(&mut self, reg: u32, bits: u32) -> Result<()> {
        self.set_bits_mask_prph(reg, 0, !bits)
    }

    // ---- Interrupt masks ----

    /// iwx_enable_rfkill_int.
    fn enable_rfkill_int(&mut self) {
        if !self.msix {
            self.intmask = IWX_CSR_INT_BIT_RF_KILL;
            self.regs.write(IWX_CSR_INT_MASK, self.intmask);
        } else {
            self.regs
                .write(IWX_CSR_MSIX_FH_INT_MASK_AD, self.fh_init_mask);
            self.regs.write(
                IWX_CSR_MSIX_HW_INT_MASK_AD,
                !IWX_MSIX_HW_INT_CAUSES_REG_RF_KILL,
            );
            self.hw_mask = IWX_MSIX_HW_INT_CAUSES_REG_RF_KILL;
        }
        self.regs.setbits(
            IWX_CSR_GP_CNTRL,
            IWX_CSR_GP_CNTRL_REG_FLAG_RFKILL_WAKE_L1A_EN,
        );
    }

    /// iwx_check_rfkill: the bit is clear when the switch says "radio off".
    pub fn check_rfkill(&mut self) -> bool {
        let rv = self.regs.read(IWX_CSR_GP_CNTRL) & IWX_CSR_GP_CNTRL_REG_FLAG_HW_RF_KILL_SW == 0;
        if rv {
            self.flags |= IWX_FLAG_RFKILL;
        } else {
            self.flags &= !IWX_FLAG_RFKILL;
        }
        rv
    }

    /// iwx_enable_interrupts.
    fn enable_interrupts(&mut self) {
        if !self.msix {
            self.intmask = IWX_CSR_INI_SET_MASK;
            self.regs.write(IWX_CSR_INT_MASK, self.intmask);
        } else {
            // Unlike MSI, in MSI-X a cause is enabled when its bit is clear.
            self.hw_mask = self.hw_init_mask;
            self.fh_mask = self.fh_init_mask;
            self.regs.write(IWX_CSR_MSIX_FH_INT_MASK_AD, !self.fh_mask);
            self.regs.write(IWX_CSR_MSIX_HW_INT_MASK_AD, !self.hw_mask);
        }
    }

    /// iwx_enable_fwload_interrupt.
    fn enable_fwload_interrupt(&mut self) {
        if !self.msix {
            self.intmask = IWX_CSR_INT_BIT_ALIVE | IWX_CSR_INT_BIT_FH_RX;
            self.regs.write(IWX_CSR_INT_MASK, self.intmask);
        } else {
            self.regs.write(
                IWX_CSR_MSIX_HW_INT_MASK_AD,
                !IWX_MSIX_HW_INT_CAUSES_REG_ALIVE,
            );
            self.hw_mask = IWX_MSIX_HW_INT_CAUSES_REG_ALIVE;
            // All the FH causes stay enabled, to get the ALIVE notification.
            self.regs
                .write(IWX_CSR_MSIX_FH_INT_MASK_AD, !self.fh_init_mask);
            self.fh_mask = self.fh_init_mask;
        }
    }

    /// iwx_disable_interrupts.
    fn disable_interrupts(&mut self) {
        if !self.msix {
            self.regs.write(IWX_CSR_INT_MASK, 0);
            // Acknowledge all interrupts.
            self.regs.write(IWX_CSR_INT, !0);
            self.regs.write(IWX_CSR_FH_INT_STATUS, !0);
        } else {
            self.regs
                .write(IWX_CSR_MSIX_FH_INT_MASK_AD, self.fh_init_mask);
            self.regs
                .write(IWX_CSR_MSIX_HW_INT_MASK_AD, self.hw_init_mask);
        }
    }

    /// iwx_ict_reset: the table the card writes its interrupt causes to, when not in MSI-X.
    pub fn ict_reset(&mut self) {
        self.disable_interrupts();

        self.ict.fill(0);
        self.ict_cur = 0;

        // The physical address of the table, which is 4 KiB aligned.
        self.regs.write(
            IWX_CSR_DRAM_INT_TBL_REG,
            IWX_CSR_DRAM_INT_TBL_ENABLE
                | IWX_CSR_DRAM_INIT_TBL_WRAP_CHECK
                | IWX_CSR_DRAM_INIT_TBL_WRITE_POINTER
                | (self.ict.physical() as u64 >> IWX_ICT_PADDR_SHIFT) as u32,
        );

        self.flags |= IWX_FLAG_USE_ICT;

        self.regs.write(IWX_CSR_INT, !0);
        self.enable_interrupts();
    }

    // ---- Power and reset ----

    /// iwx_set_hw_ready.
    fn set_hw_ready(&mut self) -> bool {
        self.regs.setbits(
            IWX_CSR_HW_IF_CONFIG_REG,
            IWX_CSR_HW_IF_CONFIG_REG_BIT_NIC_READY,
        );
        let ready = self.poll_bit(
            IWX_CSR_HW_IF_CONFIG_REG,
            IWX_CSR_HW_IF_CONFIG_REG_BIT_NIC_READY,
            IWX_CSR_HW_IF_CONFIG_REG_BIT_NIC_READY,
            50,
        );
        if ready {
            self.regs
                .setbits(IWX_CSR_MBOX_SET_REG, IWX_CSR_MBOX_SET_REG_OS_ALIVE);
        }
        ready
    }

    /// iwx_prepare_card_hw.
    pub fn prepare_card_hw(&mut self) -> Result<()> {
        if self.set_hw_ready() {
            return Ok(());
        }

        self.regs.setbits(
            IWX_CSR_DBG_LINK_PWR_MGMT_REG,
            IWX_CSR_RESET_LINK_PWR_MGMT_DISABLED,
        );
        delay_us(1000);

        let mut t = 0;
        for _ in 0..10 {
            // If HW is not ready, prepare the conditions to check again.
            self.regs
                .setbits(IWX_CSR_HW_IF_CONFIG_REG, IWX_CSR_HW_IF_CONFIG_REG_PREPARE);
            loop {
                if self.set_hw_ready() {
                    return Ok(());
                }
                delay_us(200);
                t += 200;
                if t >= 150_000 {
                    break;
                }
            }
            delay_us(25_000);
        }
        Err(Error::Timeout("hardware not ready"))
    }

    /// iwx_force_power_gating.
    fn force_power_gating(&mut self) -> Result<()> {
        self.set_bits_prph(IWX_HPM_HIPM_GEN_CFG, IWX_HPM_HIPM_GEN_CFG_CR_FORCE_ACTIVE)?;
        delay_us(20);
        self.set_bits_prph(
            IWX_HPM_HIPM_GEN_CFG,
            IWX_HPM_HIPM_GEN_CFG_CR_PG_EN | IWX_HPM_HIPM_GEN_CFG_CR_SLP_EN,
        )?;
        delay_us(20);
        self.clear_bits_prph(IWX_HPM_HIPM_GEN_CFG, IWX_HPM_HIPM_GEN_CFG_CR_FORCE_ACTIVE)
    }

    /// iwx_apm_config.
    fn apm_config(&mut self) {
        // L0S states have been found to be unstable with these cards.
        self.regs
            .setbits(IWX_CSR_GIO_REG, IWX_CSR_GIO_REG_VAL_L0S_DISABLED);

        let lctl = unsafe { self.pci.read_config(self.pcie_cap_off + PCI_PCIE_LCSR) };
        self.pm_support = lctl & PCI_PCIE_LCSR_ASPM_L0S == 0;
        let cap = unsafe { self.pci.read_config(self.pcie_cap_off + PCI_PCIE_DCSR2) };
        self.ltr_enabled = cap & PCI_PCIE_DCSR2_LTREN != 0;
        log::debug!(
            "L1 {}abled - LTR {}abled",
            if lctl & PCI_PCIE_LCSR_ASPM_L1 != 0 {
                "En"
            } else {
                "Dis"
            },
            if self.ltr_enabled { "En" } else { "Dis" }
        );
    }

    /// iwx_apm_init: starts the card's basic functions after a reset. Does not load firmware.
    fn apm_init(&mut self) -> Result<()> {
        // Disable L0s without affecting L1; don't wait for ICH L0s (ICH bug W/A).
        self.regs.setbits(
            IWX_CSR_GIO_CHICKEN_BITS,
            IWX_CSR_GIO_CHICKEN_BITS_REG_BIT_L1A_NO_L0S_RX,
        );

        // Set FH wait threshold to maximum (HW error during stress W/A).
        self.regs
            .setbits(IWX_CSR_DBG_HPET_MEM_REG, IWX_CSR_DBG_HPET_MEM_REG_VAL);

        // Enable HAP INTA to wake the card's PCI Express link L1a -> L0s.
        self.regs.setbits(
            IWX_CSR_HW_IF_CONFIG_REG,
            IWX_CSR_HW_IF_CONFIG_REG_BIT_HAP_WAKE_L1A,
        );

        self.apm_config();

        // "Initialization complete": D0U* --> D0A* (powered-up active).
        self.regs
            .setbits(IWX_CSR_GP_CNTRL, IWX_CSR_GP_CNTRL_REG_FLAG_INIT_DONE);
        let ready = IWX_CSR_GP_CNTRL_REG_FLAG_MAC_CLOCK_READY;

        // Wait for the clock; once stable, the registers behind the bus and the card's memory
        // can be reached.
        if !self.poll_bit(IWX_CSR_GP_CNTRL, ready, ready, 25_000) {
            log::error!("timeout waiting for clock stabilization");
            return Err(Error::Timeout("clock stabilization"));
        }
        Ok(())
    }

    /// iwx_apm_stop.
    fn apm_stop(&mut self) {
        self.regs.setbits(
            IWX_CSR_DBG_LINK_PWR_MGMT_REG,
            IWX_CSR_RESET_LINK_PWR_MGMT_DISABLED,
        );
        self.regs.setbits(
            IWX_CSR_HW_IF_CONFIG_REG,
            IWX_CSR_HW_IF_CONFIG_REG_PREPARE | IWX_CSR_HW_IF_CONFIG_REG_ENABLE_PME,
        );
        delay_us(1000);
        self.regs.clrbits(
            IWX_CSR_DBG_LINK_PWR_MGMT_REG,
            IWX_CSR_RESET_LINK_PWR_MGMT_DISABLED,
        );
        delay_us(5000);

        // Stop the card's busmaster DMA activity.
        self.regs
            .setbits(IWX_CSR_RESET, IWX_CSR_RESET_REG_FLAG_STOP_MASTER);
        if !self.poll_bit(
            IWX_CSR_RESET,
            IWX_CSR_RESET_REG_FLAG_MASTER_DISABLED,
            IWX_CSR_RESET_REG_FLAG_MASTER_DISABLED,
            100,
        ) {
            log::warn!("timeout waiting for master");
        }

        // Clear "initialization complete": D0A* --> D0U* (uninitialized).
        self.regs
            .clrbits(IWX_CSR_GP_CNTRL, IWX_CSR_GP_CNTRL_REG_FLAG_INIT_DONE);
    }

    /// iwx_init_msix_hw.
    fn init_msix_hw(&mut self) {
        self.conf_msix_hw(false);
        if !self.msix {
            return;
        }
        self.fh_init_mask = !self.regs.read(IWX_CSR_MSIX_FH_INT_MASK_AD);
        self.fh_mask = self.fh_init_mask;
        self.hw_init_mask = !self.regs.read(IWX_CSR_MSIX_HW_INT_MASK_AD);
        self.hw_mask = self.hw_init_mask;
    }

    /// iwx_conf_msix_hw: every cause of interrupt to the one vector the driver has.
    fn conf_msix_hw(&mut self, stopped: bool) {
        let vector: u8 = 0;

        if !self.msix {
            // Newer chips default to MSI-X.
            if !stopped && self.nic_lock() {
                self.write_prph(IWX_UREG_CHICK, IWX_UREG_CHICK_MSI_ENABLE);
                self.nic_unlock();
            }
            return;
        }

        if !stopped && self.nic_lock() {
            self.write_prph(IWX_UREG_CHICK, IWX_UREG_CHICK_MSIX_ENABLE);
            self.nic_unlock();
        }

        // Disable all interrupts.
        self.regs.write(IWX_CSR_MSIX_FH_INT_MASK_AD, !0);
        self.regs.write(IWX_CSR_MSIX_HW_INT_MASK_AD, !0);

        let ivar = vector | IWX_MSIX_NON_AUTO_CLEAR_CAUSE as u8;
        // The fallback queue (commands, management) and the RSS queue (data).
        self.regs.write8(IWX_CSR_MSIX_RX_IVAR_AD_REG, ivar);
        self.regs.write8(IWX_CSR_MSIX_RX_IVAR_AD_REG + 1, ivar);

        // Enable the RX queues' causes.
        self.regs.clrbits(
            IWX_CSR_MSIX_FH_INT_MASK_AD,
            IWX_MSIX_FH_INT_CAUSES_Q0 | IWX_MSIX_FH_INT_CAUSES_Q1,
        );

        // The causes that are not about reception.
        for cause in [
            IWX_MSIX_IVAR_CAUSE_D2S_CH0_NUM,
            IWX_MSIX_IVAR_CAUSE_D2S_CH1_NUM,
            IWX_MSIX_IVAR_CAUSE_S2D,
            IWX_MSIX_IVAR_CAUSE_FH_ERR,
            IWX_MSIX_IVAR_CAUSE_REG_ALIVE,
            IWX_MSIX_IVAR_CAUSE_REG_WAKEUP,
            IWX_MSIX_IVAR_CAUSE_REG_RESET_DONE,
            IWX_MSIX_IVAR_CAUSE_REG_CT_KILL,
            IWX_MSIX_IVAR_CAUSE_REG_RF_KILL,
            IWX_MSIX_IVAR_CAUSE_REG_PERIODIC,
            IWX_MSIX_IVAR_CAUSE_REG_SW_ERR,
            IWX_MSIX_IVAR_CAUSE_REG_SW_ERR_V2,
            IWX_MSIX_IVAR_CAUSE_REG_SCD,
            IWX_MSIX_IVAR_CAUSE_REG_FH_TX,
            IWX_MSIX_IVAR_CAUSE_REG_HW_ERR,
            IWX_MSIX_IVAR_CAUSE_REG_HAP,
        ] {
            self.regs.write8(IWX_CSR_MSIX_IVAR_AD_REG + cause, ivar);
        }

        self.regs.clrbits(
            IWX_CSR_MSIX_FH_INT_MASK_AD,
            IWX_MSIX_FH_INT_CAUSES_D2S_CH0_NUM
                | IWX_MSIX_FH_INT_CAUSES_D2S_CH1_NUM
                | IWX_MSIX_FH_INT_CAUSES_S2D
                | IWX_MSIX_FH_INT_CAUSES_FH_ERR,
        );
        self.regs.clrbits(
            IWX_CSR_MSIX_HW_INT_MASK_AD,
            IWX_MSIX_HW_INT_CAUSES_REG_ALIVE
                | IWX_MSIX_HW_INT_CAUSES_REG_WAKEUP
                | IWX_MSIX_HW_INT_CAUSES_REG_RESET_DONE
                | IWX_MSIX_HW_INT_CAUSES_REG_CT_KILL
                | IWX_MSIX_HW_INT_CAUSES_REG_RF_KILL
                | IWX_MSIX_HW_INT_CAUSES_REG_PERIODIC
                | IWX_MSIX_HW_INT_CAUSES_REG_SW_ERR
                | IWX_MSIX_HW_INT_CAUSES_REG_SW_ERR_V2
                | IWX_MSIX_HW_INT_CAUSES_REG_SCD
                | IWX_MSIX_HW_INT_CAUSES_REG_FH_TX
                | IWX_MSIX_HW_INT_CAUSES_REG_HW_ERR
                | IWX_MSIX_HW_INT_CAUSES_REG_HAP,
        );
    }

    /// iwx_clear_persistence_bit.
    fn clear_persistence_bit(&mut self) -> Result<()> {
        let hpm = self.read_prph_unlocked(IWX_HPM_DEBUG);
        if hpm != 0xa5a5_a5a0 && hpm & IWX_PERSISTENCE_BIT != 0 {
            let wprot = self.read_prph_unlocked(IWX_PREG_PRPH_WPROT_22000);
            if wprot & IWX_PREG_WFPM_ACCESS != 0 {
                log::error!("cannot clear persistence bit");
                return Err(Error::Invalid("persistence bit is write-protected"));
            }
            self.write_prph_unlocked(IWX_HPM_DEBUG, hpm & !IWX_PERSISTENCE_BIT);
        }
        Ok(())
    }

    /// iwx_sw_reset.
    fn sw_reset(&mut self) {
        self.regs
            .setbits(IWX_CSR_RESET, IWX_CSR_RESET_REG_FLAG_SW_RESET);
        delay_us(5000);
    }

    /// iwx_start_hw.
    pub fn start_hw(&mut self) -> Result<()> {
        self.prepare_card_hw()?;
        self.clear_persistence_bit()?;

        // Reset the entire device.
        self.sw_reset();

        if self.cfg.integrated {
            self.regs
                .setbits(IWX_CSR_GP_CNTRL, IWX_CSR_GP_CNTRL_REG_FLAG_INIT_DONE);
            delay_us(20);
            if !self.poll_bit(
                IWX_CSR_GP_CNTRL,
                IWX_CSR_GP_CNTRL_REG_FLAG_MAC_CLOCK_READY,
                IWX_CSR_GP_CNTRL_REG_FLAG_MAC_CLOCK_READY,
                25_000,
            ) {
                log::error!("timeout waiting for clock stabilization");
                return Err(Error::Timeout("clock stabilization"));
            }
            self.force_power_gating()?;
            self.sw_reset();
        }

        self.apm_init()?;
        self.init_msix_hw();
        self.enable_rfkill_int();
        self.check_rfkill();
        Ok(())
    }

    /// iwx_disable_rx_dma.
    fn disable_rx_dma(&mut self) {
        if self.nic_lock() {
            self.write_prph(IWX_RFH_RXF_DMA_CFG, 0);
            for _ in 0..1000 {
                if self.read_prph(IWX_RFH_GEN_STATUS) & IWX_RXF_DMA_IDLE != 0 {
                    break;
                }
                delay_us(10);
            }
            self.nic_unlock();
        }
    }

    /// iwx_stop_device, and of iwx_stop what is the transport's: the card back to rest, the
    /// rings empty, nothing remembered of commands on their way.
    pub fn stop_device(&mut self) {
        self.disable_interrupts();
        self.flags &= !IWX_FLAG_USE_ICT;

        self.disable_rx_dma();
        self.rxq.reset();
        for ring in &mut self.txq {
            ring.reset();
        }

        // Make sure (redundant) the request to stay awake is released.
        self.regs
            .clrbits(IWX_CSR_GP_CNTRL, IWX_CSR_GP_CNTRL_REG_FLAG_MAC_ACCESS_REQ);
        if self.nic_locks > 0 {
            log::warn!("{} active NIC locks forcefully cleared", self.nic_locks);
        }
        self.nic_locks = 0;

        // Stop the device, and put it in low power state.
        self.apm_stop();

        // Reset the on-board processor.
        self.sw_reset();

        // Upon stop the IVAR table gets erased, so MSI-X won't work: configure it again.
        self.conf_msix_hw(true);

        // Upon stop, the APM issues an interrupt if HW RF kill is set. Clear it again.
        self.disable_interrupts();

        // Even though the hardware is stopped, the RF kill interrupt is still wanted.
        self.enable_rfkill_int();
        self.check_rfkill();

        let _ = self.prepare_card_hw();

        for slot in &mut self.cmd_slots {
            *slot = CmdSlot::default();
        }
        self.events.clear();
        self.fatal = false;
    }

    /// iwx_nic_config: tells the card which radio the firmware file is for.
    fn nic_config(&mut self, fw_phy_config: u32) {
        let radio_cfg_type =
            (fw_phy_config & IWX_FW_PHY_CFG_RADIO_TYPE) >> IWX_FW_PHY_CFG_RADIO_TYPE_POS;
        let radio_cfg_step =
            (fw_phy_config & IWX_FW_PHY_CFG_RADIO_STEP) >> IWX_FW_PHY_CFG_RADIO_STEP_POS;
        let radio_cfg_dash =
            (fw_phy_config & IWX_FW_PHY_CFG_RADIO_DASH) >> IWX_FW_PHY_CFG_RADIO_DASH_POS;

        // IWX_CSR_HW_REV_STEP and IWX_CSR_HW_REV_DASH of the revision.
        let mut reg_val =
            ((self.hw_rev & 0x0000_000C) >> 2) << IWX_CSR_HW_IF_CONFIG_REG_POS_MAC_STEP;
        reg_val |= (self.hw_rev & 0x0000_0003) << IWX_CSR_HW_IF_CONFIG_REG_POS_MAC_DASH;

        reg_val |= radio_cfg_type << IWX_CSR_HW_IF_CONFIG_REG_POS_PHY_TYPE;
        reg_val |= radio_cfg_step << IWX_CSR_HW_IF_CONFIG_REG_POS_PHY_STEP;
        reg_val |= radio_cfg_dash << IWX_CSR_HW_IF_CONFIG_REG_POS_PHY_DASH;

        let mask = IWX_CSR_HW_IF_CONFIG_REG_MSK_MAC_DASH
            | IWX_CSR_HW_IF_CONFIG_REG_MSK_MAC_STEP
            | IWX_CSR_HW_IF_CONFIG_REG_MSK_PHY_STEP
            | IWX_CSR_HW_IF_CONFIG_REG_MSK_PHY_DASH
            | IWX_CSR_HW_IF_CONFIG_REG_MSK_PHY_TYPE
            | IWX_CSR_HW_IF_CONFIG_REG_BIT_RADIO_SI
            | IWX_CSR_HW_IF_CONFIG_REG_BIT_MAC_SI;

        let value = (self.regs.read(IWX_CSR_HW_IF_CONFIG_REG) & !mask) | reg_val;
        self.regs.write(IWX_CSR_HW_IF_CONFIG_REG, value);
    }

    /// iwx_nic_init and iwx_nic_rx_init.
    fn nic_init(&mut self, fw_phy_config: u32) -> Result<()> {
        let _ = self.apm_init();
        self.nic_config(fw_phy_config);

        // The firmware configures the receive side itself.
        self.regs
            .write8(IWX_CSR_INT_COALESCING, IWX_HOST_INT_TIMEOUT_DEF as u8);

        self.regs.setbits(IWX_CSR_MAC_SHADOW_REG_CTRL, 0x800f_ffff);
        Ok(())
    }

    /// iwx_get_crf_id: which radio and which chip, for the log.
    fn get_crf_id(&mut self) {
        // Enable access to peripheral registers.
        let value =
            self.read_prph_unlocked(IWX_WFPM_CTRL_REG) | IWX_WFPM_AUX_CTL_AUX_IF_MAC_OWNER_MSK;
        self.write_prph_unlocked(IWX_WFPM_CTRL_REG, value);

        self.hw_crf_id = self.read_prph_unlocked(IWX_SD_REG_VER);
        self.hw_cnv_id = self.read_prph_unlocked(IWX_CNVI_AUX_MISC_CHIP);
    }

    /// iwx_set_mac_addr_from_csr: the card's address, the manufacturer's if it programmed one.
    pub fn mac_addr_from_csr(&mut self) -> [u8; 6] {
        if !self.nic_lock() {
            return [0; 6];
        }
        // IWX_CSR_MAC_ADDR0_STRAP, _ADDR1_STRAP; then IWX_CSR_MAC_ADDR0_OTP, _ADDR1_OTP.
        let mut addr = api::flip_hw_address(
            self.regs.read(MAC_ADDR_FROM_CSR + 0x08),
            self.regs.read(MAC_ADDR_FROM_CSR + 0x0c),
        );
        if !api::is_valid_mac_addr(&addr) {
            addr = api::flip_hw_address(
                self.regs.read(MAC_ADDR_FROM_CSR),
                self.regs.read(MAC_ADDR_FROM_CSR + 0x04),
            );
        }
        self.nic_unlock();
        addr
    }

    // ---- Starting the firmware ----

    /// iwx_set_ltr: works around latency issues during the boot; the firmware sets it again.
    fn set_ltr(&mut self) {
        let ltr_val = IWX_CSR_LTR_LONG_VAL_AD_NO_SNOOP_REQ
            | ((IWX_CSR_LTR_LONG_VAL_AD_SCALE_USEC
                << IWX_CSR_LTR_LONG_VAL_AD_NO_SNOOP_SCALE_SHIFT)
                & IWX_CSR_LTR_LONG_VAL_AD_NO_SNOOP_SCALE_MASK)
            | ((250 << IWX_CSR_LTR_LONG_VAL_AD_NO_SNOOP_VAL_SHIFT)
                & IWX_CSR_LTR_LONG_VAL_AD_NO_SNOOP_VAL_MASK)
            | IWX_CSR_LTR_LONG_VAL_AD_SNOOP_REQ
            | ((IWX_CSR_LTR_LONG_VAL_AD_SCALE_USEC << IWX_CSR_LTR_LONG_VAL_AD_SNOOP_SCALE_SHIFT)
                & IWX_CSR_LTR_LONG_VAL_AD_SNOOP_SCALE_MASK)
            | (250 & IWX_CSR_LTR_LONG_VAL_AD_SNOOP_VAL);

        if !self.cfg.integrated {
            self.regs.write(IWX_CSR_LTR_LONG_VAL_AD, ltr_val);
        } else {
            self.write_prph(IWX_HPM_MAC_LTR_CSR, IWX_HPM_MAC_LRT_ENABLE_ALL);
            self.write_prph(IWX_HPM_UMAC_LTR, ltr_val);
        }
    }

    /// iwx_init_fw_sec: the sections into the memory the card reads them from, and where that is.
    fn init_fw_sec(&mut self, fw: &Firmware) -> api::ContextInfoDram {
        let layout = fw.image_layout(IWX_UCODE_TYPE_REGULAR);
        let mut ctxt_dram: api::ContextInfoDram = api::zeroed();
        let fill = |sections: &[crate::fw::Section], memory: &mut [Dma<[u8]>]| {
            let mut addrs = [0u64; IWX_MAX_DRAM_ENTRY as usize];
            for (i, (section, dma)) in sections.iter().zip(memory.iter_mut()).enumerate() {
                let data = fw.section_data(section);
                dma[..data.len()].copy_from_slice(data);
                addrs[i] = dma.physical() as u64;
            }
            addrs
        };
        ctxt_dram.lmac_img = fill(layout.lmac, &mut self.dram.lmac);
        ctxt_dram.umac_img = fill(layout.umac, &mut self.dram.umac);
        ctxt_dram.virtual_img = fill(layout.paging, &mut self.dram.paging);
        ctxt_dram
    }

    /// iwx_ctxt_info_init: writes what the card needs to start its firmware, and starts it.
    fn ctxt_info_init(&mut self, fw: &Firmware) -> Result<()> {
        let mut ctxt_info: ContextInfo = api::zeroed();

        ctxt_info.version.version = 0;
        ctxt_info.version.mac_id = self.regs.read(IWX_CSR_HW_REV) as u16;
        // The size is in words.
        ctxt_info.version.size = (std::mem::size_of::<ContextInfo>() / 4) as u16;

        // IWX_RX_QUEUE_CB_SIZE(IWX_MQ_RX_TABLE_SIZE): the ring's size as a power of two.
        let rx_cb_size = IWX_MQ_RX_TABLE_SIZE.ilog2();
        assert!(rx_cb_size < 0xf);
        ctxt_info.control.control_flags = IWX_CTXT_INFO_TFD_FORMAT_LONG
            | (rx_cb_size << IWX_CTXT_INFO_RB_CB_SIZE_POS)
            | (IWX_CTXT_INFO_RB_SIZE_4K << IWX_CTXT_INFO_RB_SIZE_POS);

        // The default receive queue.
        ctxt_info.rbd_cfg.free_rbd_addr = self.rxq.free_desc.physical() as u64;
        ctxt_info.rbd_cfg.used_rbd_addr = self.rxq.used_desc.physical() as u64;
        ctxt_info.rbd_cfg.status_wr_ptr = self.rxq.stat.physical() as u64;

        // The command queue. IWX_TFD_QUEUE_CB_SIZE(IWX_TX_RING_COUNT).
        let cmdq = &self.txq[IWX_DQA_CMD_QUEUE as usize];
        ctxt_info.hcmd_cfg.cmd_queue_addr = cmdq.desc.physical() as u64;
        ctxt_info.hcmd_cfg.cmd_queue_size = (IWX_TX_RING_COUNT.ilog2() - 3) as u8;

        ctxt_info.dram = self.init_fw_sec(fw);

        if fw.has_dbg_dest {
            // iwx_apply_debug_destination is not carried over.
            log::warn!("the firmware file names a debug destination; not applied");
        }

        *self.ctxt_info = ctxt_info;
        fence(Ordering::SeqCst);

        // The card expects a 64-bit address, but a single 64-bit write to this register does
        // not work on some cards.
        let paddr = self.ctxt_info.physical() as u64;
        self.regs.write(IWX_CSR_CTXT_INFO_BA, paddr as u32);
        self.regs
            .write(IWX_CSR_CTXT_INFO_BA + 4, (paddr >> 32) as u32);

        // Kick the firmware's self load.
        if !self.nic_lock() {
            return Err(Error::Busy);
        }
        self.set_ltr();
        self.write_prph(IWX_UREG_CPU_INIT_RUN, 1);
        self.nic_unlock();
        Ok(())
    }

    /// iwx_start_fw and the first half of iwx_load_firmware. The caller then waits for the
    /// firmware's ALIVE.
    pub fn start_fw(&mut self, fw: &Firmware) -> Result<()> {
        self.regs.write(IWX_CSR_INT, !0);

        self.disable_interrupts();

        // Make sure the rfkill handshake bits are cleared.
        self.regs
            .write(IWX_CSR_UCODE_DRV_GP1_CLR, IWX_CSR_UCODE_SW_BIT_RFKILL);
        self.regs.write(
            IWX_CSR_UCODE_DRV_GP1_CLR,
            IWX_CSR_UCODE_DRV_GP1_BIT_CMD_BLOCKED,
        );

        // Clear (again), then enable the firmware load interrupt.
        self.regs.write(IWX_CSR_INT, !0);

        self.nic_init(fw.phy_config)?;

        self.enable_fwload_interrupt();

        self.ctxt_info_init(fw)
    }

    // ---- Interrupts and what the firmware sends ----

    /// Looks at the card's interrupt causes and handles them: what the reference does in its
    /// interrupt handler. Safe to call at any time, with or without an interrupt having come.
    pub fn intr(&mut self) -> IntrOutcome {
        let mut outcome = if self.msix {
            self.intr_msix()
        } else {
            self.intr_legacy()
        };
        if outcome.any {
            self.intr_count += 1;
        }
        // Not in the reference, which has only interrupts to go by: whatever the causes said,
        // packets the card has put in the ring are taken.
        if self.rx_pending() && !self.fatal {
            self.notif_intr();
            outcome.rx = true;
        }
        outcome
    }

    /// The card has filled receive buffers the driver has not looked at yet. Read from memory
    /// the card writes, not from a register: asking costs nothing.
    pub fn rx_pending(&self) -> bool {
        self.rxq.closed_rb_num() & (RX_RING_COUNT - 1) != self.rxq.cur
    }

    /// iwx_intr_msix.
    fn intr_msix(&mut self) -> IntrOutcome {
        let mut outcome = IntrOutcome::default();
        let vector = 0;

        let mut inta_fh = self.regs.read(IWX_CSR_MSIX_FH_INT_CAUSES_AD);
        let mut inta_hw = self.regs.read(IWX_CSR_MSIX_HW_INT_CAUSES_AD);
        if inta_fh == 0 && inta_hw == 0 {
            // A look at the card between interrupts, or an interrupt whose cause an earlier
            // look has already taken. The card masks its interrupt when it sends one, and it must
            // not stay masked because the cause was handled before the interrupt was: the mask
            // is lifted here too (lifting one that is not set does nothing).
            self.regs.write(IWX_CSR_MSIX_AUTOMASK_ST_AD, 1 << vector);
            return outcome;
        }
        self.regs.write(IWX_CSR_MSIX_FH_INT_CAUSES_AD, inta_fh);
        self.regs.write(IWX_CSR_MSIX_HW_INT_CAUSES_AD, inta_hw);
        inta_fh &= self.fh_mask;
        inta_hw &= self.hw_mask;
        outcome.any = inta_fh != 0 || inta_hw != 0;

        if inta_fh & (IWX_MSIX_FH_INT_CAUSES_Q0 | IWX_MSIX_FH_INT_CAUSES_Q1) != 0 {
            self.notif_intr();
            outcome.rx = true;
        }

        if inta_hw & IWX_MSIX_HW_INT_CAUSES_REG_TOP_FATAL_ERR != 0 {
            log::error!("fatal hardware error");
            self.fatal = true;
            outcome.fatal = true;
            return outcome;
        }

        if inta_fh & IWX_MSIX_FH_INT_CAUSES_FH_ERR != 0
            || inta_hw & (IWX_MSIX_HW_INT_CAUSES_REG_SW_ERR | IWX_MSIX_HW_INT_CAUSES_REG_SW_ERR_V2)
                != 0
        {
            self.fatal_firmware_error();
            outcome.fatal = true;
            return outcome;
        }

        if inta_hw & IWX_MSIX_HW_INT_CAUSES_REG_RF_KILL != 0 {
            self.check_rfkill();
            outcome.rfkill = true;
        }

        if inta_hw & IWX_MSIX_HW_INT_CAUSES_REG_HW_ERR != 0 {
            log::error!("hardware error, stopping device");
            self.fatal = true;
            outcome.fatal = true;
            return outcome;
        }

        if inta_hw & IWX_MSIX_HW_INT_CAUSES_REG_ALIVE != 0 {
            self.alive_intr();
            outcome.alive = true;
        }

        // Before sending the interrupt the card masks it; writing its bit here enables it again.
        self.regs.write(IWX_CSR_MSIX_AUTOMASK_ST_AD, 1 << vector);
        outcome
    }

    /// iwx_intr: one message or the wire, with the causes in a table in memory (ICT).
    fn intr_legacy(&mut self) -> IntrOutcome {
        let mut outcome = IntrOutcome::default();
        self.regs.write(IWX_CSR_INT_MASK, 0);

        let mut r1;
        let mut r2 = 0;
        if self.flags & IWX_FLAG_USE_ICT != 0 {
            let mut tmp = self.ict_read(self.ict_cur);
            if tmp == 0 {
                self.regs.write(IWX_CSR_INT_MASK, self.intmask);
                return outcome;
            }
            r1 = 0;
            while tmp != 0 {
                r1 |= tmp;
                self.ict[self.ict_cur] = 0;
                self.ict_cur = (self.ict_cur + 1) % (IWX_ICT_SIZE as usize / 4);
                tmp = self.ict_read(self.ict_cur);
            }
            // "this is where the fun begins. don't ask"
            if r1 == 0xffff_ffff {
                r1 = 0;
            }
            // "i am not expected to understand this"
            if r1 & 0xc0000 != 0 {
                r1 |= 0x8000;
            }
            r1 = (0xff & r1) | ((0xff00 & r1) << 16);
        } else {
            r1 = self.regs.read(IWX_CSR_INT);
            if r1 == 0xffff_ffff || r1 & 0xffff_fff0 == 0xa5a5_a5a0 {
                return outcome;
            }
            r2 = self.regs.read(IWX_CSR_FH_INT_STATUS);
        }
        if r1 == 0 && r2 == 0 {
            self.regs.write(IWX_CSR_INT_MASK, self.intmask);
            return outcome;
        }
        outcome.any = true;

        self.regs.write(IWX_CSR_INT, r1 | !self.intmask);

        if r1 & IWX_CSR_INT_BIT_ALIVE != 0 {
            self.alive_intr();
            outcome.alive = true;
        }

        if r1 & IWX_CSR_INT_BIT_RF_KILL != 0 {
            self.check_rfkill();
            outcome.rfkill = true;
            self.regs.write(IWX_CSR_INT_MASK, self.intmask);
            return outcome;
        }

        if r1 & IWX_CSR_INT_BIT_SW_ERR != 0 {
            self.fatal_firmware_error();
            outcome.fatal = true;
            return outcome;
        }

        if r1 & IWX_CSR_INT_BIT_HW_ERR != 0 {
            log::error!("hardware error, stopping device");
            self.fatal = true;
            outcome.fatal = true;
            return outcome;
        }

        if r1 & IWX_CSR_INT_BIT_FH_TX != 0 {
            self.regs
                .write(IWX_CSR_FH_INT_STATUS, IWX_CSR_FH_INT_TX_MASK);
        }

        if r1 & (IWX_CSR_INT_BIT_FH_RX | IWX_CSR_INT_BIT_SW_RX | IWX_CSR_INT_BIT_RX_PERIODIC) != 0 {
            if r1 & (IWX_CSR_INT_BIT_FH_RX | IWX_CSR_INT_BIT_SW_RX) != 0 {
                self.regs
                    .write(IWX_CSR_FH_INT_STATUS, IWX_CSR_FH_INT_RX_MASK);
            }
            if r1 & IWX_CSR_INT_BIT_RX_PERIODIC != 0 {
                self.regs.write(IWX_CSR_INT, IWX_CSR_INT_BIT_RX_PERIODIC);
            }

            // The periodic interrupt is used as a one-shot: armed for 8 ms after a real
            // receive interrupt, to catch any dangling one.
            self.regs
                .write8(IWX_CSR_INT_PERIODIC_REG, IWX_CSR_INT_PERIODIC_DIS as u8);
            if r1 & (IWX_CSR_INT_BIT_FH_RX | IWX_CSR_INT_BIT_SW_RX) != 0 {
                self.regs
                    .write8(IWX_CSR_INT_PERIODIC_REG, IWX_CSR_INT_PERIODIC_ENA as u8);
            }

            self.notif_intr();
            outcome.rx = true;
        }

        self.regs.write(IWX_CSR_INT_MASK, self.intmask);
        outcome
    }

    fn ict_read(&self, idx: usize) -> u32 {
        unsafe { std::ptr::read_volatile(self.ict.as_ptr().add(idx)) }
    }

    /// The ALIVE cause: the firmware has now configured the receive side.
    fn alive_intr(&mut self) {
        for idx in 0..RX_RING_COUNT {
            self.rxq.update_desc(idx);
        }
        fence(Ordering::SeqCst);
        self.regs.write(IWX_RFH_Q0_FRBDCB_WIDX_TRG, 8);
    }

    /// A firmware error: its logs to the driver's log (the main aid in a bring-up), and nothing
    /// more is asked of the firmware.
    fn fatal_firmware_error(&mut self) {
        if !self.fatal {
            self.fatal = true;
            self.nic_error();
            self.dump_driver_status();
        }
        log::error!("fatal firmware error");
    }

    /// iwx_notif_intr: takes every receive buffer the card has filled since the last time.
    fn notif_intr(&mut self) {
        let hw = self.rxq.closed_rb_num() & (RX_RING_COUNT - 1);
        while self.rxq.cur != hw {
            self.rx_buf(self.rxq.cur);
            self.rxq.cur = (self.rxq.cur + 1) % RX_RING_COUNT;
        }

        // Tell the firmware what has been processed. "Seems like the hardware gets upset
        // unless we align the write by 8??"
        let hw = if hw == 0 { RX_RING_COUNT - 1 } else { hw - 1 };
        self.regs
            .write(IWX_RFH_Q0_FRBDCB_WIDX_TRG, (hw & !7) as u32);
    }

    /// iwx_rx_pkt, the part that is the transport's: the packets of one receive buffer, each
    /// queued for the layer above, and commands marked as answered.
    fn rx_buf(&mut self, ring_idx: usize) {
        // The card wrote this memory; it is copied once and then read from the copy.
        let mut buf = vec![0u8; RBUF_SIZE];
        unsafe {
            std::ptr::copy_nonoverlapping(
                self.rxq.bufs[ring_idx].virt().cast::<u8>(),
                buf.as_mut_ptr(),
                RBUF_SIZE,
            );
        }

        let minsz = RX_PACKET_HDR_LEN;
        let mut offset = 0;
        while offset + minsz < RBUF_SIZE {
            let len_n_flags = u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap());
            let hdr: CmdHeader = api::read(&buf[offset + 4..]).unwrap();
            let qid = hdr.qid;
            let idx = hdr.idx;
            let mut code = api::wide_id(u32::from(hdr.flags), u32::from(hdr.code));

            // iwx_rx_pkt_valid.
            if (qid & !0x80 == 0 && idx == 0 && code == 0)
                || len_n_flags == IWX_FH_RSCSR_FRAME_INVALID
            {
                break;
            }

            // Commands without a group are sent in the "long" group, which firmware since
            // API 50 insists on; their answers get the group taken off again.
            if u32::from(api::cmd_groupid(code)) == IWX_LONG_GROUP
                && usize::from(qid) == IWX_DQA_CMD_QUEUE as usize
                && self.cmd_slots[usize::from(idx)].narrow
            {
                code = u32::from(api::cmd_opcode(code));
            }

            let len = 4 + (len_n_flags & IWX_FH_RSCSR_FRAME_SIZE_MSK) as usize;
            if len < minsz || len > RBUF_SIZE - offset {
                break;
            }

            let packet = Packet {
                code,
                qid,
                idx,
                hdr_flags: hdr.flags,
                len_n_flags,
                data: buf[offset + minsz..offset + len].to_vec(),
            };

            // The firmware sets bit 7 when the packet is not an answer to a command.
            if qid & 0x80 == 0 {
                self.cmd_done(&packet);
                self.events.push_back(packet);
            } else if self.events.len() < PACKETS_MAX {
                self.events.push_back(packet);
            } else {
                // What the air sends faster than the driver looks at it is lost, not kept.
                self.rx_overrun = self.rx_overrun.saturating_add(1);
                if self.rx_overrun == 1 {
                    log::warn!(
                        "packets from the card arrive faster than they are handled; some are lost"
                    );
                }
            }

            offset += len.next_multiple_of(IWX_FH_RSCSR_FRAME_ALIGN as usize);
        }
    }

    /// iwx_cmd_done, and the keeping of the answer that iwx_rx_pkt does for the commands it
    /// knows. Any answer on the command queue ends the wait for its command.
    fn cmd_done(&mut self, packet: &Packet) {
        if usize::from(packet.qid) != IWX_DQA_CMD_QUEUE as usize {
            return; // Not a command ack.
        }
        let slot = &mut self.cmd_slots[usize::from(packet.idx)];
        if slot.want_resp {
            if u32::from(packet.hdr_flags) & IWX_CMD_FAILED_MSK != 0 {
                slot.failed = true;
            } else {
                slot.resp = Some(packet.clone());
            }
        }
        slot.done = true;

        let ring = &mut self.txq[IWX_DQA_CMD_QUEUE as usize];
        if ring.queued == 0 {
            log::warn!("unexpected firmware response to command {:#x}", packet.code);
        } else {
            ring.queued -= 1;
        }
    }

    // ---- Commands ----

    /// iwx_send_cmd: puts a command in the command ring and, unless `flags` has IWX_CMD_ASYNC,
    /// waits for the firmware to answer it. With IWX_CMD_WANT_RESP the answer is returned.
    pub fn send_cmd(&mut self, id: u32, flags: u32, payload: &[u8]) -> Result<Option<Packet>> {
        if self.fatal {
            return Err(Error::Dead);
        }
        let asynchronous = flags & IWX_CMD_ASYNC != 0;
        let want_resp = flags & IWX_CMD_WANT_RESP != 0;
        assert!(!(asynchronous && want_resp));
        let paylen = payload.len();
        let hdrlen = std::mem::size_of::<CmdHeaderWide>();
        if paylen > IWX_MAX_CMD_PAYLOAD_SIZE as usize {
            log::error!("firmware command too long ({} bytes)", hdrlen + paylen);
            return Err(Error::Invalid("command too long"));
        }

        let ring = &mut self.txq[IWX_DQA_CMD_QUEUE as usize];
        let idx = ring.cur;
        if self.cmd_slots[idx].want_resp && !self.cmd_slots[idx].done {
            return Err(Error::NoSpace);
        }

        // Commands of group 0 are sent as of the "long" group, and marked so.
        let mut code = id;
        let narrow = api::cmd_groupid(code) == 0;
        if narrow {
            code = api::wide_id(IWX_LONG_GROUP, code);
        }
        self.cmd_slots[idx] = CmdSlot {
            narrow,
            want_resp,
            ..CmdSlot::default()
        };

        let hdr = CmdHeaderWide {
            opcode: api::cmd_opcode(code),
            group_id: api::cmd_groupid(code),
            idx: idx as u8,
            qid: ring.qid as u8,
            length: paylen as u16,
            reserved: 0,
            version: api::cmd_version(code),
        };
        let cmd = &mut ring.cmd[idx];
        cmd.fill(0);
        cmd[..hdrlen].copy_from_slice(api::bytes_of(&hdr));
        cmd[hdrlen..hdrlen + paylen].copy_from_slice(payload);
        let paddr = cmd.physical() as u64;

        // The first 20 bytes in one piece, the rest in a second.
        let first = IWX_FIRST_TB_SIZE as usize;
        let total = hdrlen + paylen;
        let mut desc: TfhTfd = api::zeroed();
        let mut tbs = desc.tbs;
        tbs[0] = TfhTb {
            tb_len: total.min(first) as u16,
            addr: paddr,
        };
        if total > first {
            tbs[1] = TfhTb {
                tb_len: (total - first) as u16,
                addr: paddr + first as u64,
            };
            desc.num_tbs = 2;
        } else {
            desc.num_tbs = 1;
        }
        desc.tbs = tbs;
        ring.desc[idx] = desc;
        fence(Ordering::SeqCst);

        // Kick the command ring.
        log::debug!("sending command {code:#x} ({paylen} bytes) at {idx}");
        ring.queued += 1;
        ring.cur = (ring.cur + 1) % TX_RING_COUNT;
        ring.cur_hw = (ring.cur_hw + 1) % IWX_TFD_QUEUE_SIZE_MAX as usize;
        self.regs.write(
            IWX_HBUS_TARG_WRPTR,
            (ring.qid as u32) << 16 | ring.cur_hw as u32,
        );

        if asynchronous {
            return Ok(None);
        }

        let start = Instant::now();
        while !self.cmd_slots[idx].done {
            self.intr();
            if self.fatal {
                self.cmd_slots[idx] = CmdSlot::default();
                return Err(Error::Dead);
            }
            if self.cmd_slots[idx].done {
                break;
            }
            if start.elapsed() > Duration::from_secs(1) {
                log::error!("no answer to command {code:#x} at {idx}");
                self.cmd_slots[idx] = CmdSlot::default();
                return Err(Error::Timeout("answer to a command"));
            }
            std::thread::yield_now();
        }

        // The firmware has taken the command: what it held (a key, among others) need not stay
        // in the ring until the place is used again.
        self.txq[IWX_DQA_CMD_QUEUE as usize].cmd[idx][hdrlen..hdrlen + paylen].fill(0);

        let slot = std::mem::take(&mut self.cmd_slots[idx]);
        if !want_resp {
            return Ok(None);
        }
        match slot.resp {
            Some(resp) if !slot.failed => Ok(Some(resp)),
            _ => Err(Error::CmdFailed(id)),
        }
    }

    // ---- Frames ----

    /// iwx_reset_tx_ring, for iwx_enable_txq and iwx_disable_txq.
    pub fn txq_reset(&mut self, qid: usize) {
        self.txq[qid].reset();
    }

    /// Where a ring's byte count table and its descriptors are, for the firmware.
    pub fn txq_addrs(&self, qid: usize) -> (u64, u64) {
        (
            self.txq[qid].bc_tbl.physical() as u64,
            self.txq[qid].desc.physical() as u64,
        )
    }

    /// ring->cur_hw: where the next frame goes, as the card counts.
    pub fn txq_cur_hw(&self, qid: usize) -> usize {
        self.txq[qid].cur_hw
    }

    /// How many frames of a ring are on their way.
    pub fn txq_queued(&self, qid: usize) -> usize {
        self.txq[qid].queued
    }

    /// The ring has reached the mark above which the reference stops taking frames.
    pub fn txq_full(&self, qid: usize) -> bool {
        self.txq[qid].queued > IWX_TX_RING_HIMARK as usize
    }

    /// The part of iwx_tx that fills the ring: a frame (from its 802.11 header on, the header
    /// `hdrlen` bytes long) with what `link::tx_params` decided for it, and the card told.
    pub fn tx(
        &mut self,
        qid: usize,
        frame: &[u8],
        hdrlen: usize,
        params: crate::link::TxParams,
    ) -> Result<()> {
        if self.fatal {
            return Err(Error::Dead);
        }
        if hdrlen > frame.len() {
            return Err(Error::Invalid("frame shorter than its header"));
        }
        let ring = &mut self.txq[qid];
        if ring.queued >= TX_RING_COUNT - 1 {
            return Err(Error::NoSpace);
        }
        let idx = ring.cur;
        let cmd = crate::link::tx_device_cmd(ring.qid as u8, idx as u8, frame, hdrlen, params);
        let payload = &frame[hdrlen..];
        if cmd.len() > TX_PAYLOAD_OFFSET || TX_PAYLOAD_OFFSET + payload.len() > CMD_BUF_SIZE {
            return Err(Error::Invalid("frame too long"));
        }
        let first = IWX_FIRST_TB_SIZE as usize;

        let buf = &mut ring.cmd[idx];
        buf[..cmd.len()].copy_from_slice(&cmd);
        buf[TX_PAYLOAD_OFFSET..TX_PAYLOAD_OFFSET + payload.len()].copy_from_slice(payload);
        let paddr = buf.physical() as u64;

        // The first 20 bytes of the command, the rest of it with the frame's header, and the
        // frame's body.
        let mut desc: TfhTfd = api::zeroed();
        let mut tbs = desc.tbs;
        tbs[0] = TfhTb {
            tb_len: first as u16,
            addr: paddr,
        };
        tbs[1] = TfhTb {
            tb_len: (cmd.len() - first) as u16,
            addr: paddr + first as u64,
        };
        let mut num_tbs = 2;
        if !payload.is_empty() {
            tbs[2] = TfhTb {
                tb_len: payload.len() as u16,
                addr: paddr + TX_PAYLOAD_OFFSET as u64,
            };
            num_tbs = 3;
        }
        desc.tbs = tbs;
        desc.num_tbs = num_tbs;
        ring.desc[idx] = desc;
        ring.bc_tbl[idx] = crate::link::byte_count_entry(frame.len() as u16, num_tbs);
        ring.in_use[idx] = true;
        fence(Ordering::SeqCst);

        // Kick the ring.
        ring.cur = (ring.cur + 1) % TX_RING_COUNT;
        ring.cur_hw = (ring.cur_hw + 1) % IWX_TFD_QUEUE_SIZE_MAX as usize;
        ring.queued += 1;
        self.regs.write(
            IWX_HBUS_TARG_WRPTR,
            (ring.qid as u32) << 16 | ring.cur_hw as u32,
        );
        Ok(())
    }

    /// iwx_txq_advance with iwx_clear_tx_desc and iwx_txd_done: the frames before place `idx`
    /// are done with.
    pub fn txq_advance(&mut self, qid: usize, idx: usize) {
        if idx >= IWX_TFD_QUEUE_SIZE_MAX as usize {
            return;
        }
        let ring = &mut self.txq[qid];
        while ring.tail_hw != idx {
            if ring.in_use[ring.tail] {
                // The first piece is never cleared.
                let mut desc = ring.desc[ring.tail];
                let mut tbs = desc.tbs;
                for tb in tbs.iter_mut().skip(1) {
                    *tb = api::zeroed();
                }
                desc.tbs = tbs;
                desc.num_tbs = 1;
                ring.desc[ring.tail] = desc;
                ring.bc_tbl[ring.tail] = crate::link::byte_count_entry(0, 0);
                ring.in_use[ring.tail] = false;
                ring.queued = ring.queued.saturating_sub(1);
            }
            ring.tail = (ring.tail + 1) % TX_RING_COUNT;
            ring.tail_hw = (ring.tail_hw + 1) % IWX_TFD_QUEUE_SIZE_MAX as usize;
        }
    }

    // ---- The firmware's error logs ----

    /// iwx_nic_error.
    pub fn nic_error(&mut self) {
        const NAMES: [&str; 38] = [
            "valid",
            "error_id",
            "trm_hw_status0",
            "trm_hw_status1",
            "branchlink2",
            "interruptlink1",
            "interruptlink2",
            "data1",
            "data2",
            "data3",
            "beacon time",
            "tsf low",
            "tsf hi",
            "time gp1",
            "time gp2",
            "uCode revision type",
            "uCode version major",
            "uCode version minor",
            "hw version",
            "board version",
            "log_pc",
            "frame_ptr",
            "stack_ptr",
            "hcmd",
            "isr0",
            "isr1",
            "isr2",
            "isr3",
            "isr4",
            "last cmd Id",
            "wait_event",
            "l2p_control",
            "l2p_duration",
            "l2p_mhvalid",
            "l2p_addr_match",
            "lmpm_pmg_sel",
            "timestamp",
            "flow_handler",
        ];
        log::error!("dumping device error log");
        let base = self.error_tables.lmac[0];
        if base < 0x400000 {
            log::error!("Invalid error log pointer {base:#010x}");
            return;
        }
        // struct iwx_error_event_table: 38 words.
        let Ok(table) = self.read_mem(base, 38) else {
            log::error!("reading errlog failed");
            return;
        };
        if table[0] == 0 {
            log::error!("errlog not found, skipping");
        } else {
            log::error!("Start Error Log Dump:");
            log::error!("Status: {:#x}, count: {}", self.flags, table[0]);
            log::error!("{:#010X} | {}", table[1], desc_lookup(table[1]));
            // The reference leaves out log_pc, frame_ptr and stack_ptr; they cost nothing.
            for (value, name) in table.iter().zip(NAMES).skip(2) {
                log::error!("{value:08X} | {name}");
            }
        }

        if self.error_tables.umac != 0 {
            self.nic_umac_error();
        }
    }

    /// iwx_nic_umac_error.
    fn nic_umac_error(&mut self) {
        const NAMES: [&str; 15] = [
            "valid",
            "error_id",
            "umac branchlink1",
            "umac branchlink2",
            "umac interruptlink1",
            "umac interruptlink2",
            "umac data1",
            "umac data2",
            "umac data3",
            "umac major",
            "umac minor",
            "frame pointer",
            "stack pointer",
            "last host cmd",
            "isr status reg",
        ];
        let base = self.error_tables.umac;
        if base < 0x400000 {
            log::error!("Invalid error log pointer {base:#010x}");
            return;
        }
        // struct iwx_umac_error_event_table: 15 words.
        let Ok(table) = self.read_mem(base, 15) else {
            log::error!("reading errlog failed");
            return;
        };
        if table[0] != 0 {
            log::error!("Start UMAC Error Log Dump:");
            log::error!("Status: {:#x}, count: {}", self.flags, table[0]);
        }
        log::error!("{:#010X} | {}", table[1], desc_lookup(table[1]));
        for (value, name) in table.iter().zip(NAMES).skip(2) {
            log::error!("{value:#010X} | {name}");
        }
    }

    /// iwx_dump_driver_status.
    pub fn dump_driver_status(&self) {
        log::error!("driver status:");
        for (i, ring) in self.txq.iter().enumerate() {
            log::error!(
                "  tx ring {:2}: qid={:<2} cur={:<3} cur_hw={:<3} queued={:<3}",
                i,
                ring.qid,
                ring.cur,
                ring.cur_hw,
                ring.queued
            );
        }
        log::error!("  rx ring: cur={}", self.rxq.cur);
    }

    /// Not in the reference: the registers that tell why a firmware did not start, for the log.
    pub fn dump_boot_state(&mut self) {
        log::error!(
            "CSR: hw_if_config {:#010x} int {:#010x} int_mask {:#010x} fh_int {:#010x} reset {:#010x} gp_cntrl {:#010x}",
            self.regs.read(IWX_CSR_HW_IF_CONFIG_REG),
            self.regs.read(IWX_CSR_INT),
            self.regs.read(IWX_CSR_INT_MASK),
            self.regs.read(IWX_CSR_FH_INT_STATUS),
            self.regs.read(IWX_CSR_RESET),
            self.regs.read(IWX_CSR_GP_CNTRL),
        );
        if self.msix {
            log::error!(
                "MSI-X: fh causes {:#010x} mask {:#010x}, hw causes {:#010x} mask {:#010x}, automask {:#010x}",
                self.regs.read(IWX_CSR_MSIX_FH_INT_CAUSES_AD),
                self.regs.read(IWX_CSR_MSIX_FH_INT_MASK_AD),
                self.regs.read(IWX_CSR_MSIX_HW_INT_CAUSES_AD),
                self.regs.read(IWX_CSR_MSIX_HW_INT_MASK_AD),
                self.regs.read(IWX_CSR_MSIX_AUTOMASK_ST_AD),
            );
        }
        log::error!(
            "rx ring: card at {}, driver at {}",
            self.rxq.closed_rb_num(),
            self.rxq.cur
        );
        if self.nic_lock() {
            log::error!(
                "secure boot status: cpu1 {:#010x} cpu2 {:#010x}, ucode load status {:#010x}",
                self.read_prph(IWX_UMAG_SB_CPU_1_STATUS),
                self.read_prph(IWX_UMAG_SB_CPU_2_STATUS),
                self.read_prph(IWX_UREG_UCODE_LOAD_STATUS),
            );
            self.nic_unlock();
        }
    }
}

/// iwx_desc_lookup: the name of a firmware error.
fn desc_lookup(num: u32) -> &'static str {
    const ADVANCED_LOOKUP: [(&str, u32); 19] = [
        ("NMI_INTERRUPT_WDG", 0x34),
        ("SYSASSERT", 0x35),
        ("UCODE_VERSION_MISMATCH", 0x37),
        ("BAD_COMMAND", 0x38),
        ("BAD_COMMAND", 0x39),
        ("NMI_INTERRUPT_DATA_ACTION_PT", 0x3C),
        ("FATAL_ERROR", 0x3D),
        ("NMI_TRM_HW_ERR", 0x46),
        ("NMI_INTERRUPT_TRM", 0x4C),
        ("NMI_INTERRUPT_BREAK_POINT", 0x54),
        ("NMI_INTERRUPT_WDG_RXF_FULL", 0x5C),
        ("NMI_INTERRUPT_WDG_NO_RBD_RXF_FULL", 0x64),
        ("NMI_INTERRUPT_HOST", 0x66),
        ("NMI_INTERRUPT_LMAC_FATAL", 0x70),
        ("NMI_INTERRUPT_UMAC_FATAL", 0x71),
        ("NMI_INTERRUPT_OTHER_LMAC_FATAL", 0x73),
        ("NMI_INTERRUPT_ACTION_PT", 0x7C),
        ("NMI_INTERRUPT_UNKNOWN", 0x84),
        ("NMI_INTERRUPT_INST_ACTION_PT", 0x86),
    ];
    // IWX_FW_SYSASSERT_CPU_MASK.
    let num = num & !0xf000_0000;
    ADVANCED_LOOKUP
        .iter()
        .find(|(_, n)| *n == num)
        .map_or("ADVANCED_SYSASSERT", |(name, _)| name)
}
