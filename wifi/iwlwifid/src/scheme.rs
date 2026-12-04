//! The driver's two faces to the rest of the system: the network adapter the network stack reads
//! Ethernet frames from and writes them to, and the `wifi` scheme with its three files.
//!
//! - `status`, for anyone to read: where the driver stands (`wifi::Status::text`).
//! - `networks`, for anyone to read: the networks heard (`wifi::BssTable::networks_text`).
//! - `control`, for root to write: one order per write (`wifi::Order::parse`).
//!
//! Anyone may open the two texts any number of times and keep them open: an open file holds no
//! text of its own, only a claim on one that all readers share (`wifi::Snapshots`).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use driver_network::NetworkAdapter;
use libredox::Fd;
use redox_scheme::{CallerCtx, Socket};
use scheme_utils::{
    resource_scheme, FpathWriter, ReadinessBased, ResourceOpenResult, ResourceSync,
};
use syscall::schemev2::NewFdFlags;
use syscall::{Error, Result, Stat, EACCES, EINVAL, ENOENT, ESTALE, MODE_FILE};

use crate::mvm::Mvm;
use crate::wifi::{Order, Snapshots};

/// The card as the network stack sees it.
pub struct Adapter(pub Rc<RefCell<Mvm>>);

impl NetworkAdapter for Adapter {
    fn mac_address(&mut self) -> [u8; 6] {
        self.0.borrow().nvm.hw_addr
    }

    fn available_for_read(&mut self) -> usize {
        self.0.borrow().rx_available()
    }

    fn read_packet(&mut self, buf: &mut [u8]) -> Result<Option<usize>> {
        Ok(self.0.borrow_mut().rx_pop().map(|frame| {
            let len = frame.len().min(buf.len());
            buf[..len].copy_from_slice(&frame[..len]);
            len
        }))
    }

    fn write_packet(&mut self, buf: &[u8]) -> Result<usize> {
        // Never an error and never a wait: what cannot be sent now is lost, as on the air.
        self.0.borrow_mut().tx_ethernet(buf);
        Ok(buf.len())
    }
}

resource_scheme! {
    WifiSchemeImpl<>;
    type SchemeData = WifiData;

    enum WifiResource {
        SchemeRoot(SchemeRoot),
        Text(Text),
        Control(Control),
    }
}

struct WifiData {
    mvm: Rc<RefCell<Mvm>>,
    status: Snapshots,
    networks: Snapshots,
    /// Which state of the list of networks the last text of `networks` was made from.
    networks_version: Option<u64>,
}

#[derive(Debug)]
struct SchemeRoot;

impl ResourceSync for SchemeRoot {
    type SchemeData = WifiData;
    type ResourceEnum = WifiResource;

    fn openat(
        &mut self,
        scheme_data: &mut Self::SchemeData,
        path: &str,
        _flags: usize,
        _fcntl_flags: u32,
        ctx: &CallerCtx,
    ) -> Result<ResourceOpenResult<Self::ResourceEnum>> {
        let mvm = scheme_data.mvm.borrow();
        let data = match path.trim_matches('/') {
            // What a file says is fixed when it is opened: a reader in several steps gets one text.
            "status" => WifiResource::Text(Text {
                name: "status",
                content: scheme_data.status.publish(mvm.status().text().as_bytes()),
            }),
            "networks" => {
                // The list is sorted and written out when it has changed, not for every reader.
                let version = Some(mvm.bss.version());
                let content = match scheme_data.networks.latest() {
                    Some(text) if scheme_data.networks_version == version => text,
                    _ => {
                        scheme_data.networks_version = version;
                        scheme_data
                            .networks
                            .publish(mvm.bss.networks_text().as_bytes())
                    }
                };
                WifiResource::Text(Text {
                    name: "networks",
                    content,
                })
            }
            "control" if ctx.uid == 0 => WifiResource::Control(Control),
            "control" => return Err(Error::new(EACCES)),
            _ => return Err(Error::new(ENOENT)),
        };
        Ok(ResourceOpenResult::ThisScheme {
            data,
            flags: NewFdFlags::POSITIONED,
        })
    }

    fn fpath(&mut self, _scheme_data: &mut Self::SchemeData, _w: &mut FpathWriter) -> Result<()> {
        Ok(())
    }
}

#[derive(Debug)]
struct Text {
    name: &'static str,
    /// The text as it was when the file was opened, for as long as it is kept.
    content: Weak<[u8]>,
}

