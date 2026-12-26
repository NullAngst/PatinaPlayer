//! Slint on an Android window, drawn by its software renderer.
//!
//! A box is slow at that, but little changes here from one second to the
//! next, and only what does is drawn. It's always 1920 by 1080: the
//! system makes that as big as the TV is.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ndk::hardware_buffer_format::HardwareBufferFormat;
use ndk::native_window::{NativeWindow, Rect};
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
    /// this one has everything drawn so far. Empty with no surface.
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
            frame: Vec::new(),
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
        if surface.is_none() {
            // 8 MB for nobody to see, on a box with little of it.
            self.frame = Vec::new();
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
        let fresh = frame.is_empty();
        if fresh {
            frame.resize(WIDE * HIGH, PremultipliedRgbaColor::default());
            self.slint.request_redraw();
        }
        let mut drawn = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        self.slint.draw_if_needed(|r| {
            if fresh {
                // All of it, whatever it had drawn before.
                r.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
            }
            let region = r.render(frame, WIDE);
            r.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
            let (at, size) = (region.bounding_box_origin(), region.bounding_box_size());
            drawn = Rect {
                left: at.x,
                top: at.y,
                right: at.x + size.width as i32,
                bottom: at.y + size.height as i32,
            };
        });
        if self.bare {
            drawn = Rect {
                left: 0,
                top: 0,
                right: WIDE as i32,
                bottom: HIGH as i32,
            };
        }
        if drawn.left >= drawn.right || drawn.top >= drawn.bottom {
            return;
        }
        // Until it's on the screen. A frame that got lost is made up for
        // by the next one that way.
        self.bare = true;
        // Only the part that changed is copied. Android fills in the rest
        // from the frame before, or makes the part bigger if it can't.
        let mut to = match surface.lock(Some(&mut drawn)) {
            Ok(to) => to,
            Err(e) => {
                // It's going away: an event says so next.
                log::warn!("can't draw: {e}");
                return;
            }
        };
        let Some(lines) = to.lines() else { return };
        let part = |from: i32, to: i32, most: usize| {
            let to = usize::try_from(to).unwrap_or(0).min(most);
            usize::try_from(from).unwrap_or(0).min(to)..to
        };
        let (rows, columns) = (
            part(drawn.top, drawn.bottom, HIGH),
            part(drawn.left, drawn.right, WIDE),
        );
        let all = lines.zip(self.frame.chunks_exact(WIDE));
        for (line, from) in all.take(rows.end).skip(rows.start) {
            let line = line.chunks_exact_mut(4).take(columns.end);
            for (to, from) in line.skip(columns.start).zip(&from[columns.clone()]) {
                let from = [from.red, from.green, from.blue, 0xff];
                for (to, from) in to.iter_mut().zip(from) {
                    to.write(from);
                }
            }
        }
        self.bare = false;
    }
}
