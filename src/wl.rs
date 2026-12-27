//! Straight to the compositor, for the Wayland ones that speak the wlroots protocols (niri, Hyprland, sway, river...): the outputs, a picture of one
//! in about 15 ms (`wlr-screencopy`), and a pointer that exists the moment it's asked for (`wlr-virtual-pointer`). No program is started and nothing
//! has to be installed. Where a protocol is missing the callers go back to grim and /dev/uinput.
use std::cell::RefCell;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

use wayland_client::globals::{registry_queue_init, GlobalList, GlobalListContents};
use wayland_client::protocol::{wl_buffer::WlBuffer, wl_output, wl_pointer, wl_registry::{self, WlRegistry}, wl_shm::{self, WlShm}, wl_shm_pool::WlShmPool};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1};
use wayland_protocols_wlr::screencopy::v1::client::{zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1};
use wayland_protocols_wlr::virtual_pointer::v1::client::{zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1};

use crate::geometry::Info;
use crate::image::Image;
use crate::uinput::{Event, Sink, ABS_MAX, ABS_X, EV_ABS, EV_KEY, EV_REL, REL_HWHEEL_HI_RES, REL_WHEEL_HI_RES};

/// An answer that takes longer than this isn't coming (a screen that is switched off, a compositor that hangs).
const PATIENCE: Duration = Duration::from_millis(1500);

#[derive(Default, Clone, Debug)]
struct Output {
    name: String,
    width: i32,
    height: i32,
    logical: i32,
    turned: bool,
}

#[derive(Default)]
struct State {
    outputs: Vec<Output>,
    format: Option<(WEnum<wl_shm::Format>, u32, u32, u32)>,
    asked: bool,
    ready: bool,
    failed: bool,
    flipped: bool,
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut State, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<State>) {}
}

