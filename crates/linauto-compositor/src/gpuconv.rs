//! RGB to NV12 conversion on the GPU, for encoders that import NV12
//! DMA-BUFs and have no V4L2 converter next to them.
//!
//! Two passes per picture with a shader over the rendered picture: the
//! luma plane as a one-component (R8) target of the picture size, the
//! chroma plane as a two-component (GR88: Cb in the first byte, Cr in the
//! second) target of half the size. Linear filtering samples the chroma
//! pass at the centre of each 2x2 block: the mean of the four pixels, as
//! the CPU conversion takes it. The planes are views (offset, pitch) into
//! linear GBM buffers laid out as the encoder's source format.

use std::os::fd::{AsFd, AsRawFd, OwnedFd, RawFd};

use anyhow::{Context, Result};
use linauto_encode::{Colorimetry, SourceLayout, ycbcr_rows};
use smithay::backend::allocator::dmabuf::{AsDmabuf, Dmabuf, DmabufFlags};
use smithay::backend::allocator::gbm::GbmBuffer;
use smithay::backend::allocator::{Fourcc, Modifier};
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName, UniformType};
use smithay::backend::renderer::sync::SyncPoint;
use smithay::backend::renderer::{Bind, Frame as _, ImportDma, Renderer, TextureFilter};
use smithay::utils::{Rectangle, Transform};

use crate::gpu::Gpu;

/// Output components: `first` and `second` are factors of R, G, B and the
/// offset; the target keeps as many components as it has.
const SHADER: &str = r#"
#version 100

//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
uniform vec4 first;
uniform vec4 second;
varying vec2 v_coords;

void main() {
    vec3 c = texture2D(tex, v_coords).rgb;
    gl_FragColor = vec4(dot(c, first.xyz) + first.w, dot(c, second.xyz) + second.w, 0.0, 1.0);
}
"#;

/// One NV12 frame: the planes as render targets and as encoder planes.
struct Target {
    luma: Dmabuf,
    chroma: Dmabuf,
    /// DMA-BUF and length per encoder plane.
    planes: Vec<(OwnedFd, u32)>,
    _bos: Vec<GbmBuffer>,
}

pub struct GpuConverter {
    program: GlesTexProgram,
    rows: [[f32; 4]; 3],
    width: u32,
    height: u32,
    targets: Vec<Target>,
    /// The rendered picture as a texture, imported on first use.
    source: Option<GlesTexture>,
}

/// Size of a DMA-BUF.
fn dmabuf_len(fd: RawFd) -> Result<u32> {
    // SAFETY: lseek on a valid descriptor.
    let len = unsafe { libc::lseek(fd, 0, libc::SEEK_END) };
    anyhow::ensure!(len > 0, "size of a DMA-BUF unknown");
    Ok(len as u32)
}

/// A view of `width` x `height` pixels of `format` at `offset` into the
/// linear buffer `fd`, lines `pitch` bytes apart.
fn view(fd: &OwnedFd, width: u32, height: u32, format: Fourcc, offset: usize, pitch: usize) -> Result<Dmabuf> {
    let mut b = Dmabuf::builder((width as i32, height as i32), format, Modifier::Linear, DmabufFlags::empty());
    b.add_plane(fd.try_clone().context("duplicating a DMA-BUF")?, 0, offset as u32, pitch as u32);
    b.build().context("plane view")
}

