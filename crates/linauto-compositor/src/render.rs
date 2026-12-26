//! Rendering and encoding.
//!
//! With a GPU, the scene is composed by GLES into a linear buffer that the
//! converter of the encoding pipeline reads as a DMA-BUF. A client buffer
//! that alone covers the whole picture goes to the converter as it is,
//! without composition. Without a converter, the rendered picture is read
//! back for the CPU conversion, unless the encoder imports NV12 DMA-BUFs:
//! then the GPU converts. Without a GPU, Pixman draws into the pipeline's
//! canvas.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use linauto_encode::{Conversion, EncoderSettings, FMT_XRGB8888, Frame, Pipeline, PipelineTimes, StepStart, StepTime};
use linauto_ipc::ToSession;
use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::allocator::{Buffer as _, Fourcc};
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::element::utils::{Relocate, RelocateRenderElement};
use smithay::backend::renderer::element::{render_elements, Element, Id, Kind, RenderElement, UnderlyingStorage};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::pixman::PixmanRenderer;
use smithay::backend::renderer::utils::{CommitCounter, DamageSet};
use smithay::backend::renderer::element::AsRenderElements;
use smithay::backend::renderer::{Bind, ExportMem, ImportAll, Renderer as RendererTrait};
use smithay::desktop::space::SpaceRenderElements;
use smithay::desktop::{layer_map_for_output, Space, Window};
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::pixman;
use smithay::utils::{Buffer, Logical, Physical, Rectangle, Scale, Transform};
use smithay::wayland::compositor::{with_states, RectangleKind, SurfaceAttributes};
use smithay::wayland::dmabuf::get_dmabuf;

use crate::gpu::{Gpu, Picture, frame_of};
use crate::gpuconv::GpuConverter;
use crate::pace::Pace;

/// NV12 buffers of the GPU conversion: one with the encoder, one being
/// written.
const GPU_CONVERSION_BUFFERS: u32 = 2;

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

/// Where pictures are drawn.
enum Surface {
    /// Content area of the canvas of the pipeline; dropped before it.
    Canvas(pixman::Image<'static, 'static>),
    /// Buffer the GPU renders into.
    Gpu(Picture),
}

pub struct Target {
    pub geometry: Geometry,
    encoder: String,
    converter: String,
    // Dropped before the pipeline.
    surface: Surface,
    damage: OutputDamageTracker,
    age: usize,
    /// Client buffer last passed on without composition.
    direct: Option<(Id, CommitCounter)>,
    /// Rendered picture read back for the CPU conversion.
    readback: Vec<u8>,
    /// Conversion of the rendered picture on the GPU.
    gpu_conv: Option<GpuConverter>,
    pipeline: Pipeline,
}

/// The picture of one frame.
enum Picked {
    Canvas,
    /// A DMA-BUF; the handle keeps it open until it is encoded.
    Buffer { frame: Frame, _open: Dmabuf },
    /// The picture in `Target::readback`, lines of `stride` bytes.
    Readback { stride: usize },
    /// The rendered picture, for the GPU conversion.
    Rendered,
}

pub struct Renderer {
    pixman: PixmanRenderer,
    /// GLES on a render node; `None`: Pixman.
    pub gpu: Option<Gpu>,
    pub target: Option<Target>,
    pub running: bool,
    pub credit: u32,
    pace: Pace,
    pub keyframe: bool,
    /// Client buffers covering the picture go to the encoder directly.
    pub direct_allowed: bool,
    last_sent: Option<Instant>,
    last_damage: Option<Instant>,
    /// Input from the car not yet followed by a changed picture.
    input_at: Option<Instant>,
    start: Instant,
    pub pictures: u64,
    pub direct_pictures: u64,
    /// Rendering (with the read back) and the pipeline steps since
    /// `times_since`, logged at debug level every `TIMES_PERIOD`.
    render_time: StepTime,
    pipeline_times: PipelineTimes,
    times_since: Instant,
    times_pictures: u64,
    /// The best video route a configuration reached, with the encoder and
    /// converter setting it was reached with.
    best: Option<(String, String, Route)>,
    /// Pictures in a row that were not encoded because of an error.
    faults: u32,
    /// Since the configuration by the session, for the summary at the end.
    stats: Stats,
}

/// How the pictures are made. The derived order ranks a route with a
/// hardware encoder above any without, then by the conversion, then GLES
/// above Pixman.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Route {
    hardware_encoder: bool,
    conversion: Conversion,
    gles: bool,
}

