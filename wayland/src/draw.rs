//! Copies what the program drew into the Orbital window.

use orbclient::Renderer;
use smithay::{
    backend::renderer::utils::RendererSurfaceStateUserData,
    desktop::PopupManager,
    reexports::wayland_server::protocol::{wl_buffer::WlBuffer, wl_shm, wl_surface::WlSurface},
    utils::{Logical, Point},
    wayland::{
        compositor::{with_surface_tree_upward, TraversalAction},
        shm::with_buffer_contents,
    },
};

use crate::state::Host;

/// What shows where the program has drawn nothing: the darkest of Helox's colours.
const EMPTY: u32 = 0xFF03_0B12;

/// The window's pixels, as rows of 0xAARRGGBB.
struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
}

impl Host {
    /// Draws every window of the program, the oldest first, each with its menus over it.
    pub fn draw(&mut self) {
        let (width, height) = (self.window.width() as i32, self.window.height() as i32);
        let data = self.window.data_mut();
        // Safety: an orbclient colour is one u32 and nothing else.
        let pixels = unsafe { std::slice::from_raw_parts_mut(data.as_mut_ptr().cast::<u32>(), data.len()) };
        if pixels.len() < (width * height) as usize {
            return;
        }
        let mut canvas = Canvas {
            pixels,
            width,
            height,
        };

        // The main window covers everything once it has drawn; until then, and around what is smaller.
        let covered = self.windows.first().is_some_and(|first| {
            let size = first.window.geometry().size;
            first.at == Point::from((0, 0)) && size.w >= width && size.h >= height
        });
        if !covered {
            canvas.pixels.fill(EMPTY);
        }

        for mapped in &self.windows {
            let Some(toplevel) = mapped.window.toplevel() else {
                continue;
            };
            let surface = toplevel.wl_surface();
            let geometry = mapped.window.geometry().loc;
            canvas.surface_tree(surface, mapped.at - geometry);
            for (popup, place) in PopupManager::popups_for_surface(surface) {
                canvas.surface_tree(popup.wl_surface(), mapped.at + place - popup.geometry().loc);
            }
        }

        self.window.sync();
    }
}

impl Canvas<'_> {
    /// A surface and the surfaces attached to it, from the one behind to the one in front.
    fn surface_tree(&mut self, surface: &WlSurface, at: Point<i32, Logical>) {
        with_surface_tree_upward(
            surface,
            at,
            |_, states, at| {
                let view = states
                    .data_map
                    .get::<RendererSurfaceStateUserData>()
                    .and_then(|data| data.lock().unwrap().view());
                match view {
                    Some(view) => TraversalAction::DoChildren(*at + view.offset),
                    None => TraversalAction::SkipChildren,
                }
            },
            |_, states, at| {
                let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else {
                    return;
                };
                let data = data.lock().unwrap();
                if let (Some(view), Some(buffer)) = (data.view(), data.buffer()) {
                    self.buffer(buffer, *at + view.offset);
                }
            },
            |_, _, _| true,
        );
    }

    /// One buffer of shared memory, with its top left corner at `at`.
    fn buffer(&mut self, buffer: &WlBuffer, at: Point<i32, Logical>) {
        let (width, height) = (self.width, self.height);
        let pixels = &mut *self.pixels;
        let _ = with_buffer_contents(buffer, |memory, length, data| {
            let opaque = match data.format {
                wl_shm::Format::Xrgb8888 => true,
                wl_shm::Format::Argb8888 => false,
                _ => return,
            };
            if data.offset < 0
                || data.width <= 0
                || data.height <= 0
                || data.stride < data.width * 4
                || data.offset as usize + data.stride as usize * data.height as usize > length
            {
                return;
            }
            let (left, right) = (at.x.max(0), (at.x + data.width).min(width));
            let (top, bottom) = (at.y.max(0), (at.y + data.height).min(height));
            if left >= right || top >= bottom {
                return;
            }
            let count = (right - left) as usize;
            for y in top..bottom {
                let from = data.offset as usize
                    + (y - at.y) as usize * data.stride as usize
                    + (left - at.x) as usize * 4;
                // The program may write to this memory while it is read: no reference is made to it.
                let source = unsafe { memory.add(from) }.cast::<u32>();
                let row = &mut pixels[(y * width + left) as usize..][..count];
                if opaque {
                    unsafe { std::ptr::copy_nonoverlapping(source, row.as_mut_ptr(), count) };
                    continue;
                }
                for (x, pixel) in row.iter_mut().enumerate() {
                    let over = unsafe { source.add(x).read_unaligned() };
                    match over >> 24 {
                        0xFF => *pixel = over,
                        0 => {}
                        alpha => *pixel = blend(over, *pixel, alpha),
                    }
                }
            }
        });
    }
}

/// `over`, whose colours are already multiplied by its alpha, on top of `under`.
fn blend(over: u32, under: u32, alpha: u32) -> u32 {
    let rest = 255 - alpha;
    let red_blue = (under & 0x00FF_00FF) * rest + 0x0080_0080;
    let red_blue = ((red_blue + ((red_blue >> 8) & 0x00FF_00FF)) >> 8) & 0x00FF_00FF;
    let green = ((under >> 8) & 0xFF) * rest + 0x80;
    let green = ((green + (green >> 8)) >> 8) & 0xFF;
    0xFF00_0000 | ((over & 0x00FF_FFFF).wrapping_add(red_blue | (green << 8)) & 0x00FF_FFFF)
}