impl Dispatch<wl_output::WlOutput, usize> for State {
    fn event(s: &mut State, _: &wl_output::WlOutput, e: wl_output::Event, i: &usize, _: &Connection, _: &QueueHandle<State>) {
        let Some(o) = s.outputs.get_mut(*i) else { return };
        match e {
            wl_output::Event::Name { name } => o.name = name,
            wl_output::Event::Geometry { transform, .. } => o.turned = transform != WEnum::Value(wl_output::Transform::Normal),
            wl_output::Event::Mode { flags: WEnum::Value(f), width, height, .. } if f.contains(wl_output::Mode::Current) => (o.width, o.height) = (width, height),
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for State {
    fn event(s: &mut State, _: &zxdg_output_v1::ZxdgOutputV1, e: zxdg_output_v1::Event, i: &usize, _: &Connection, _: &QueueHandle<State>) {
        if let (zxdg_output_v1::Event::LogicalSize { width, .. }, Some(o)) = (e, s.outputs.get_mut(*i)) { o.logical = width; }
    }
}

impl Dispatch<frame::ZwlrScreencopyFrameV1, ()> for State {
    fn event(s: &mut State, _: &frame::ZwlrScreencopyFrameV1, e: frame::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {
        match e {
            frame::Event::Buffer { format, width, height, stride } => s.format = Some((format, width, height, stride)),
            frame::Event::BufferDone => s.asked = true,
            frame::Event::Flags { flags: WEnum::Value(f) } => s.flipped = f.contains(frame::Flags::YInvert),
            frame::Event::Ready { .. } => s.ready = true,
            frame::Event::Failed => s.failed = true,
            _ => {}
        }
    }
}

delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: ZxdgOutputManagerV1);
delegate_noop!(State: ZwlrScreencopyManagerV1);
delegate_noop!(State: ZwlrVirtualPointerManagerV1);
delegate_noop!(State: ZwlrVirtualPointerV1);

/// Memory shared with the compositor, kept for the next picture of the same shape.
struct Shared { buffer: WlBuffer, data: *mut u8, len: usize, shape: (WEnum<wl_shm::Format>, u32, u32, u32) }

impl Drop for Shared {
    fn drop(&mut self) {
        self.buffer.destroy();
        unsafe { libc::munmap(self.data.cast(), self.len); }
    }
}

struct Wayland {
    conn: Connection,
    globals: GlobalList,
    queue: EventQueue<State>,
    state: State,
    outputs: Vec<wl_output::WlOutput>,
    shared: Option<Shared>,
}

/// The red, green and blue byte of a pixel in a format, or None for one we don't read (10 bit colour and the like).
fn channels(format: WEnum<wl_shm::Format>) -> Option<[usize; 3]> {
    match format {
        WEnum::Value(wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888) => Some([2, 1, 0]),
        WEnum::Value(wl_shm::Format::Xbgr8888 | wl_shm::Format::Abgr8888) => Some([0, 1, 2]),
        _ => None,
    }
}

fn to_rgb(data: &[u8], width: usize, height: usize, stride: usize, [r, g, b]: [usize; 3], flipped: bool) -> Image {
    let mut rgb = vec![0u8; width * height * 3];
    for (y, out) in rgb.chunks_exact_mut(width * 3).enumerate() {
        let row = if flipped { height - 1 - y } else { y } * stride;
        for (to, from) in out.chunks_exact_mut(3).zip(data[row..row + width * 4].chunks_exact(4)) {
            (to[0], to[1], to[2]) = (from[r], from[g], from[b]);
        }
    }
    Image { width: width as u32, height: height as u32, rgb }
}

impl Wayland {
    fn connect() -> Result<Wayland, String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let found: Vec<(u32, u32)> = globals.contents().with_list(|l| l.iter().filter(|g| g.interface == wl_output::WlOutput::interface().name).map(|g| (g.name, g.version)).collect());
        let outputs: Vec<wl_output::WlOutput> = found.iter().enumerate().map(|(i, (name, version))| globals.registry().bind(*name, (*version).min(4), &qh, i)).collect();
        let mut w = Wayland { state: State { outputs: vec![Output::default(); outputs.len()], ..Default::default() }, conn, globals, queue, outputs, shared: None };
        if let Ok(xdg) = w.globals.bind::<ZxdgOutputManagerV1, _, _>(&qh, 1..=3, ()) {
            for (i, o) in w.outputs.iter().enumerate() { xdg.get_xdg_output(o, &qh, i); }
        }
        w.queue.roundtrip(&mut w.state).map_err(|e| e.to_string())?;
        w.queue.roundtrip(&mut w.state).map_err(|e| e.to_string())?;
        Ok(w)
    }

    /// Take in events until `done`, but never wait forever.
    fn until(&mut self, done: fn(&State) -> bool) -> Result<(), String> {
        let end = Instant::now() + PATIENCE;
        loop {
            self.queue.dispatch_pending(&mut self.state).map_err(|e| e.to_string())?;
            if done(&self.state) { return Ok(()) }
            self.conn.flush().map_err(|e| e.to_string())?;
            let Some(read) = self.queue.prepare_read() else { continue };
            let left = end.saturating_duration_since(Instant::now()).as_millis() as i32;
            let mut fd = libc::pollfd { fd: read.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            if left == 0 || unsafe { libc::poll(&mut fd, 1, left) } == 0 { return Err("the compositor didn't answer".into()) }
            read.read().map_err(|e| e.to_string())?;
        }
    }

    /// The output called `name`. Without a name only when there's just one: which of several is meant isn't ours to guess.
    fn pick(&self, name: Option<&str>) -> Result<usize, String> {
        match name {
            Some(n) => self.state.outputs.iter().position(|o| o.name == n).ok_or_else(|| format!("no output called {n}")),
            None if self.outputs.len() == 1 => Ok(0),
            None => Err("there are several outputs".into()),
        }
    }

    fn info(&self, name: Option<&str>) -> Result<Info, String> {
        let o = &self.state.outputs[self.pick(name)?];
        if o.turned || o.width <= 0 || o.height <= 0 || o.logical <= 0 { return Err("a turned or unknown output".into()) }
        // compositors use scales in steps of 1/120, and the logical width is rounded: go back to the step it came from
        let scale = (f64::from(o.width) / f64::from(o.logical) * 120.0).round() / 120.0;
        Ok(Info { name: o.name.clone(), width: o.width.into(), height: o.height.into(), scale })
    }

    fn share(&mut self, shape: (WEnum<wl_shm::Format>, u32, u32, u32)) -> Result<(), String> {
        if self.shared.as_ref().is_some_and(|s| s.shape == shape) { return Ok(()) }
        let WEnum::Value(format) = shape.0 else { return Err("an unknown picture format".into()) };
        let qh = self.queue.handle();
        let shm: WlShm = self.globals.bind(&qh, 1..=1, ()).map_err(|e| e.to_string())?;
        let len = shape.3 as usize * shape.2 as usize;
        let (fd, data) = unsafe {
            let raw = libc::memfd_create(b"ghosthand\0".as_ptr().cast(), libc::MFD_CLOEXEC);
            if raw < 0 { return Err(std::io::Error::last_os_error().to_string()) }
            let fd = OwnedFd::from_raw_fd(raw);
            if libc::ftruncate(raw, len as i64) < 0 { return Err(std::io::Error::last_os_error().to_string()) }
            let data = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, raw, 0);
            if data == libc::MAP_FAILED { return Err(std::io::Error::last_os_error().to_string()) }
            (fd, data.cast::<u8>())
        };
        let pool = shm.create_pool(fd.as_fd(), len as i32, &qh, ());
        let buffer = pool.create_buffer(0, shape.1 as i32, shape.2 as i32, shape.3 as i32, format, &qh, ());
        pool.destroy();
        self.shared = Some(Shared { buffer, data, len, shape });
        Ok(())
    }

    /// `part`: x, y, width and height in logical pixels, or the whole output.
    fn capture(&mut self, name: Option<&str>, cursor: bool, part: Option<[i32; 4]>) -> Result<Image, String> {
        let at = self.pick(name)?;
        if self.state.outputs[at].turned { return Err("a turned output".into()) }
        let qh = self.queue.handle();
        let manager: ZwlrScreencopyManagerV1 = self.globals.bind(&qh, 3..=3, ()).map_err(|e| e.to_string())?;
        (self.state.format, self.state.asked, self.state.ready, self.state.failed, self.state.flipped) = (None, false, false, false, false);
        let frame = match part {
            Some([x, y, w, h]) => manager.capture_output_region(cursor as i32, &self.outputs[at], x, y, w, h, &qh, ()),
            None => manager.capture_output(cursor as i32, &self.outputs[at], &qh, ()),
        };
        let result = (|| {
            self.until(|s| s.asked || s.failed)?;
            let shape = self.state.format.ok_or("no picture on offer")?;
            let rgb = channels(shape.0).ok_or("a picture format Ghosthand doesn't read")?;
            self.share(shape)?;
            let shared = self.shared.as_ref().ok_or("no memory")?;
            frame.copy(&shared.buffer);
            self.until(|s| s.ready || s.failed)?;
            if self.state.failed { return Err("the compositor couldn't take a picture".to_string()) }
            let shared = self.shared.as_ref().ok_or("no memory")?;
            let data = unsafe { std::slice::from_raw_parts(shared.data, shared.len) };
            Ok(to_rgb(data, shape.1 as usize, shape.2 as usize, shape.3 as usize, rgb, self.state.flipped))
        })();
        frame.destroy();
        manager.destroy();
        if result.is_err() { self.shared = None; } // it may still be written to: never read it as the next picture
        result
    }
}

thread_local! { static SCREEN: RefCell<Option<Wayland>> = const { RefCell::new(None) }; }

/// Use this thread's connection, made on first use. One that broke (the compositor restarted, a screen was plugged in) is made again, once.
fn with<T>(f: impl Fn(&mut Wayland) -> Result<T, String>) -> Result<T, String> {
    SCREEN.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(w) = slot.as_mut() {
            if let Ok(v) = f(w) { return Ok(v) }
            *slot = None;
        }
        let mut fresh = Wayland::connect()?;
        let result = f(&mut fresh);
        if result.is_ok() { *slot = Some(fresh); }
        result
    })
}

