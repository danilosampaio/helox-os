//! Driver for the Intel Wi-Fi 6 AX200 (PCI 8086:2723), after OpenBSD's iwx(4).
//!
//! It starts the card's firmware, scans, joins an open or WPA2 network on order and carries its
//! traffic as a network adapter of Redox (802.11a/g rates only: no HT, VHT or HE yet).
//!
//! - `reg`: the constants of the reference's headers (generated, see tools/gen_reg.py).
//! - `fw`: the firmware file.
//! - `api`: the layouts of the start-up's and the scan's commands, and reading received frames.
//! - `link`: the layouts and arithmetic of joining a network and transmitting.
//! - `wifi`: the list of networks, and the texts and orders of the `wifi` scheme.
//! - `trans`: the card itself: registers, rings, interrupts, sending commands and frames.
//! - `mvm`: what is said to the firmware and when: start-up, configuration, scan.
//! - `sta`: joining a network, its keys, its frames in and out.
//! - `scheme`: the network adapter and the `wifi` scheme.
//!
//! `fw`, `api`, `link` and `wifi` do not touch the card and are tested on the build machine: see
//! hosttest.

use std::cell::RefCell;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::rc::Rc;
use std::time::{Duration, Instant};

use common::MemoryType;
use driver_network::NetworkScheme;
use event::{user_data, EventQueue};
use pcid_interface::irq_helpers::{pci_allocate_interrupt_vector, Msix};
use pcid_interface::PciFunctionHandle;
use syscall::data::TimeSpec;

mod api;
mod fw;
mod guard;
mod link;
mod mvm;
mod reg;
mod scheme;
mod sta;
mod trans;
mod wifi;

/// How often the card is looked at without an interrupt and the clocks of scans and of
/// connections advanced: normally, and while an answer from the network is being waited for.
const TICK: Duration = Duration::from_secs(1);
const TICK_IN_A_HURRY: Duration = Duration::from_millis(100);

/// Asks the clock for an event `after` from now.
fn arm_timer(time_file: &mut File, after: Duration) {
    let mut time = TimeSpec::default();
    time_file
        .read_exact(&mut time)
        .expect("iwlwifid: failed to read the time");
    let nanos = i64::from(time.tv_nsec) + i64::from(after.subsec_nanos());
    time.tv_sec += after.as_secs() as i64 + nanos / 1_000_000_000;
    time.tv_nsec = (nanos % 1_000_000_000) as i32;
    time_file
        .write_all(&time)
        .expect("iwlwifid: failed to set the timer");
}

fn main() {
    pcid_interface::pci_daemon(daemon);
}