impl std::fmt::Display for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} rendering, {} conversion, {} encoder",
            if self.gles { "GLES" } else { "Pixman" },
            match self.conversion {
                Conversion::Cpu => "CPU",
                Conversion::Gpu => "GPU",
                Conversion::Device => "V4L2",
            },
            if self.hardware_encoder { "hardware" } else { "software" }
        )
    }
}

#[derive(Default)]
struct Stats {
    since: Option<Instant>,
    pictures: u64,
    direct: u64,
    /// Pictures the encoder did not take (busy).
    dropped: u64,
    /// Pictures lost to an error.
    errors: u64,
    /// Times the route was set up again after an error.
    restarts: u32,
    /// Steps down to a worse route.
    steps_down: u32,
    render: StepTime,
    convert: StepTime,
    encode: StepTime,
}

/// Errors in a row after which a video route is given up for a worse one.
/// Below that the same route is set up again: a single failure of a device
/// (after a suspend, a busy converter) must not cost the hardware path.
const FAULT_LIMIT: u32 = 3;
/// Tries of a configuration that comes out worse than one before, and the
/// pause between them (a device still closing).
const CONFIGURE_TRIES: u32 = 3;
const CONFIGURE_PAUSE: Duration = Duration::from_millis(150);

/// Interval of the debug log of the rendering and encoding times.
const TIMES_PERIOD: Duration = Duration::from_secs(10);

/// Longest time without a new picture while the stream runs.
const KEEPALIVE: Duration = Duration::from_secs(1);
/// After a change, pictures keep coming at the full rate for this long:
/// head unit decoders may hold back a few pictures before displaying.
const SETTLE: Duration = Duration::from_millis(1000);

type WholeElement<R> = SpaceRenderElements<R, WaylandSurfaceRenderElement<R>>;
render_elements! {
    GlesElement<=GlesRenderer>;
    Whole=WholeElement<GlesRenderer>,
    Part=PartElement<GlesRenderer>,
}
render_elements! {
    PixmanElement<=PixmanRenderer>;
    Whole=WholeElement<PixmanRenderer>,
    Part=PartElement<PixmanRenderer>,
}

impl Renderer {
    pub fn new(gpu: Option<Gpu>) -> Result<Self> {
        Ok(Self {
            pixman: PixmanRenderer::new().context("pixman renderer")?,
            gpu,
            target: None,
            running: false,
            credit: 0,
            pace: Pace::new(30),
            keyframe: true,
            direct_allowed: true,
            last_sent: None,
            last_damage: None,
            input_at: None,
            start: Instant::now(),
            pictures: 0,
            direct_pictures: 0,
            render_time: StepTime::default(),
            pipeline_times: PipelineTimes::default(),
            times_since: Instant::now(),
            times_pictures: 0,
            best: None,
            faults: 0,
            stats: Stats::default(),
        })
    }

    pub fn pixman_mut(&mut self) -> &mut PixmanRenderer {
        &mut self.pixman
    }

    /// Configuration by the session, for a car or a new picture size.
    pub fn configure(&mut self, g: Geometry, encoder: &str, converter: &str) -> Result<()> {
        self.summary();
        self.stats = Stats { since: Some(Instant::now()), ..Stats::default() };
        self.faults = 0;
        self.pace = Pace::new(g.fps);
        self.setup(g, encoder, converter)
    }

    /// Sets the video route up, from the best one down to the first that
    /// works. A result worse than one reached before with the same settings
    /// is tried again first.
    fn setup(&mut self, g: Geometry, encoder: &str, converter: &str) -> Result<()> {
        anyhow::ensure!(g.width % 2 == 0 && g.height % 2 == 0 && g.width > g.margin_w && g.height > g.margin_h, "invalid geometry {g:?}");
        // Release the devices of the previous picture size first.
        self.target = None;
        let known = self.best.as_ref().filter(|b| b.0 == encoder && b.1 == converter).map(|b| b.2);
        let mut tries = 0;
        let (target, route) = loop {
            tries += 1;
            let (target, gles) = match self.gpu.as_mut().map(|gpu| Self::gpu_target(gpu, &g, encoder, converter)) {
                Some(Ok(t)) => (t, true),
                Some(Err(e)) => {
                    log::warn!("GPU rendering not possible ({e:#})");
                    (Self::canvas_target(&g, encoder, converter)?, false)
                }
                None => (Self::canvas_target(&g, encoder, converter)?, false),
            };
            let route =
                Route { hardware_encoder: target.pipeline.hardware_encoder(), conversion: target.pipeline.conversion(), gles };
            match known {
                Some(best) if route < best && tries < CONFIGURE_TRIES => {
                    log::warn!("video route worse than before ({route}; before: {best}), try {tries} of {CONFIGURE_TRIES}");
                    drop(target);
                    std::thread::sleep(CONFIGURE_PAUSE);
                }
                Some(best) if route < best => {
                    log::error!("video route stays worse than before after {tries} tries ({route}; before: {best})");
                    self.stats.steps_down += 1;
                    break (target, route);
                }
                _ => break (target, route),
            }
        };
        if !route.gles && self.gpu.is_some() {
            // Clients must not keep GPU buffers that Pixman cannot read; the
            // GPU comes back with the next start of the compositor.
            log::error!("rendering with Pixman from now on");
            self.gpu = None;
            self.best = None;
        } else if known.is_none_or(|b| route > b) {
            self.best = Some((encoder.into(), converter.into(), route));
        }
        log::info!(
            "output {}x{} (content {}x{}) at {} fps, encoder setting {encoder}, converter setting {converter}, {}: {}",
            g.width,
            g.height,
            target.geometry.content().0,
            target.geometry.content().1,
            g.fps,
            if route.gles { "GLES" } else { "Pixman" },
            target.pipeline.description()
        );
        self.target = Some(target);
        self.keyframe = true;
        self.direct_allowed = true;
        Ok(())
    }