pub fn info(name: Option<&str>) -> Result<Info, String> { with(|w| w.info(name)) }

pub fn capture(name: Option<&str>, cursor: bool, part: Option<[i32; 4]>) -> Result<Image, String> { with(|w| w.capture(name, cursor, part)) }

/// A pointer of our own on one output. It takes the same events as the uinput device.
pub struct VirtualPointer {
    wayland: Wayland,
    pointer: ZwlrVirtualPointerV1,
    start: Instant,
    x: i32,
    y: i32,
}

// Each one has a connection to itself and is used by one thread at a time.
unsafe impl Send for VirtualPointer {}

impl VirtualPointer {
    pub fn open(output: Option<&str>) -> Result<VirtualPointer, String> {
        let wayland = Wayland::connect()?;
        let at = wayland.pick(output)?;
        let qh = wayland.queue.handle();
        let manager: ZwlrVirtualPointerManagerV1 = wayland.globals.bind(&qh, 2..=2, ()).map_err(|e| e.to_string())?;
        let pointer = manager.create_virtual_pointer_with_output(None, Some(&wayland.outputs[at]), &qh, ());
        let mut p = VirtualPointer { wayland, pointer, start: Instant::now(), x: 0, y: 0 };
        p.sync().map_err(|e| e.to_string())?;
        Ok(p)
    }