fn daemon(daemon: daemon::Daemon, mut pcid_handle: PciFunctionHandle) -> ! {
    let pci_config = pcid_handle.config();

    let mut name = pci_config.func.name();
    name.push_str("_iwlwifi");

    common::setup_logging(
        "net",
        "pci",
        &name,
        common::output_level(),
        common::file_level(),
    );

    let cfg = &trans::AX200;
    log::info!("{} {}", cfg.name, pci_config.func.display());

    // The firmware file is read before anything else: later, in the null namespace, no file
    // can be opened.
    let firmware = std::fs::read(cfg.fw_path)
        .map_err(|error| error.to_string())
        .and_then(|raw| fw::Firmware::parse(raw).map_err(|error| error.to_string()));
    let firmware = match firmware {
        Ok(firmware) => firmware,
        Err(error) => {
            log::error!("could not read firmware {}: {error}", cfg.fw_path);
            daemon.ready();
            std::process::exit(1);
        }
    };
    log::info!(
        "firmware {} ({}), scan command version {}, ALIVE version {}",
        firmware.version,
        firmware.human_readable,
        firmware.lookup_cmd_ver(reg::IWX_LONG_GROUP, reg::IWX_SCAN_REQ_UMAC),
        firmware.lookup_notif_ver(reg::IWX_LEGACY_GROUP, reg::IWX_ALIVE)
    );

    let (regs, regs_len) = {
        let bar = unsafe { pcid_handle.map_bar(0, MemoryType::Uncacheable) };
        (bar.ptr.as_ptr(), bar.bar_size)
    };

    // One vector for everything, MSI-X when the card has it, as the reference: on a shared
    // interrupt line the driver would be woken for other devices' interrupts.
    let msix = pcid_handle
        .fetch_all_features()
        .iter()
        .any(|feature| feature.is_msix());
    let irq = if msix {
        Msix::enable(&mut pcid_handle, "iwlwifid").alloc()
    } else {
        pci_allocate_interrupt_vector(&mut pcid_handle, "iwlwifid")
    };
    log::info!(
        "interrupts by {}",
        if msix {
            "MSI-X"
        } else {
            "MSI or the interrupt line"
        }
    );

    let mut time_file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/scheme/time/{}", syscall::CLOCK_MONOTONIC))
        .expect("iwlwifid: failed to open the clock");

    // The system's random numbers, for the nonces of key handshakes.
    let rand = File::open("/scheme/rand").expect("iwlwifid: failed to open the random numbers");

    let trans =
        match unsafe { trans::Trans::new(regs, regs_len, pcid_handle, msix, cfg, &firmware) } {
            Ok(trans) => trans,
            Err(error) => {
                log::error!("could not set up the card: {error}");
                daemon.ready();
                std::process::exit(1);
            }
        };
    log::info!(
        "hw rev {:#x}, rf id {:#x}, crf id {:#x}, cnv id {:#x}",
        trans.hw_rev,
        trans.hw_rf_id,
        trans.hw_crf_id,
        trans.hw_cnv_id
    );

    // The firmware is started once here, for the card's address: the network stack asks for it
    // as soon as the adapter exists.
    let mvm = Rc::new(RefCell::new(mvm::Mvm::new(
        trans,
        firmware,
        sta::Station::new(rand),
    )));
    if let Err(error) = mvm.borrow_mut().preinit() {
        log::error!("could not read the card's data: {error}");
    }

    // The ending of the adapter's name is what tells the network stack that it is a wireless one.
    let mut net = NetworkScheme::new(
        || scheme::Adapter(Rc::clone(&mvm)),
        daemon,
        format!("network.{name}"),
    );
    let mut wifi = scheme::WifiScheme::new(Rc::clone(&mvm));

    user_data! {
        enum Source {
            Irq,
            Time,
            Net,
            Wifi,
        }
    }
    let event_queue = EventQueue::<Source>::new().expect("iwlwifid: could not create event queue");
    let subscribe = |fd: usize, source: Source| {
        event_queue
            .subscribe(fd, source, event::EventFlags::READ)
            .expect("iwlwifid: could not listen for events");
    };
    subscribe(irq.irq_handle().as_raw_fd() as usize, Source::Irq);
    subscribe(time_file.as_raw_fd() as usize, Source::Time);
    subscribe(net.event_handle().raw(), Source::Net);
    subscribe(wifi.event_handle().raw(), Source::Wifi);

    libredox::call::setrens(0, 0).expect("iwlwifid: failed to enter null namespace");

    {
        let mut mvm = mvm.borrow_mut();
        if let Err(error) = mvm.bring_up() {
            log::error!("could not start the card: {error}");
            mvm.schedule_restart();
        }
    }

    let mut next_tick = Instant::now() + TICK;
    arm_timer(&mut time_file, TICK);
    let mut events = event_queue.map(|e| e.expect("iwlwifid: failed to get next event"));
    // What the last turn left undone (`Mvm::work` acts on a bounded number of frames a turn) is
    // gone on with at once, without waiting for an event; the turn is the same either way, so
    // that the card, the schemes and the clock are all served however much the air has to say.
    let mut work_left = false;
    loop {
        let source = if work_left {
            None
        } else {
            Some(
                events
                    .next()
                    .expect("iwlwifid: the event queue ended")
                    .user_data,
            )
        };
        if let Some(Source::Irq) = source {
            let mut count = [0u8; 8];
            irq.irq_handle().read(&mut count).unwrap();
            mvm.borrow_mut().irq_events += 1;
            irq.irq_handle().write(&count).unwrap();
        }
        // Whatever woke the loop: the card is looked at if it interrupted or has packets waiting
        // (which is read from memory, so that an interrupt gone missing costs little), orders are
        // taken, what is due is done, and the network stack is given and asked for frames. No
        // borrow of the driver's state is held across the schemes' turns, which borrow it
        // themselves.
        {
            let mut mvm = mvm.borrow_mut();
            if matches!(source, Some(Source::Irq)) || mvm.trans.rx_pending() {
                mvm.poll();
            }
        }
        wifi.tick();
        {
            let mut mvm = mvm.borrow_mut();
            // The clock's event is not relied on alone to tell that a tick is due.
            if matches!(source, Some(Source::Time)) || Instant::now() >= next_tick {
                mvm.tick();
                let tick = if mvm.in_a_hurry() {
                    TICK_IN_A_HURRY
                } else {
                    TICK
                };
                next_tick = Instant::now() + tick;
                arm_timer(&mut time_file, tick);
            }
            mvm.work();
            work_left = mvm.work_left();
        }
        // An error here is the stack not taking notice of waiting frames just now; it is told
        // again on the next turn.
        if let Err(error) = net.tick().and_then(|()| net.notify_readers()) {
            log::debug!("network scheme: {error}");
        }
    }
}