    /// One line about the pictures since the configuration, for reports
    /// long after the drive.
    pub fn summary(&mut self) {
        let st = std::mem::take(&mut self.stats);
        let Some(since) = st.since else { return };
        if st.pictures == 0 && st.errors == 0 {
            return;
        }
        log::info!(
            "video summary: {} pictures in {:.0} s ({} from client buffers), {} not taken by the encoder, {} lost to errors, \
             route set up again {} times, {} steps to a worse route; mean wall/CPU time: rendering {}, conversion {}, encoder {}",
            st.pictures,
            since.elapsed().as_secs_f64(),
            st.direct,
            st.dropped,
            st.errors,
            st.restarts,
            st.steps_down,
            st.render,
            st.convert,
            st.encode
        );
    }

    fn settings(g: &Geometry) -> EncoderSettings {
        EncoderSettings { width: g.width, height: g.height, fps: g.fps, bitrate: g.width * g.height * g.fps / 8 }
    }

    fn canvas_target(g: &Geometry, encoder: &str, converter: &str) -> Result<Target> {
        let (cw, ch) = g.content();
        let (ox, oy) = g.offset();
        let converter = if converter == "gpu" {
            log::warn!("no GPU for the conversion, converting on the CPU");
            "cpu"
        } else {
            converter
        };
        let mut pipeline = Pipeline::new(encoder, converter, &Self::settings(g), None)?;
        let canvas = pipeline.canvas()?;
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
        let damage = OutputDamageTracker::new((cw as i32, ch as i32), g.scale, Transform::Normal);
        Ok(Target {
            geometry: g.clone(),
            encoder: encoder.into(),
            converter: converter.into(),
            surface: Surface::Canvas(image), damage, age: 0, direct: None, readback: Vec::new(), gpu_conv: None, pipeline })
    }

    /// The pipeline behind GLES rendering: with `converter` "auto" a V4L2
    /// converter if one works, else the GPU converts for a V4L2 encoder
    /// that imports NV12, else the CPU.
    fn gpu_pipeline(gpu: &mut Gpu, settings: &EncoderSettings, encoder: &str, converter: &str) -> Result<(Pipeline, Option<GpuConverter>)> {
        if converter == "auto" || converter.starts_with("v4l2") {
            match Pipeline::new(encoder, if converter == "auto" { "v4l2" } else { converter }, settings, None) {
                Ok(p) => return Ok((p, None)),
                Err(e) if converter == "auto" => log::info!("no V4L2 conversion ({e:#})"),
                Err(e) => return Err(e),
            }
        }
        if converter == "auto" || converter == "gpu" {
            let mut conversion = || -> Result<(Pipeline, Option<GpuConverter>)> {
                let pipeline = Pipeline::imported(encoder, settings, GPU_CONVERSION_BUFFERS, "GPU conversion")?;
                let layout = pipeline.import_layout().context("no layout of the encoder's frames")?;
                let conv = GpuConverter::new(gpu, &layout, pipeline.colorimetry(), GPU_CONVERSION_BUFFERS)?;
                Ok((pipeline, Some(conv)))
            };
            match conversion() {
                Ok(r) => return Ok(r),
                Err(e) if converter == "auto" => log::info!("no GPU conversion ({e:#}), converting on the CPU"),
                Err(e) => return Err(e),
            }
        }
        Ok((Pipeline::new(encoder, "cpu", settings, None)?, None))
    }