impl ResourceSync for Text {
    type SchemeData = WifiData;
    type ResourceEnum = WifiResource;

    fn read(
        &mut self,
        _scheme_data: &mut Self::SchemeData,
        buf: &mut [u8],
        offset: u64,
        _fcntl_flags: u32,
    ) -> Result<usize> {
        // Held open while the text changed many times: there is a newer one to open.
        let content = self.content.upgrade().ok_or(Error::new(ESTALE))?;
        let rest = usize::try_from(offset)
            .ok()
            .and_then(|offset| content.get(offset..))
            .unwrap_or(&[]);
        let len = rest.len().min(buf.len());
        buf[..len].copy_from_slice(&rest[..len]);
        Ok(len)
    }

    fn fsize(&mut self, _scheme_data: &mut Self::SchemeData) -> Result<u64> {
        Ok(self.content.upgrade().map_or(0, |content| content.len()) as u64)
    }

    fn fpath(&mut self, _scheme_data: &mut Self::SchemeData, w: &mut FpathWriter) -> Result<()> {
        w.push_str(self.name);
        Ok(())
    }

    fn fstat(&mut self, _scheme_data: &mut Self::SchemeData, stat: &mut Stat) -> Result<()> {
        stat.st_mode = MODE_FILE | 0o444;
        stat.st_size = self.content.upgrade().map_or(0, |content| content.len()) as u64;
        Ok(())
    }
}

#[derive(Debug)]
struct Control;

impl ResourceSync for Control {
    type SchemeData = WifiData;
    type ResourceEnum = WifiResource;

    fn read(
        &mut self,
        _scheme_data: &mut Self::SchemeData,
        _buf: &mut [u8],
        _offset: u64,
        _fcntl_flags: u32,
    ) -> Result<usize> {
        Ok(0)
    }

    fn write(
        &mut self,
        scheme_data: &mut Self::SchemeData,
        buf: &[u8],
        _offset: u64,
        _fcntl_flags: u32,
    ) -> Result<usize> {
        match Order::parse(buf) {
            Ok(order) => {
                // The order is taken here and carried out by the driver's loop right after.
                scheme_data.mvm.borrow_mut().order(order);
                Ok(buf.len())
            }
            Err(why) => {
                // Not the text: it may hold a passphrase.
                log::warn!("order refused: {why}");
                Err(Error::new(EINVAL))
            }
        }
    }

    fn ftruncate(&mut self, _scheme_data: &mut Self::SchemeData, _len: u64) -> Result<()> {
        Ok(())
    }

    fn fpath(&mut self, _scheme_data: &mut Self::SchemeData, w: &mut FpathWriter) -> Result<()> {
        w.push_str("control");
        Ok(())
    }

    fn fstat(&mut self, _scheme_data: &mut Self::SchemeData, stat: &mut Stat) -> Result<()> {
        stat.st_mode = MODE_FILE | 0o200;
        Ok(())
    }
}

/// The `wifi` scheme, served from the driver's loop.
pub struct WifiScheme {
    scheme: WifiSchemeImpl,
    handler: ReadinessBased<Box<Socket>>,
}

impl WifiScheme {
    pub fn new(mvm: Rc<RefCell<Mvm>>) -> WifiScheme {
        let socket = Socket::nonblock().expect("iwlwifid: failed to create the wifi scheme");
        let mut scheme = WifiSchemeImpl::new(
            "wifi".to_string(),
            WifiData {
                mvm,
                status: Snapshots::default(),
                networks: Snapshots::default(),
                networks_version: None,
            },
            WifiResource::SchemeRoot(SchemeRoot),
        );
        redox_scheme::scheme::register_sync_scheme(&socket, "wifi", &mut scheme)
            .expect("iwlwifid: failed to register the wifi scheme");
        WifiScheme {
            scheme,
            handler: ReadinessBased::new(Box::new(socket), 16),
        }
    }

    pub fn event_handle(&self) -> &Fd {
        self.handler.socket().inner()
    }

    /// Serves the requests that have come.
    pub fn tick(&mut self) {
        let served = self
            .handler
            .read_and_process_requests(&mut self.scheme)
            .and_then(|()| self.handler.poll_all_requests(&mut self.scheme))
            .and_then(|()| self.handler.write_responses());
        if let Err(error) = served {
            log::warn!("wifi scheme: {error}");
        }
    }
}
