//! The graphics card, when the machine has one that draws: in a VM, virtio-gpu with virgl (on a PC Helox has
//! no driver for its card yet, and this stays unused). The program is told where the card is
//! (`HELOX_RENDER_CARD`, which Helox's Mesa reads), draws with it, and hands each picture over as a buffer
//! of the card (zwp_linux_dmabuf_v1). When it is all the window shows, Orbital is given the picture itself, by
//! its number, and the card puts it on the screen (`G` in Orbital's windows); otherwise it is fetched from the
//! card into memory here and copied into the Orbital window like a picture in shared memory.

use std::{
    collections::HashMap,
    ffi::c_void,
    fs::{File, OpenOptions},
    os::fd::{AsRawFd, BorrowedFd},
};

use smithay::{
    backend::{
        allocator::{dmabuf::Dmabuf, Buffer, Format, Fourcc, Modifier},
        renderer::utils::{CommitCounter, RendererSurfaceState},
    },
    reexports::wayland_server::{backend::ObjectId, protocol::wl_buffer::WlBuffer, Resource},
};

/// Where the card is. The number is a console of the driver's; any serves for drawing.
pub const PATH: &str = "/scheme/display.virtio-gpu/9";

/// A picture of the card, as the program handed it over, in memory here.
pub struct Picture {
    pub memory: *const u8,
    pub stride: usize,
    pub width: i32,
    pub height: i32,
    pub opaque: bool,
}

/// The card, and the program's buffers made known to it, each with its memory here.
pub struct Card {
    file: File,
    buffers: HashMap<ObjectId, Known>,
}

struct Known {
    handle: u32,
    /// What the card knows the picture by, everywhere.
    number: u32,
    memory: *mut c_void,
    size: usize,
    /// The surface's commit this memory was last fetched at.
    fetched: Option<CommitCounter>,
}

// The calls of Linux's DRM and of its virtio-gpu driver, which Redox's C library passes on to the driver.
const fn call(number: u64, size: usize, read: bool) -> u64 {
    let direction = if read { 3 } else { 1 };
    (direction << 30) | ((size as u64) << 16) | ((b'd' as u64) << 8) | number
}

#[repr(C)]
struct GemClose {
    handle: u32,
    padding: u32,
}

#[repr(C)]
struct PrimeHandle {
    handle: u32,
    flags: u32,
    fd: i32,
}

#[repr(C)]
struct GetParam {
    param: u64,
    value: u64,
}

#[repr(C)]
struct Map {
    offset: u64,
    handle: u32,
    padding: u32,
}

#[repr(C)]
struct ResourceInfo {
    handle: u32,
    resource: u32,
    size: u32,
    blob_memory: u32,
}

#[repr(C)]
struct Transfer {
    handle: u32,
    /// x, y, z, width, height, depth
    place: [u32; 6],
    level: u32,
    offset: u32,
    stride: u32,
    layer_stride: u32,
}

const GEM_CLOSE: u64 = call(0x09, size_of::<GemClose>(), false);
const PRIME_FD_TO_HANDLE: u64 = call(0x2E, size_of::<PrimeHandle>(), true);
const MAP: u64 = call(0x41, size_of::<Map>(), true);
const GET_PARAM: u64 = call(0x43, size_of::<GetParam>(), true);
const RESOURCE_INFO: u64 = call(0x45, size_of::<ResourceInfo>(), true);
const TRANSFER_FROM_HOST: u64 = call(0x46, size_of::<Transfer>(), true);
const PARAM_3D_FEATURES: u64 = 1;