    fn gpu_target(gpu: &mut Gpu, g: &Geometry, encoder: &str, converter: &str) -> Result<Target> {
        let settings = Self::settings(g);
        let (mut pipeline, gpu_conv) = Self::gpu_pipeline(gpu, &settings, encoder, converter)?;
        let layout = pipeline.frame_layout();
        let picture = gpu.allocate(layout.width, layout.height)?;
        let frame = frame_of(&picture.dmabuf).context("picture buffer layout")?;
        if pipeline.hardware_conversion() && !pipeline.accepts(&frame) {
            // The converter reads lines at the pitch of the GPU buffer.
            drop(pipeline);
            pipeline = Pipeline::new(encoder, converter, &settings, Some(frame.stride as usize))?;
            anyhow::ensure!(pipeline.accepts(&frame), "encoder takes no picture of {frame:?}");
        }
        // The whole picture: the content area is placed by relocation.
        let damage = OutputDamageTracker::new((g.width as i32, g.height as i32), g.scale, Transform::Normal);
        Ok(Target {
            geometry: g.clone(),
            encoder: encoder.into(),
            converter: converter.into(),
            surface: Surface::Gpu(picture), damage, age: 0, direct: None, readback: Vec::new(), gpu_conv, pipeline })
    }

    /// Stops and closes the encoding devices until the next configuration.
    pub fn release(&mut self) {
        self.summary();
        self.running = false;
        self.credit = 0;
        self.keyframe = true;
        self.target = None;
        self.input_at = None;
    }

    /// Whether the picture would go to the encoder as a client drew it.
    #[cfg(test)]
    pub fn passes_on(&mut self, output: &Output, space: &Space<Window>, map: Option<&Window>) -> bool {
        let (gpu, t) = (self.gpu.as_mut().unwrap(), self.target.as_ref().unwrap());
        let elements: Vec<GlesElement> = elements(&mut gpu.renderer, output, space, map).unwrap();
        direct_frame(&mut gpu.renderer, &elements, t, output.current_scale().fractional_scale()).is_some()
    }

    pub fn period(&self) -> Duration {
        if self.target.is_some() { self.pace.period() } else { Duration::from_millis(100) }
    }

    /// Time since the last picture went to the session: the frame rate
    /// limits pictures, not rendering without a change.
    pub fn since_last_frame(&self) -> Duration {
        self.last_sent.map(|l| l.elapsed()).unwrap_or(Duration::MAX)
    }

    /// Notes input from the car, for the time until the picture changes.
    pub fn input(&mut self) {
        self.input_at.get_or_insert_with(Instant::now);
    }

