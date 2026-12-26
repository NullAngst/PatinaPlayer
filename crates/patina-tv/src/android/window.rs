//! Slint on an Android window, drawn by its software renderer.
//!
//! A box is slow at that, but little changes here from one second to the
//! next, and only what does is drawn. It's always 1920 by 1080: the
//! system makes that as big as the TV is.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ndk::hardware_buffer_format::HardwareBufferFormat;
use ndk::native_window::NativeWindow;
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, PlatformError, WindowAdapter, WindowEvent};

const WIDE: usize = 1920;
const HIGH: usize = 1080;

struct Tv {
    window: Rc<MinimalSoftwareWindow>,
    since: Instant,
}

impl Platform for Tv {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.since.elapsed()
    }
}

pub struct Window {
    slint: Rc<MinimalSoftwareWindow>,
    /// The whole picture. Android hands out one buffer after another, and
    /// this one has everything drawn so far.
    frame: Vec<PremultipliedRgbaColor>,
    surface: Option<NativeWindow>,
    /// The surface has nothing on it yet.
    bare: bool,
}

impl Window {
    /// Has Slint use it. Once, before there's any UI.
    pub fn new() -> Result<Self, slint::platform::SetPlatformError> {
        let slint = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        slint.set_size(slint::PhysicalSize::new(WIDE as u32, HIGH as u32));
        slint::platform::set_platform(Box::new(Tv {
            window: slint.clone(),
            since: Instant::now(),
        }))?;
        slint
            .window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        Ok(Self {
            slint,
            frame: vec![PremultipliedRgbaColor::default(); WIDE * HIGH],
            surface: None,
            bare: true,
        })
    }

    pub fn slint(&self) -> &slint::Window {
        self.slint.window()
    }

    /// Draw on `surface` from now on, or on nothing while another app is
    /// in front.
    pub fn take(&mut self, surface: Option<NativeWindow>) {
        if let Some(s) = &surface {
            let format = HardwareBufferFormat::R8G8B8X8_UNORM;
            if let Err(e) = s.set_buffers_geometry(WIDE as i32, HIGH as i32, Some(format)) {
                log::error!("can't draw at {WIDE}x{HIGH}: {e}");
            }
        }
        self.surface = surface;
        self.bare = true;
    }

    pub fn draw_all(&mut self) {
        self.bare = true;
    }

    /// Bring the TV up to date, if there's anything new.
    pub fn draw(&mut self) {
        let Some(surface) = &self.surface else { return };
        let frame = &mut self.frame;
        let new = self.slint.draw_if_needed(|r| {
            r.render(frame, WIDE);
        });
        if !new && !self.bare {
            return;
        }
        let mut to = match surface.lock(None) {
            Ok(to) => to,
            Err(e) => {
                // It's going away: an event says so next.
                log::warn!("can't draw: {e}");
                return;
            }
        };
        let Some(lines) = to.lines() else { return };
        for (line, from) in lines.zip(self.frame.chunks_exact(WIDE)) {
            for (to, from) in line.chunks_exact_mut(4).zip(from) {
                let from = [from.red, from.green, from.blue, 0xff];
                for (to, from) in to.iter_mut().zip(from) {
                    to.write(from);
                }
            }
        }
        self.bare = false;
    }
}