fn ask<T>(file: &File, request: u64, data: &mut T) -> std::io::Result<()> {
    let done = unsafe { libc::ioctl(file.as_raw_fd(), request as _, data as *mut T) };
    if done < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

impl Card {
    /// The card, if there is one and it draws.
    pub fn open() -> Option<Card> {
        let file = match OpenOptions::new().read(true).write(true).open(PATH) {
            Ok(file) => file,
            // No such card: every PC so far.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                eprintln!("webdesk-wayland: {PATH}: {error}");
                return None;
            }
        };
        let mut yes: i32 = 0;
        let mut param = GetParam { param: PARAM_3D_FEATURES, value: &mut yes as *mut i32 as u64 };
        if let Err(error) = ask(&file, GET_PARAM, &mut param) {
            eprintln!("webdesk-wayland: {PATH}: whether it draws: {error}");
            return None;
        }
        (yes != 0).then(|| Card { file, buffers: HashMap::new() })
    }

    /// What a program may hand over: four bytes a pixel, as in shared memory, laid out in rows.
    pub fn formats() -> Vec<Format> {
        [Fourcc::Argb8888, Fourcc::Xrgb8888]
            .into_iter()
            .flat_map(|code| [Modifier::Invalid, Modifier::Linear].map(|modifier| Format { code, modifier }))
            .collect()
    }

    /// The picture as it is now on the card, fetched into memory here: only what changed since it was last
    /// fetched (the surface's damage), since each fetch makes the machine outside read the card.
    pub fn picture(&mut self, buffer: &WlBuffer, dmabuf: &Dmabuf, surface: &RendererSurfaceState) -> Option<Picture> {
        let format = dmabuf.format().code;
        let opaque = match format {
            Fourcc::Xrgb8888 => true,
            Fourcc::Argb8888 => false,
            _ => return None,
        };
        let (width, height) = (dmabuf.width(), dmabuf.height());
        let stride = dmabuf.strides().next()?;
        let offset = dmabuf.offsets().next()?;
        if dmabuf.num_planes() != 1 || stride < width * 4 {
            return None;
        }
        if !self.buffers.contains_key(&buffer.id()) {
            let known = self.make_known(dmabuf.handles().next()?);
            if std::env::var_os("WEBDESK_WAYLAND_LOG").is_some() {
                eprintln!("webdesk-wayland: a picture of the card, {width}x{height}, {format:?}: {}",
                    if known.is_some() { "fetched" } else { "refused" });
            }
            self.buffers.insert(buffer.id(), known?);
        }
        let known = self.buffers.get_mut(&buffer.id())?;
        if offset as usize + stride as usize * height as usize > known.size {
            return None;
        }
        let now = surface.current_commit();
        if known.fetched != Some(now) {
            // One fetch for the box around all of it: each fetch is a round trip to the machine outside.
            let damage = surface.damage_since(known.fetched);
            let (mut left, mut top, mut right, mut bottom) = (width as i32, height as i32, 0, 0);
            for rect in damage.iter() {
                left = left.min(rect.loc.x.max(0));
                top = top.min(rect.loc.y.max(0));
                right = right.max((rect.loc.x + rect.size.w).min(width as i32));
                bottom = bottom.max((rect.loc.y + rect.size.h).min(height as i32));
            }
            if left < right && top < bottom {
                let mut transfer = Transfer {
                    handle: known.handle,
                    place: [left as u32, top as u32, 0, (right - left) as u32, (bottom - top) as u32, 1],
                    level: 0,
                    offset: offset + top as u32 * stride + left as u32 * 4,
                    stride,
                    layer_stride: 0,
                };
                let started = std::time::Instant::now();
                ask(&self.file, TRANSFER_FROM_HOST, &mut transfer).ok()?;
                if std::env::var_os("WEBDESK_WAYLAND_LOG").is_some() {
                    eprintln!("webdesk-wayland: fetched {}x{} in {:?}", right - left, bottom - top, started.elapsed());
                }
            }
            known.fetched = Some(now);
        }
        Some(Picture {
            memory: unsafe { known.memory.cast::<u8>().add(offset as usize) },
            stride: stride as usize,
            width: width as i32,
            height: height as i32,
            opaque,
        })
    }

    /// The picture as Orbital is given it (see the top): its number, width, height and the bytes from a row to
    /// the next. None if it cannot be given so.
    pub fn whole(&mut self, buffer: &WlBuffer, dmabuf: &Dmabuf) -> Option<[u32; 4]> {
        let (width, height) = (dmabuf.width(), dmabuf.height());
        let stride = dmabuf.strides().next()?;
        if !matches!(dmabuf.format().code, Fourcc::Xrgb8888 | Fourcc::Argb8888)
            || dmabuf.num_planes() != 1
            || dmabuf.offsets().next()? != 0
            || stride < width * 4
        {
            return None;
        }
        if !self.buffers.contains_key(&buffer.id()) {
            let known = self.make_known(dmabuf.handles().next()?)?;
            self.buffers.insert(buffer.id(), known);
        }
        let known = &self.buffers[&buffer.id()];
        (stride as usize * height as usize <= known.size).then_some([known.number, width, height, stride])
    }

    /// A buffer of the program's made one of ours too, with its memory mapped here.
    fn make_known(&self, fd: BorrowedFd<'_>) -> Option<Known> {
        let mut prime = PrimeHandle { handle: 0, flags: 0, fd: fd.as_raw_fd() };
        ask(&self.file, PRIME_FD_TO_HANDLE, &mut prime).ok()?;
        let handle = prime.handle;
        let forget = |file: &File| {
            let _ = ask(file, GEM_CLOSE, &mut GemClose { handle, padding: 0 });
        };
        let mut info = ResourceInfo { handle, resource: 0, size: 0, blob_memory: 0 };
        let mut map = Map { offset: 0, handle, padding: 0 };
        if ask(&self.file, RESOURCE_INFO, &mut info).is_err() || ask(&self.file, MAP, &mut map).is_err() {
            forget(&self.file);
            return None;
        }
        let size = info.size as usize;
        let memory = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                self.file.as_raw_fd(),
                map.offset as libc::off_t,
            )
        };
        if memory == libc::MAP_FAILED {
            forget(&self.file);
            return None;
        }
        Some(Known { handle, number: info.resource, memory, size, fetched: None })
    }

    /// The program is done with a buffer: the number the card knew it by, if it was known here.
    pub fn forget(&mut self, buffer: &WlBuffer) -> Option<u32> {
        let known = self.buffers.remove(&buffer.id())?;
        unsafe { libc::munmap(known.memory, known.size) };
        let _ = ask(&self.file, GEM_CLOSE, &mut GemClose { handle: known.handle, padding: 0 });
        Some(known.number)
    }
}