    /// Renders the scene; encodes and returns messages for the session if
    /// a picture is due. `rendered` is called once the scene is rendered,
    /// before encoding.
    pub fn frame(&mut self, output: &Output, space: &Space<Window>, map: Option<&Window>, rendered: &mut dyn FnMut()) -> Result<Vec<ToSession>> {
        let Some(t) = self.target.as_mut() else { return Ok(Vec::new()) };
        if !self.running || self.credit == 0 {
            return Ok(Vec::new());
        }
        let started = Instant::now();
        let render_start = StepStart::now();
        let (damaged, picked) = match &mut t.surface {
            Surface::Canvas(image) => {
                t.pipeline.begin_cpu_access()?;
                let rendered = (|| {
                    let mut fb = self.pixman.bind(image)?;
                    let elements: Vec<PixmanElement> = elements(&mut self.pixman, output, space, map)?;
                    let res = t
                        .damage
                        .render_output(&mut self.pixman, &mut fb, t.age, &elements, [0.0, 0.0, 0.0, 1.0])
                        .map_err(|e| anyhow::anyhow!("rendering: {e:?}"))?;
                    anyhow::Ok(res.damage.is_some_and(|d| !d.is_empty()))
                })();
                let ended = t.pipeline.end_cpu_access();
                let damaged = rendered?;
                ended?;
                t.age = 1;
                (damaged, Picked::Canvas)
            }
            Surface::Gpu(_) => {
                let gpu = self.gpu.as_mut().context("GPU target without a GPU")?;
                gpu_frame(gpu, t, output, space, map, self.direct_allowed)?
            }
        };
        self.render_time.add(render_start);
        self.stats.render.add(render_start);
        let direct = matches!(&picked, Picked::Buffer { .. }) && t.direct.is_some();
        log::trace!("rendered in {:.1} ms, damage {damaged}, direct {direct}", started.elapsed().as_secs_f64() * 1e3);
        rendered();
        if damaged {
            self.last_damage = Some(Instant::now());
        }
        // Not while pictures change all the time: a client that is a little
        // late gets its picture as soon as it comes, instead of the old one
        // once more and its own a period later.
        let settling = self.last_damage.is_some_and(|d| d.elapsed() < SETTLE && d.elapsed() > 2 * self.pace.period());
        let due = damaged || settling || self.keyframe || self.last_sent.is_none_or(|l| l.elapsed() >= KEEPALIVE);
        if !due {
            return Ok(Vec::new());
        }
        let encoded = match &picked {
            Picked::Canvas => t.pipeline.encode(self.keyframe),
            Picked::Buffer { frame, .. } => t.pipeline.encode_frame(frame, self.keyframe),
            Picked::Readback { stride } => t.pipeline.encode_pixels(&t.readback, *stride, self.keyframe),
            Picked::Rendered => match self.gpu.as_mut() {
                Some(gpu) => convert_on_gpu(gpu, t, self.keyframe, [&mut self.pipeline_times.convert, &mut self.stats.convert]),
                None => Err(anyhow::anyhow!("GPU conversion without a GPU")),
            },
        };
        let encoded = match encoded {
            Ok(u) => u,
            Err(e) => {
                self.faults += 1;
                self.stats.errors += 1;
                let failing = e.downcast_ref::<linauto_encode::EncoderFailing>().is_some();
                let rendered = matches!(picked, Picked::Rendered);
                let (g, encoder, converter) = (t.geometry.clone(), t.encoder.clone(), t.converter.clone());
                let what = match &picked {
                    Picked::Canvas => "the canvas",
                    Picked::Buffer { .. } if direct => "a client buffer",
                    Picked::Buffer { .. } => "the rendered picture",
                    Picked::Readback { .. } => "the picture read back",
                    Picked::Rendered => "the picture converted on the GPU",
                };
                drop(picked);
                if failing || self.faults < FAULT_LIMIT {
                    // The same route again, with its devices opened anew. An
                    // encoder that failed many pictures in a row has counted
                    // them itself.
                    log::warn!("encoding {what} failed ({e:#}), error {} in a row; setting the video route up again", self.faults);
                    self.stats.restarts += 1;
                    self.setup(g, &encoder, &converter)?;
                    return Ok(Vec::new());
                }
                self.faults = 0;
                self.stats.steps_down += 1;
                if rendered {
                    log::error!("GPU conversion failed {FAULT_LIMIT} times in a row ({e:#}), converting on the CPU for this car");
                    self.setup(g, &encoder, "cpu")?;
                } else if direct {
                    log::error!("client buffers failed {FAULT_LIMIT} times in a row ({e:#}), composing for this car");
                    self.direct_allowed = false;
                    if let Some(t) = self.target.as_mut() {
                        t.direct = None;
                        t.age = 0;
                    }
                } else if self.gpu.is_some() {
                    log::error!("encoding the rendered picture failed {FAULT_LIMIT} times in a row ({e:#}), rendering with Pixman");
                    self.gpu = None;
                    self.best = None;
                    self.setup(g, &encoder, &converter)?;
                } else {
                    return Err(e);
                }
                return Ok(Vec::new());
            }
        };
        drop(picked);
        log::trace!("encoded after {:.1} ms", started.elapsed().as_secs_f64() * 1e3);
        let p = t.pipeline.take_times();
        for (sum, total, step) in [
            (&mut self.pipeline_times.convert, &mut self.stats.convert, p.convert),
            (&mut self.pipeline_times.encode, &mut self.stats.encode, p.encode),
        ] {
            for s in [sum, total] {
                s.count += step.count;
                s.wall += step.wall;
                s.cpu += step.cpu;
            }
        }
        self.pace.took(started.elapsed());
        if encoded.is_none() {
            self.stats.dropped += 1;
        }
        let mut out = Vec::new();
        if let Some(u) = encoded {
            if let Some(c) = u.config {
                match linauto_encode::h264_profile_level(&c) {
                    Some((profile, flags, level)) => log::info!(
                        "stream parameters: H.264 profile {profile} (constraint flags {flags:#04x}), level {}.{}",
                        level / 10,
                        level % 10
                    ),
                    None => log::warn!("stream parameters without a sequence parameter set ({} bytes)", c.len()),
                }
                out.push(ToSession::CodecConfig(c));
            }
            out.push(ToSession::Picture {
                // Of the picture, whatever time the encoder took.
                timestamp_us: started.duration_since(self.start).as_micros() as u64,
                keyframe: u.keyframe,
                data: u.data,
            });
            self.credit -= 1;
            self.keyframe = false;
            self.faults = 0;
            self.stats.pictures += 1;
            self.stats.direct += direct as u64;
            self.times_pictures += 1;
            // The period counts from the start of the frame, as the clock does.
            self.last_sent = Some(started);
            self.pictures += 1;
            if direct {
                self.direct_pictures += 1;
            }
            if damaged {
                if let Some(i) = self.input_at.take() {
                    log::debug!("changed picture {:.1} ms after input{}", i.elapsed().as_secs_f64() * 1e3, if direct { " (direct)" } else { "" });
                }
            }
        }
        self.log_times();
        Ok(out)
    }