impl GpuConverter {
    /// `buffers` NV12 frames laid out as `layout`, with the Y'CbCr
    /// encoding `colorimetry`.
    pub fn new(gpu: &mut Gpu, layout: &SourceLayout, colorimetry: Colorimetry, buffers: u32) -> Result<Self> {
        let (w, h) = (layout.width, layout.height);
        anyhow::ensure!(w % 2 == 0 && h % 2 == 0, "odd picture size {w}x{h}");
        let program = gpu
            .renderer
            .compile_custom_texture_shader(
                SHADER,
                &[UniformName::new("first", UniformType::_4f), UniformName::new("second", UniformType::_4f)],
            )
            .map_err(|e| anyhow::anyhow!("compiling the conversion shader: {e:?}"))?;
        let mut targets = Vec::new();
        for _ in 0..buffers {
            let (luma_fd, chroma_fd, offset, bos) = if layout.planes == 1 {
                // Luma and chroma in one buffer: as many one-byte lines of
                // the pitch as the encoder's frame size needs.
                let lines = layout.sizes[0].div_ceil(layout.pitch[0]) as u32;
                let bo = gpu.allocate_plane(layout.pitch[0] as u32, lines)?;
                let fd = Self::export(&bo, layout.pitch[0])?;
                (fd.try_clone()?, fd, layout.chroma_offset, vec![bo])
            } else {
                let lines0 = layout.sizes[0].div_ceil(layout.pitch[0]) as u32;
                let lines1 = layout.sizes[1].div_ceil(layout.pitch[1]) as u32;
                let bo0 = gpu.allocate_plane(layout.pitch[0] as u32, lines0)?;
                let bo1 = gpu.allocate_plane(layout.pitch[1] as u32, lines1)?;
                (Self::export(&bo0, layout.pitch[0])?, Self::export(&bo1, layout.pitch[1])?, 0, vec![bo0, bo1])
            };
            let luma = view(&luma_fd, w, h, Fourcc::R8, 0, layout.pitch[0])?;
            let chroma = view(&chroma_fd, w / 2, h / 2, Fourcc::Gr88, offset, layout.pitch[1])?;
            let mut planes = vec![(luma_fd, 0)];
            if layout.planes == 2 {
                planes.push((chroma_fd, 0));
            }
            for p in planes.iter_mut() {
                p.1 = dmabuf_len(p.0.as_raw_fd())?;
            }
            targets.push(Target { luma, chroma, planes, _bos: bos });
        }
        let mut c = Self { program, rows: ycbcr_rows(colorimetry), width: w, height: h, targets, source: None };
        // Fail now, not with the first picture, if the GPU cannot render
        // into the planes.
        for t in c.targets.iter_mut() {
            for target in [&mut t.luma, &mut t.chroma] {
                gpu.renderer.bind(target).map_err(|e| anyhow::anyhow!("rendering into an NV12 plane: {e:?}"))?;
            }
        }
        Ok(c)
    }

    /// The buffer's DMA-BUF, if its lines are `pitch` bytes apart.
    fn export(bo: &GbmBuffer, pitch: usize) -> Result<OwnedFd> {
        let d = bo.export().context("exporting an NV12 buffer")?;
        let stride = d.strides().next().context("no plane")? as usize;
        anyhow::ensure!(stride == pitch, "GPU buffer pitch {stride}, encoder needs {pitch}");
        let fd = d.handles().next().context("no plane")?.as_fd().try_clone_to_owned().context("duplicating a DMA-BUF")?;
        Ok(fd)
    }

    /// Converts `picture` (the rendered picture, of the target size) into
    /// NV12 buffer `index`. The returned sync point is reached when the GPU
    /// is done.
    pub fn convert(&mut self, renderer: &mut GlesRenderer, picture: &Dmabuf, index: usize) -> Result<SyncPoint> {
        if self.source.is_none() {
            let tex = renderer.import_dmabuf(picture, None).map_err(|e| anyhow::anyhow!("importing the picture: {e:?}"))?;
            self.source = Some(tex);
        }
        let tex = self.source.as_ref().expect("imported above");
        let [y, cb, cr] = self.rows;
        let (w, h) = (self.width as i32, self.height as i32);
        let src = Rectangle::from_size((w as f64, h as f64).into());
        renderer.downscale_filter(TextureFilter::Linear).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let t = &mut self.targets[index];
        let mut sync = SyncPoint::signaled();
        for (target, size, first, second) in [(&mut t.luma, (w, h), y, y), (&mut t.chroma, (w / 2, h / 2), cb, cr)] {
            let mut fb = renderer.bind(target).map_err(|e| anyhow::anyhow!("binding an NV12 plane: {e:?}"))?;
            let dst = Rectangle::from_size(size.into());
            let mut frame = renderer
                .render(&mut fb, size.into(), Transform::Normal)
                .map_err(|e| anyhow::anyhow!("rendering an NV12 plane: {e:?}"))?;
            frame
                .render_texture_from_to(
                    tex,
                    src,
                    dst,
                    &[dst],
                    &[dst],
                    Transform::Normal,
                    1.0,
                    Some(&self.program),
                    &[Uniform::new("first", first), Uniform::new("second", second)],
                )
                .map_err(|e| anyhow::anyhow!("converting: {e:?}"))?;
            sync = frame.finish().map_err(|e| anyhow::anyhow!("finishing an NV12 plane: {e:?}"))?;
        }
        Ok(sync)
    }

    /// DMA-BUF and length per encoder plane of buffer `index`.
    pub fn planes(&self, index: usize) -> Vec<(RawFd, u32)> {
        self.targets[index].planes.iter().map(|(fd, len)| (fd.as_raw_fd(), *len)).collect()
    }
}
