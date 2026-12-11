//! GPU rendering on a DRM render node: GLES renderer, buffers for the
//! rendered picture and the formats offered to clients over linux-dmabuf.
//!
//! Clients get linear buffers only: a V4L2 converter reads a client buffer
//! that covers the whole picture directly, without a GPU pass.

use std::fs::OpenOptions;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use linauto_encode::Frame;
use smithay::backend::allocator::dmabuf::{AsDmabuf, Dmabuf};
use smithay::backend::allocator::gbm::{GbmAllocator, GbmBuffer, GbmBufferFlags, GbmDevice};
use smithay::backend::allocator::{Allocator, Buffer, Format, Fourcc, Modifier};
use smithay::backend::drm::DrmNode;
use smithay::backend::egl::{EGLContext, EGLDisplay};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::utils::DeviceFd;

/// Formats offered to clients. Eight bits per component: the stream has
/// eight, and the converter reads XRGB8888 and ARGB8888 client buffers
/// without composition. Clients choose deeper formats when offered.
const CLIENT_FORMATS: [Fourcc; 8] = [
    Fourcc::Xrgb8888,
    Fourcc::Argb8888,
    Fourcc::Xbgr8888,
    Fourcc::Abgr8888,
    Fourcc::Rgb565,
    Fourcc::Nv12,
    Fourcc::Yuv420,
    Fourcc::Yvu420,
];

pub struct Gpu {
    pub renderer: GlesRenderer,
    allocator: GbmAllocator<DeviceFd>,
    pub node: DrmNode,
    /// Formats of client buffers: of `CLIENT_FORMATS` what the renderer
    /// imports, linear only.
    pub formats: Vec<Format>,
}

/// A picture rendered by the GPU.
pub struct Picture {
    pub dmabuf: Dmabuf,
    _bo: GbmBuffer,
}

/// First render node of the system.
fn find_render_node() -> Result<PathBuf> {
    let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/dri")
        .context("/dev/dri")?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("renderD")))
        .collect();
    nodes.sort();
    nodes.into_iter().next().context("no DRM render node")
}

impl Gpu {
    /// Opens `node` (default: the first render node).
    pub fn open(node: Option<&Path>) -> Result<Self> {
        let path = match node {
            Some(p) => p.to_path_buf(),
            None => find_render_node()?,
        };
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_CLOEXEC)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        let fd = DeviceFd::from(OwnedFd::from(file));
        let node = DrmNode::from_file(&fd).context("DRM node")?;
        let gbm = GbmDevice::new(fd).context("GBM device")?;
        // SAFETY: the GBM device lives as long as the display.
        let display = unsafe { EGLDisplay::new(gbm.clone()) }.context("EGL display")?;
        let context = EGLContext::new(&display).context("EGL context")?;
        // SAFETY: the context is used by this renderer only.
        let renderer = unsafe { GlesRenderer::new(context) }.context("GLES renderer")?;
        let mut formats: Vec<Format> = renderer
            .egl_context()
            .dmabuf_texture_formats()
            .iter()
            .filter(|f| f.modifier == Modifier::Linear && CLIENT_FORMATS.contains(&f.code))
            .copied()
            .collect();
        formats.sort_by_key(|f| f.code as u32);
        anyhow::ensure!(
            formats.iter().any(|f| f.code == Fourcc::Xrgb8888),
            "{}: no linear XRGB8888 buffers",
            path.display()
        );
        let allocator = GbmAllocator::new(gbm, GbmBufferFlags::RENDERING);
        log::info!(
            "GPU {}: GLES renderer, linear client formats {}",
            path.display(),
            formats.iter().map(|f| format!("{:?}", f.code)).collect::<Vec<_>>().join(" ")
        );
        Ok(Self { renderer, allocator, node, formats })
    }

    /// A linear XRGB8888 buffer of `width` x `height` to render into.
    pub fn allocate(&mut self, width: u32, height: u32) -> Result<Picture> {
        let bo = self
            .allocator
            .create_buffer(width, height, Fourcc::Xrgb8888, &[Modifier::Linear])
            .context("allocating the picture buffer")?;
        let dmabuf = bo.export().context("exporting the picture buffer")?;
        anyhow::ensure!(dmabuf.format().modifier == Modifier::Linear, "picture buffer is not linear");
        Ok(Picture { dmabuf, _bo: bo })
    }

    /// A linear buffer of `width` x `height` bytes (R8) for a plane of a
    /// Y'CbCr frame.
    pub fn allocate_plane(&mut self, width: u32, height: u32) -> Result<GbmBuffer> {
        self.allocator.create_buffer(width, height, Fourcc::R8, &[Modifier::Linear]).context("allocating a plane buffer")
    }
}

/// The picture in a client or GPU buffer, if it is one linear plane in a
/// layout encoders take.
pub fn frame_of(dmabuf: &Dmabuf) -> Option<Frame> {
    let format = dmabuf.format();
    if dmabuf.num_planes() != 1 || dmabuf.y_inverted() || format.modifier != Modifier::Linear {
        return None;
    }
    Some(Frame {
        fd: dmabuf.handles().next()?.as_raw_fd(),
        offset: dmabuf.offsets().next()?,
        stride: dmabuf.strides().next()?,
        width: dmabuf.width(),
        height: dmabuf.height(),
        fourcc: format.code as u32,
    })
}