    /// Technical details for the page of the settings that shows them.
    pub fn details(&self) -> crate::carbus::Details {
        let mut m = crate::carbus::Details::new();
        let mut put = |k: &str, v: zbus::Variant<'_>| {
            if let Ok(v) = v.try_to_owned() {
                m.insert(k.to_string(), v);
            }
        };
        let ms = |t: &StepTime| if t.count == 0 { 0.0 } else { t.wall.as_secs_f64() * 1e3 / t.count as f64 };
        let s = &self.stats;
        put("Pictures", s.pictures.into());
        put("Direct", s.direct.into());
        put("Dropped", s.dropped.into());
        put("Errors", s.errors.into());
        put("Restarts", s.restarts.into());
        put("StepsDown", s.steps_down.into());
        // Means per picture since the car connected.
        put("RenderMs", ms(&s.render).into());
        put("ConvertMs", ms(&s.convert).into());
        put("EncodeMs", ms(&s.encode).into());
        put("Gpu", self.gpu.is_some().into());
        if let Some(t) = &self.target {
            put("DirectNow", t.direct.is_some().into());
            put("HardwareEncoder", t.pipeline.hardware_encoder().into());
            put("Pipeline", t.pipeline.description().into());
            let conversion = match t.pipeline.conversion() {
                Conversion::Cpu => "cpu",
                Conversion::Gpu => "gpu",
                Conversion::Device => "device",
            };
            put("Conversion", conversion.into());
        }
        m
    }

    /// Logs the mean times per picture of the last period.
    fn log_times(&mut self) {
        let el = self.times_since.elapsed();
        if el < TIMES_PERIOD {
            return;
        }
        if self.times_pictures > 0 {
            let p = &self.pipeline_times;
            log::debug!(
                "{} pictures in {:.1} s ({:.1}/s); mean wall/CPU time: rendering {} ({} times), conversion {}, encoder {}",
                self.times_pictures,
                el.as_secs_f64(),
                self.times_pictures as f64 / el.as_secs_f64(),
                self.render_time,
                self.render_time.count,
                p.convert,
                p.encode
            );
        }
        self.render_time = StepTime::default();
        self.pipeline_times = PipelineTimes::default();
        self.times_since = Instant::now();
        self.times_pictures = 0;
    }
}

/// Sends frame callbacks so clients draw their next frame.
pub fn send_frames(output: &Output, space: &Space<Window>, map: Option<&Window>, now: Duration) {
    for w in space.elements().chain(map) {
        w.send_frame(output, now, Some(Duration::ZERO), |_, _| Some(output.clone()));
    }
    for l in layer_map_for_output(output).layers() {
        l.send_frame(output, now, Some(Duration::ZERO), |_, _| Some(output.clone()));
    }
}

/// The parts of a surface that take input, when it leaves some out: the
/// user interface over the map draws nothing anywhere else.
fn input_parts(surface: &WlSurface) -> Option<Vec<Rectangle<i32, Logical>>> {
    let region = with_states(surface, |s| s.cached_state.get::<SurfaceAttributes>().current().input_region.clone())?;
    // Rectangles that overlap would be blended twice.
    let apart = |i: usize| region.rects[i + 1..].iter().all(|(_, r)| !r.overlaps(region.rects[i].1));
    let simple = (0..region.rects.len()).all(|i| matches!(region.rects[i].0, RectangleKind::Add) && apart(i));
    (simple && region.rects.len() > 1).then(|| region.rects.iter().map(|(_, r)| *r).collect())
}

/// A part of a surface in the picture; parts that touch still do.
fn physical(part: &Rectangle<i32, Logical>, scale: f64) -> Rectangle<i32, Physical> {
    let at = |v: i32| (v as f64 * scale).round() as i32;
    let (x, y) = (at(part.loc.x), at(part.loc.y));
    let size = (at(part.loc.x + part.size.w) - x, at(part.loc.y + part.size.h) - y);
    Rectangle::new((x, y).into(), size.into())
}