    /// Wait until the compositor has handled everything so far.
    fn sync(&mut self) -> std::io::Result<()> {
        self.wayland.queue.roundtrip(&mut self.wayland.state).map(|_| ()).map_err(|e| std::io::Error::other(e.to_string()))
    }
}

impl Sink for VirtualPointer {
    fn send(&mut self, events: &[Event]) -> std::io::Result<()> {
        let (time, mut moved) = (self.start.elapsed().as_millis() as u32, false);
        for (kind, code, value) in events {
            match (*kind, *code) {
                (EV_ABS, axis) => { if axis == ABS_X { self.x = *value } else { self.y = *value } moved = true; }
                (EV_KEY, button) => self.pointer.button(time, button.into(), if *value == 0 { wl_pointer::ButtonState::Released } else { wl_pointer::ButtonState::Pressed }),
                // the wheel comes as a fine and a coarse event for the same notch: the fine one says all of it. The kernel counts up as positive.
                (EV_REL, axis @ (REL_WHEEL_HI_RES | REL_HWHEEL_HI_RES)) => {
                    let (axis, notches) = if axis == REL_WHEEL_HI_RES { (wl_pointer::Axis::VerticalScroll, -value / 120) } else { (wl_pointer::Axis::HorizontalScroll, value / 120) };
                    self.pointer.axis_source(wl_pointer::AxisSource::Wheel);
                    self.pointer.axis_discrete(time, axis, f64::from(notches) * 15.0, notches);
                }
                _ => {}
            }
        }
        if moved { self.pointer.motion_absolute(time, self.x as u32, self.y as u32, ABS_MAX as u32, ABS_MAX as u32); }
        self.pointer.frame();
        self.sync()
    }
    fn flush_pause(&self) -> f64 { 0.0 }
}

impl Drop for VirtualPointer {
    fn drop(&mut self) {
        self.pointer.destroy();
        let _ = self.sync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_come_out_as_red_green_blue_without_the_padding() {
        // 1 pixel wide, 2 high, 8 bytes a row: blue, green, red, unused, then padding
        let data = [3, 2, 1, 0, 9, 9, 9, 9, 6, 5, 4, 0, 9, 9, 9, 9];
        let read = |format, flipped| to_rgb(&data, 1, 2, 8, channels(WEnum::Value(format)).unwrap(), flipped).rgb;
        assert_eq!(read(wl_shm::Format::Xrgb8888, false), [1, 2, 3, 4, 5, 6]);
        assert_eq!(read(wl_shm::Format::Xbgr8888, false), [3, 2, 1, 6, 5, 4]);
        assert_eq!(read(wl_shm::Format::Argb8888, true), [4, 5, 6, 1, 2, 3]);
        assert!(channels(WEnum::Value(wl_shm::Format::Xrgb2101010)).is_none());
    }
}
