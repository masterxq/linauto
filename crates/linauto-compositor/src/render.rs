//! Rendering into memory and encoding.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use linauto_encode::{EncoderSettings, Pipeline};
use linauto_ipc::ToSession;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::pixman::PixmanRenderer;
use smithay::backend::renderer::Bind;
use smithay::desktop::{layer_map_for_output, Space, Window};
use smithay::output::Output;
use smithay::reexports::pixman;
use smithay::utils::Transform;

/// Picture geometry requested by the session.
#[derive(Debug, Clone)]
pub struct Geometry {
    pub width: u32,
    pub height: u32,
    pub margin_w: u32,
    pub margin_h: u32,
    pub fps: u32,
    /// Output scale (physical pixels per logical pixel).
    pub scale: f64,
}

impl Geometry {
    /// Size of the area the user interface is drawn into.
    pub fn content(&self) -> (u32, u32) {
        ((self.width - self.margin_w) & !1, (self.height - self.margin_h) & !1)
    }

    /// Position of the content area inside the encoded picture.
    pub fn offset(&self) -> (u32, u32) {
        let (cw, ch) = self.content();
        (((self.width - cw) / 2) & !1, ((self.height - ch) / 2) & !1)
    }
}

pub struct Target {
    pub geometry: Geometry,
    /// Content area of the canvas of `pipeline`; dropped before it.
    image: pixman::Image<'static, 'static>,
    damage: OutputDamageTracker,
    age: usize,
    pipeline: Pipeline,
}

pub struct Renderer {
    pub pixman: PixmanRenderer,
    pub target: Option<Target>,
    pub running: bool,
    pub credit: u32,
    pub keyframe: bool,
    last_sent: Option<Instant>,
    last_damage: Option<Instant>,
    last_frame: Option<Instant>,
    start: Instant,
    pub pictures: u64,
}

/// Longest time without a new picture while the stream runs.
const KEEPALIVE: Duration = Duration::from_secs(1);
/// After a change, pictures keep coming at the full rate for this long:
/// head unit decoders may hold back a few pictures before displaying.
const SETTLE: Duration = Duration::from_millis(1000);

impl Renderer {
    pub fn new() -> Result<Self> {
        Ok(Self {
            pixman: PixmanRenderer::new().context("pixman renderer")?,
            target: None,
            running: false,
            credit: 0,
            keyframe: true,
            last_sent: None,
            last_damage: None,
            last_frame: None,
            start: Instant::now(),
            pictures: 0,
        })
    }

    pub fn configure(&mut self, g: Geometry, encoder: &str, converter: &str) -> Result<()> {
        anyhow::ensure!(g.width % 2 == 0 && g.height % 2 == 0 && g.width > g.margin_w && g.height > g.margin_h, "invalid geometry {g:?}");
        let (cw, ch) = g.content();
        let (ox, oy) = g.offset();
        // Release the devices of the previous picture size first.
        self.target = None;
        let settings = EncoderSettings { width: g.width, height: g.height, fps: g.fps, bitrate: g.width * g.height * g.fps / 8 };
        let mut pipeline = Pipeline::new(encoder, converter, &settings)?;
        let canvas = pipeline.canvas();
        anyhow::ensure!(canvas.width >= g.width && canvas.height >= g.height, "canvas smaller than the picture");
        // SAFETY: the content area lies inside the canvas, which lives as
        // long as the pipeline; the image is dropped before the pipeline.
        let image = unsafe {
            pixman::Image::from_raw_mut(
                pixman::FormatCode::X8R8G8B8,
                cw as usize,
                ch as usize,
                canvas.data.add(oy as usize * canvas.stride + ox as usize * 4) as *mut u32,
                canvas.stride,
                false,
            )
        }
        .map_err(|_| anyhow::anyhow!("creating the canvas image"))?;
        log::info!("output {}x{} (content {cw}x{ch}) at {} fps: {}", g.width, g.height, g.fps, pipeline.description());
        let damage = OutputDamageTracker::new((cw as i32, ch as i32), g.scale, Transform::Normal);
        self.target = Some(Target { geometry: g, image, damage, age: 0, pipeline });
        self.keyframe = true;
        Ok(())
    }

    pub fn period(&self) -> Duration {
        self.target
            .as_ref()
            .map(|t| Duration::from_micros(1_000_000 / t.geometry.fps.max(1) as u64))
            .unwrap_or(Duration::from_millis(100))
    }

    pub fn since_last_frame(&self) -> Duration {
        self.last_frame.map(|l| l.elapsed()).unwrap_or(Duration::MAX)
    }

    /// Renders the scene; encodes and returns messages for the session if
    /// a picture is due.
    pub fn frame(&mut self, output: &Output, space: &Space<Window>) -> Result<Vec<ToSession>> {
        let Some(t) = self.target.as_mut() else { return Ok(Vec::new()) };
        if !self.running || self.credit == 0 {
            return Ok(Vec::new());
        }
        self.last_frame = Some(Instant::now());
        t.pipeline.begin_cpu_access()?;
        let rendered = (|| {
            let mut fb = self.pixman.bind(&mut t.image)?;
            let res = smithay::desktop::space::render_output::<_, WaylandSurfaceRenderElement<PixmanRenderer>, _, _>(
                output,
                &mut self.pixman,
                &mut fb,
                1.0,
                t.age,
                [space],
                &[],
                &mut t.damage,
                [0.0, 0.0, 0.0, 1.0],
            )
            .map_err(|e| anyhow::anyhow!("rendering: {e:?}"))?;
            anyhow::Ok(res.damage.is_some_and(|d| !d.is_empty()))
        })();
        let ended = t.pipeline.end_cpu_access();
        let damaged = rendered?;
        ended?;
        t.age = 1;
        log::trace!("rendered, damage {damaged}");
        if damaged {
            self.last_damage = Some(Instant::now());
        }
        let settling = self.last_damage.is_some_and(|d| d.elapsed() < SETTLE);
        let due = damaged || settling || self.keyframe || self.last_sent.is_none_or(|l| l.elapsed() >= KEEPALIVE);
        if !due {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        if let Some(u) = t.pipeline.encode(self.keyframe)? {
            if let Some(c) = u.config {
                out.push(ToSession::CodecConfig(c));
            }
            out.push(ToSession::Picture {
                timestamp_us: self.start.elapsed().as_micros() as u64,
                keyframe: u.keyframe,
                data: u.data,
            });
            self.credit -= 1;
            self.keyframe = false;
            self.last_sent = Some(Instant::now());
            self.pictures += 1;
        }
        Ok(out)
    }

    /// Sends frame callbacks so clients draw their next frame.
    pub fn send_frames(&self, output: &Output, space: &Space<Window>, now: Duration) {
        for w in space.elements() {
            w.send_frame(output, now, Some(Duration::ZERO), |_, _| Some(output.clone()));
        }
        for l in layer_map_for_output(output).layers() {
            l.send_frame(output, now, Some(Duration::ZERO), |_, _| Some(output.clone()));
        }
    }
}