/// A surface that is drawn in parts only: blending the empty rest over the
/// map would cost as much as drawing the map itself. In one draw call, which
/// a mobile GPU takes far better than a part each.
struct PartElement<R: RendererTrait> {
    element: WaylandSurfaceRenderElement<R>,
    /// Relative to the element.
    parts: Vec<Rectangle<i32, Physical>>,
}

impl<R: RendererTrait + ImportAll> Element for PartElement<R> {
    fn id(&self) -> &Id {
        self.element.id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.element.current_commit()
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        self.element.src()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.element.geometry(scale)
    }
    fn transform(&self) -> Transform {
        self.element.transform()
    }
    fn damage_since(&self, scale: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        self.element.damage_since(scale, commit)
    }
    fn alpha(&self) -> f32 {
        self.element.alpha()
    }
    fn kind(&self) -> Kind {
        self.element.kind()
    }
}

impl<R> RenderElement<R> for PartElement<R>
where
    R: RendererTrait + ImportAll,
    R::TextureId: Clone + 'static,
{
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        let parts: Vec<_> = damage.iter().flat_map(|d| self.parts.iter().filter_map(|p| p.intersection(*d))).filter(|r| !r.is_empty()).collect();
        if parts.is_empty() {
            return Ok(());
        }
        self.element.draw(frame, src, dst, &parts, opaque)
    }
}

/// What is to be seen, front to back; the map lies below everything.
fn elements<R, E>(renderer: &mut R, output: &Output, space: &Space<Window>, map: Option<&Window>) -> Result<Vec<E>>
where
    R: RendererTrait + ImportAll,
    E: From<WholeElement<R>> + From<PartElement<R>>,
    R::TextureId: Clone + 'static,
{
    let scene = smithay::desktop::space::space_render_elements(renderer, [space], output, 1.0)
        .map_err(|e| anyhow::anyhow!("render elements: {e:?}"))?;
    let Some(m) = map else { return Ok(scene.into_iter().map(E::from).collect()) };
    let scale = output.current_scale().fractional_scale();
    let open = layer_map_for_output(output)
        .layers()
        .find_map(|l| Some(Id::from_wayland_resource(l.wl_surface())).zip(input_parts(l.wl_surface())));
    let mut all = Vec::new();
    for e in scene {
        match (&open, e) {
            (Some((id, parts)), SpaceRenderElements::Surface(element)) if element.id() == id => {
                let parts = parts.iter().map(|r| physical(r, scale)).collect();
                all.push(PartElement { element, parts }.into());
            }
            (_, e) => all.push(e.into()),
        }
    }
    let below = m.render_elements::<WaylandSurfaceRenderElement<R>>(renderer, (0, 0).into(), scale.into(), 1.0);
    all.extend(below.into_iter().map(|e| E::from(SpaceRenderElements::Surface(e))));
    Ok(all)
}

/// Renders the scene on the GPU, or picks the client buffer that alone
/// makes the picture. Returns whether the picture changed.
fn gpu_frame(gpu: &mut Gpu, t: &mut Target, output: &Output, space: &Space<Window>, map: Option<&Window>, direct_allowed: bool) -> Result<(bool, Picked)> {
    let scale = output.current_scale().fractional_scale();
    let elements: Vec<GlesElement> = elements(&mut gpu.renderer, output, space, map)?;
    let converter = t.pipeline.hardware_conversion();
    if direct_allowed && converter {
        if let Some((frame, dmabuf, key)) = direct_frame(&mut gpu.renderer, &elements, t, scale) {
            let changed = t.direct.as_ref() != Some(&key);
            t.direct = Some(key);
            // Composition starts afresh after direct pictures.
            t.age = 0;
            return Ok((changed, Picked::Buffer { frame, _open: dmabuf }));
        }
    }
    t.direct = None;
    let (ox, oy) = t.geometry.offset();
    let elements: Vec<RelocateRenderElement<GlesElement>> = elements
        .into_iter()
        .map(|e| RelocateRenderElement::from_element(e, (ox as i32, oy as i32), Relocate::Relative))
        .collect();
    let Surface::Gpu(picture) = &mut t.surface else { anyhow::bail!("no GPU picture buffer") };
    let frame = frame_of(&picture.dmabuf).context("picture buffer layout")?;
    let dmabuf = picture.dmabuf.clone();
    let mut fb = gpu.renderer.bind(&mut picture.dmabuf).map_err(|e| anyhow::anyhow!("binding the picture buffer: {e:?}"))?;
    let res = t
        .damage
        .render_output(&mut gpu.renderer, &mut fb, t.age, &elements, [0.0, 0.0, 0.0, 1.0])
        .map_err(|e| anyhow::anyhow!("rendering: {e:?}"))?;
    let damaged = res.damage.is_some_and(|d| !d.is_empty());
    // V4L2 devices do not wait for the fences of imported buffers.
    res.sync.wait().map_err(|_| anyhow::anyhow!("waiting for the GPU interrupted"))?;
    let first = t.age == 0;
    t.age = 1;
    if converter {
        return Ok((damaged, Picked::Buffer { frame, _open: dmabuf }));
    }
    if t.gpu_conv.is_some() {
        return Ok((damaged, Picked::Rendered));
    }
    // Read back through the GPU: a CPU mapping of the buffer may be
    // uncached device memory.
    if damaged || first || t.readback.is_empty() {
        let region = Rectangle::from_size((frame.width as i32, frame.height as i32).into());
        let mapping = gpu.renderer.copy_framebuffer(&fb, region, Fourcc::Xrgb8888).map_err(|e| anyhow::anyhow!("reading back: {e:?}"))?;
        let data = gpu.renderer.map_texture(&mapping).map_err(|e| anyhow::anyhow!("reading back: {e:?}"))?;
        t.readback.clear();
        t.readback.extend_from_slice(data);
    }
    Ok((damaged, Picked::Readback { stride: frame.width as usize * 4 }))
}

