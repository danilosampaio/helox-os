//! Copies what the program drew into the Orbital window, or has Orbital show the graphics card's picture itself.

use std::os::fd::AsRawFd;

use orbclient::Renderer;
use smithay::{
    backend::renderer::utils::{RendererSurfaceState, RendererSurfaceStateUserData},
    desktop::PopupManager,
    reexports::wayland_server::{
        protocol::{wl_buffer::WlBuffer, wl_shm, wl_surface::WlSurface},
        Resource,
    },
    utils::{Logical, Point, Transform},
    wayland::{
        compositor::{with_states, with_surface_tree_upward, TraversalAction},
        dmabuf::get_dmabuf,
        shm::with_buffer_contents,
    },
};

use crate::card::{Card, Picture};
use crate::pure::blend;
use crate::state::Pane;

/// What shows where the program has drawn nothing: the darkest of Helox's colours.
const EMPTY: u32 = 0xFF03_0B12;

/// The window's pixels, as rows of 0xAARRGGBB.
struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
    card: Option<&'a mut Card>,
}

impl Pane {
    /// Draws every window of the program that is in this one, the oldest first, each with its menus over it.
    pub fn draw(&mut self, mut card: Option<&mut Card>) {
        if card.as_deref_mut().is_some_and(|card| self.draw_by_card(card)) {
            return;
        }
        if self.by_card.take().is_some() {
            self.tell(b"G");
        }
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
            card,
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

    /// Writes to the Orbital window: whether Orbital took it.
    fn tell(&mut self, what: &[u8]) -> bool {
        unsafe { libc::write(self.window.as_raw_fd(), what.as_ptr().cast(), what.len()) == what.len() as isize }
    }

    /// The card's picture `number` is gone: Orbital lets go of it too.
    pub fn forget(&mut self, number: u32) {
        let Some(given) = &mut self.given else {
            return;
        };
        if let Some(at) = given.iter().position(|kept| *kept == number) {
            given.remove(at);
            if self.by_card.as_ref().is_some_and(|shown| shown.0 == number) {
                self.by_card = None;
                self.dirty = true;
            }
            self.tell(format!("G,{number}").as_bytes());
        }
    }

    /// When the window shows one picture of the card and nothing else (one window of the program, no menu, no
    /// surface of it but the one, as large as the window or larger), Orbital is given that picture, and told what
    /// changed in it; the card puts it on the screen (see card.rs). Whether it was so.
    fn draw_by_card(&mut self, card: &mut Card) -> bool {
        let shown = self.try_by_card(card);
        if let Err(why) = &shown {
            if std::env::var_os("WEBDESK_WAYLAND_LOG").is_some() {
                eprintln!("webdesk-wayland: not by the card: {why}");
            }
        }
        shown.is_ok()
    }

    fn try_by_card(&mut self, card: &mut Card) -> Result<(), &'static str> {
        let (width, height) = (self.window.width() as i32, self.window.height() as i32);
        if self.given.is_none() {
            return Err("refused");
        }
        let [mapped] = &self.windows[..] else {
            return Err("windows");
        };
        let Some(toplevel) = mapped.window.toplevel() else {
            return Err("toplevel");
        };
        let surface = toplevel.wl_surface();
        if PopupManager::popups_for_surface(surface).next().is_some() {
            return Err("menu");
        }
        // The surface in front, which has to cover all the others: Firefox draws into one over GTK's own.
        let corner = mapped.at - mapped.window.geometry().loc;
        let mut front = None;
        with_surface_tree_upward(
            surface,
            corner,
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
            |shown, states, at| {
                let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else {
                    return;
                };
                let data = data.lock().unwrap();
                if let (Some(view), Some(_)) = (data.view(), data.buffer()) {
                    front = Some((shown.clone(), *at + view.offset));
                }
            },
            |_, _, _| true,
        );
        let (front, at) = front.ok_or("nothing shown")?;
        let found = with_states(&front, |states| {
            let data = states.data_map.get::<RendererSurfaceStateUserData>().ok_or("state")?.lock().unwrap();
            let (view, buffer) = (data.view().ok_or("view")?, data.buffer().ok_or("buffer")?);
            if data.buffer_scale() != 1 || data.buffer_transform() != Transform::Normal {
                return Err("scale");
            }
            let dmabuf = get_dmabuf(buffer).map_err(|_| "memory")?;
            let [number, wide, high, stride] = card.whole(buffer, dmabuf).ok_or("kind")?;
            if view.dst.w != wide as i32 || view.dst.h != high as i32 {
                return Err("size");
            }
            let (x, y) = (-at.x, -at.y);
            if x < 0 || y < 0 || wide as i32 - x < width || high as i32 - y < height {
                return Err("place");
            }
            let now = data.current_commit();
            // What changed since Orbital was last told, in the window's points, if it shows the surface from the
            // same place already: whichever of the program's pictures it was, the surface's changes count.
            let changed = match self.by_card {
                Some((_, from_x, from_y, then, ref of)) if (from_x, from_y) == (x, y) && *of == front.id() => {
                    let mut changed: Vec<(i32, i32, u32, u32)> = data
                        .damage_since(Some(then))
                        .iter()
                        .map(|rect| (rect.loc.x - x, rect.loc.y - y, rect.size.w as u32, rect.size.h as u32))
                        .collect();
                    if changed.len() > 16 {
                        changed.clear();
                    }
                    Some(changed)
                }
                _ => None,
            };
            Ok(([number, wide, high, stride], x, y, now, changed))
        });
        let ([number, wide, high, stride], x, y, now, changed) = found?;
        if changed.is_none() || self.by_card.as_ref().is_none_or(|shown| shown.0 != number) {
            if !self.tell(format!("G,{number},{wide},{high},{stride},{x},{y}").as_bytes()) {
                eprintln!("webdesk-wayland: Orbital does not take the card's pictures");
                self.given = None;
                self.by_card = None;
                return Err("refused");
            }
            let given = self.given.as_mut().unwrap();
            if !given.contains(&number) {
                given.push(number);
            }
        }
        self.by_card = Some((number, x, y, now, front.id()));
        match changed {
            Some(changed) if !changed.is_empty() => self.window.update_rects(&changed),
            _ => self.window.sync(),
        };
        Ok(())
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
                    self.buffer(buffer, &data, *at + view.offset);
                }
            },
            |_, _, _| true,
        );
    }

    /// One buffer, of shared memory or of the graphics card, with its top left corner at `at`.
    fn buffer(&mut self, buffer: &WlBuffer, surface: &RendererSurfaceState, at: Point<i32, Logical>) {
        if let Ok(dmabuf) = get_dmabuf(buffer) {
            if let Some(picture) = self.card.as_mut().and_then(|card| card.picture(buffer, &dmabuf, surface)) {
                self.picture(&picture, at);
            }
            return;
        }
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
            let picture = Picture {
                memory: unsafe { memory.add(data.offset as usize) },
                stride: data.stride as usize,
                width: data.width,
                height: data.height,
                opaque,
            };
            self.picture(&picture, at);
        });
    }

    /// Rows of pixels in memory, with their top left corner at `at`.
    fn picture(&mut self, picture: &Picture, at: Point<i32, Logical>) {
        let (width, height) = (self.width, self.height);
        let pixels = &mut *self.pixels;
        let (left, right) = (at.x.max(0), (at.x + picture.width).min(width));
        let (top, bottom) = (at.y.max(0), (at.y + picture.height).min(height));
        if left >= right || top >= bottom {
            return;
        }
        let count = (right - left) as usize;
        for y in top..bottom {
            let from = (y - at.y) as usize * picture.stride + (left - at.x) as usize * 4;
            // The program may write to this memory while it is read: no reference is made to it.
            let source = unsafe { picture.memory.add(from) }.cast::<u32>();
            let row = &mut pixels[(y * width + left) as usize..][..count];
            if picture.opaque {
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
    }
}