/// Converts the rendered picture into a free NV12 buffer of the encoder
/// and encodes it; the conversion time goes to `times`.
fn convert_on_gpu(gpu: &mut Gpu, t: &mut Target, keyframe: bool, times: [&mut StepTime; 2]) -> Result<Option<linauto_encode::EncodedUnit>> {
    let Some(index) = t.pipeline.free_import()? else {
        log::warn!("encoder busy, frame dropped");
        return Ok(None);
    };
    let (Some(conv), Surface::Gpu(picture)) = (t.gpu_conv.as_mut(), &t.surface) else {
        anyhow::bail!("no GPU conversion");
    };
    let start = StepStart::now();
    let sync = conv.convert(&mut gpu.renderer, &picture.dmabuf, index)?;
    // V4L2 devices do not wait for the fences of imported buffers.
    sync.wait().map_err(|_| anyhow::anyhow!("waiting for the GPU interrupted"))?;
    for time in times {
        time.add(start);
    }
    let planes = conv.planes(index);
    t.pipeline.encode_import(index, &planes, keyframe)
}

/// The client buffer that makes the whole picture: the topmost element,
/// covering the whole encoded picture unscaled (with margins: a surface
/// reaching over the output edges by the margins), opaque or with nothing
/// behind it. Premultiplied alpha over the black background is the colour
/// itself, so the alpha channel can be ignored then.
fn direct_frame(
    renderer: &mut GlesRenderer,
    elements: &[GlesElement],
    t: &Target,
    scale: f64,
) -> Option<(Frame, Dmabuf, (Id, CommitCounter))> {
    let top = elements.first()?;
    let (ox, oy) = t.geometry.offset();
    let picture: Rectangle<i32, Physical> =
        Rectangle::new((-(ox as i32), -(oy as i32)).into(), (t.geometry.width as i32, t.geometry.height as i32).into());
    let full: Rectangle<i32, Physical> = Rectangle::from_size(picture.size);
    let reject = |why: &str| {
        log::trace!("composing: {why}");
        None
    };
    if top.geometry(scale.into()) != picture || top.transform() != Transform::Normal || top.alpha() < 1.0 {
        return reject("topmost element does not cover the picture");
    }
    let dmabuf = match top.underlying_storage(renderer) {
        Some(UnderlyingStorage::Wayland(buffer)) => match get_dmabuf(buffer) {
            Ok(d) => d.clone(),
            Err(_) => return reject("no DMA-BUF"),
        },
        _ => return reject("no client buffer"),
    };
    if top.src() != Rectangle::from_size(dmabuf.size().to_f64()) {
        return reject("buffer cropped or scaled");
    }
    let Some(frame) = frame_of(&dmabuf) else { return reject("buffer layout") };
    let opaque = frame.fourcc == FMT_XRGB8888
        || elements.len() == 1
        || full.subtract_rects(top.opaque_regions(scale.into())).is_empty();
    if !opaque {
        return reject("translucent buffer over other elements");
    }
    if !t.pipeline.accepts(&frame) {
        log::trace!("composing: {frame:?} does not fit {:?}", t.pipeline.frame_layout());
        return None;
    }
    Some((frame, dmabuf, (top.id().clone(), top.current_commit())))
}
