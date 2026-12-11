//! V4L2 memory-to-memory converter from XRGB8888 to NV12 or NV12M.
//!
//! Sources are imported DMA-BUFs (the compositor canvas, a rendered
//! picture or a client buffer). Each distinct source keeps its own OUTPUT
//! buffer index, so that the device keeps its mapping while the same
//! buffers come in rotation. The converter writes into its own buffers,
//! which are exported as DMA-BUFs so that an encoder reads them without a
//! copy. The Y'CbCr matrix and range are set on the CAPTURE format.

use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::Colorimetry;
use crate::v4l2::{
    BUF_FLAG_ERROR, BUF_FLAG_TIMESTAMP_COPY, BUF_TYPE_CAPTURE_MPLANE, BUF_TYPE_OUTPUT_MPLANE, CAP_VIDEO_M2M_MPLANE,
    Buffer, COLORSPACE_SRGB, ExportBuffer, FIELD_NONE, FMT_NV12, FMT_NV12M, Format, MEMORY_DMABUF, MEMORY_MMAP, Plane,
    QUANTIZATION_FULL_RANGE, SourceLayout, VIDIOC_EXPBUF, VIDIOC_QBUF, VIDIOC_S_FMT, colorimetry_of, dequeue_buffer,
    device_caps, find_m2m, fourcc, open_device, poll, request, set_colorimetry, stream, xioctl, zeroed,
};

/// DRM XRGB8888: bytes B, G, R, X in memory.
pub const FMT_XRGB8888: u32 = fourcc(b"XR24");

/// OUTPUT buffer indices for imported sources. A source that is not among
/// them replaces the one used longest ago, which drops its mapping.
const SOURCE_SLOTS: u32 = 4;

/// A frame in a DMA-BUF, laid out as [`V4l2Converter::source_layout`]
/// says, starting `offset` bytes into the buffer.
#[derive(Debug, Clone, Copy)]
pub struct Source {
    pub fd: RawFd,
    pub offset: u32,
}

/// Identity of a DMA-BUF: its inode, unique while the system runs.
fn buffer_id(fd: RawFd) -> Result<(u64, u64)> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } < 0 {
        return Err(std::io::Error::last_os_error()).context("fstat of a source buffer");
    }
    let len = unsafe { libc::lseek(fd, 0, libc::SEEK_END) };
    anyhow::ensure!(len > 0, "size of a source buffer unknown");
    Ok((st.st_ino as u64, len as u64))
}

/// Memory-to-memory devices that turn XRGB8888 into NV12 or NV12M.
pub fn find_devices() -> Vec<PathBuf> {
    find_m2m(|out, cap| out.contains(&FMT_XRGB8888) && (cap.contains(&FMT_NV12M) || cap.contains(&FMT_NV12)))
}

pub struct V4l2Converter {
    file: File,
    card: String,
    path: PathBuf,
    source_pitch: usize,
    source_size: u32,
    planes: usize,
    /// Exported DMA-BUF and length per CAPTURE buffer and plane.
    targets: Vec<Vec<(OwnedFd, u32)>>,
    /// Source buffer (inode) per OUTPUT index and when it was last used.
    slots: Vec<Option<(u64, u64)>>,
    uses: u64,
}

impl V4l2Converter {
    /// Opens `device` (or the first suitable one) for XRGB8888 source
    /// frames of `target.width` x `target.height` and destination frames
    /// laid out as `target` with the Y'CbCr encoding `colorimetry`.
    /// `buffers` destination buffers are used in rotation. Source lines are
    /// `source_pitch` bytes apart (default: four bytes per pixel).
    pub fn new(
        device: Option<&Path>,
        target: &SourceLayout,
        colorimetry: Colorimetry,
        buffers: u32,
        source_pitch: Option<usize>,
    ) -> Result<Self> {
        let path = match device {
            Some(p) => p.to_path_buf(),
            None => find_devices().into_iter().next().context("no V4L2 RGB converter found")?,
        };
        let file = open_device(&path)?;
        let fd = file.as_raw_fd();
        let (card, caps) = device_caps(fd).context("VIDIOC_QUERYCAP")?;
        anyhow::ensure!(caps & CAP_VIDEO_M2M_MPLANE != 0, "{} is no multi-planar memory-to-memory device", path.display());
        let (w, h) = (target.width, target.height);

        let mut f: Format = zeroed();
        f.type_ = BUF_TYPE_OUTPUT_MPLANE;
        // SAFETY: pix_mp is the active member for multi-planar types.
        unsafe {
            f.fmt.pix_mp.width = w;
            f.fmt.pix_mp.height = h;
            f.fmt.pix_mp.pixelformat = FMT_XRGB8888;
            f.fmt.pix_mp.field = FIELD_NONE;
            f.fmt.pix_mp.num_planes = 1;
            f.fmt.pix_mp.plane_fmt[0].bytesperline = source_pitch.unwrap_or(w as usize * 4) as u32;
            f.fmt.pix_mp.colorspace = COLORSPACE_SRGB;
            f.fmt.pix_mp.quantization = QUANTIZATION_FULL_RANGE;
        }
        xioctl(fd, VIDIOC_S_FMT, &mut f).context("setting the source format")?;
        let src = unsafe { f.fmt.pix_mp };
        let (sw, sh, sfmt) = (src.width, src.height, src.pixelformat);
        anyhow::ensure!(sfmt == FMT_XRGB8888 && sw == w && sh == h, "source format {w}x{h} XR24 refused");
        let sp = src.plane_fmt[0];
        let (pitch, source_size) = (sp.bytesperline as usize, sp.sizeimage);
        if let Some(p) = source_pitch {
            anyhow::ensure!(pitch == p, "source line pitch {p} refused, the converter takes {pitch}");
        }
        let source_pitch = pitch;

        // The capture colorimetry is reset by the source format: set it now.
        let mut f: Format = zeroed();
        f.type_ = BUF_TYPE_CAPTURE_MPLANE;
        unsafe {
            f.fmt.pix_mp.width = w;
            f.fmt.pix_mp.height = h;
            f.fmt.pix_mp.pixelformat = target.fourcc;
            f.fmt.pix_mp.field = FIELD_NONE;
            f.fmt.pix_mp.num_planes = target.planes as u8;
            for k in 0..target.planes {
                f.fmt.pix_mp.plane_fmt[k].bytesperline = target.pitch[k] as u32;
            }
            set_colorimetry(&mut f.fmt.pix_mp, colorimetry);
        }
        xioctl(fd, VIDIOC_S_FMT, &mut f).context("setting the destination format")?;
        let dst = unsafe { f.fmt.pix_mp };
        let (dw, dh, dfmt, np) = (dst.width, dst.height, dst.pixelformat, dst.num_planes as usize);
        anyhow::ensure!(dfmt == target.fourcc && dw == w && dh == h && np == target.planes, "destination format refused");
        if np == 1 {
            let offset = dst.plane_fmt[0].bytesperline as usize * dh as usize;
            anyhow::ensure!(
                offset == target.chroma_offset,
                "converter writes chroma at {offset}, encoder reads it at {}",
                target.chroma_offset
            );
        }
        for k in 0..np {
            let p = dst.plane_fmt[k];
            let (bpl, size) = (p.bytesperline as usize, p.sizeimage as usize);
            anyhow::ensure!(
                bpl == target.pitch[k] && size >= target.sizes[k],
                "converter plane {k}: pitch {bpl} size {size}, encoder needs pitch {} size {}",
                target.pitch[k],
                target.sizes[k]
            );
        }
        let got = colorimetry_of(&dst)?;
        anyhow::ensure!(got == colorimetry, "converter writes {got}, not {colorimetry}");

        let n = request(fd, BUF_TYPE_OUTPUT_MPLANE, MEMORY_DMABUF, SOURCE_SLOTS).context("VIDIOC_REQBUFS (source)")?;
        anyhow::ensure!(n >= 1, "no source buffer");
        let slots = vec![None; n as usize];
        let n = request(fd, BUF_TYPE_CAPTURE_MPLANE, MEMORY_MMAP, buffers).context("VIDIOC_REQBUFS (destination)")?;
        anyhow::ensure!(n >= buffers, "converter has {n} destination buffers, not {buffers}");
        let mut targets = Vec::new();
        for index in 0..buffers {
            let mut planes = Vec::new();
            for plane in 0..np {
                let mut e: ExportBuffer = zeroed();
                e.type_ = BUF_TYPE_CAPTURE_MPLANE;
                e.index = index;
                e.plane = plane as u32;
                e.flags = (libc::O_CLOEXEC | libc::O_RDWR) as u32;
                xioctl(fd, VIDIOC_EXPBUF, &mut e).context("VIDIOC_EXPBUF")?;
                // SAFETY: VIDIOC_EXPBUF returned a new descriptor.
                let buf = unsafe { OwnedFd::from_raw_fd(e.fd) };
                let len = unsafe { libc::lseek(buf.as_raw_fd(), 0, libc::SEEK_END) };
                anyhow::ensure!(len > 0, "size of an exported buffer unknown");
                planes.push((buf, len as u32));
            }
            targets.push(planes);
        }
        for t in [BUF_TYPE_OUTPUT_MPLANE, BUF_TYPE_CAPTURE_MPLANE] {
            stream(fd, t, true).context("VIDIOC_STREAMON")?;
        }
        log::info!(
            "V4L2 converter {card} ({}): {w}x{h} XR24 pitch {source_pitch} -> {} pitch {}, {colorimetry}",
            path.display(),
            if np == 1 { "NV12" } else { "NV12M" },
            target.pitch[0]
        );
        Ok(Self { file, card, path, source_pitch, source_size, planes: np, targets, slots, uses: 0 })
    }

    fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    pub fn card(&self) -> &str {
        &self.card
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Line pitch and size the source DMA-BUF must have.
    pub fn source_layout(&self) -> (usize, usize) {
        (self.source_pitch, self.source_size as usize)
    }

    pub fn buffers(&self) -> usize {
        self.targets.len()
    }

    /// Destination buffer `index` as DMA-BUF and length per plane.
    pub fn target(&self, index: usize) -> Vec<(RawFd, u32)> {
        self.targets[index].iter().map(|(fd, len)| (fd.as_raw_fd(), *len)).collect()
    }

    /// Converts the frame in `source` into destination buffer `index` and
    /// waits for the result.
    pub fn convert(&mut self, source: Source, index: usize) -> Result<()> {
        let r = self.run(source, index);
        if r.is_err() {
            self.reset();
        }
        r
    }

    /// OUTPUT index for the buffer `id`: the one it had, else the one used
    /// longest ago.
    fn slot(&mut self, id: u64) -> usize {
        self.uses += 1;
        let i = match self.slots.iter().position(|s| s.is_some_and(|(b, _)| b == id)) {
            Some(i) => i,
            None => {
                let i = (0..self.slots.len()).min_by_key(|&i| self.slots[i].map_or(0, |(_, u)| u)).unwrap_or(0);
                if self.slots[i].is_some() {
                    log::debug!("{}: source slot {i} taken over", self.card);
                }
                i
            }
        };
        self.slots[i] = Some((id, self.uses));
        i
    }

    fn run(&mut self, source: Source, index: usize) -> Result<()> {
        let (id, length) = buffer_id(source.fd)?;
        anyhow::ensure!(
            source.offset as u64 + self.source_size as u64 <= length,
            "source buffer of {length} bytes too small for a frame of {} bytes at {}",
            self.source_size,
            source.offset
        );
        let slot = self.slot(id);
        let fd = self.fd();
        let mut p = [zeroed::<Plane>(); 2];
        for (k, pl) in p.iter_mut().enumerate().take(self.planes) {
            pl.length = self.targets[index][k].1;
        }
        let mut b: Buffer = zeroed();
        b.index = index as u32;
        b.type_ = BUF_TYPE_CAPTURE_MPLANE;
        b.memory = MEMORY_MMAP;
        b.m = p.as_mut_ptr() as u64;
        b.length = self.planes as u32;
        xioctl(fd, VIDIOC_QBUF, &mut b).context("queueing a destination buffer")?;

        let mut p = [zeroed::<Plane>(); 1];
        p[0].bytesused = source.offset + self.source_size;
        p[0].data_offset = source.offset;
        p[0].length = length as u32;
        p[0].m = source.fd as u32 as u64;
        let mut b: Buffer = zeroed();
        b.index = slot as u32;
        b.type_ = BUF_TYPE_OUTPUT_MPLANE;
        b.memory = MEMORY_DMABUF;
        b.m = p.as_mut_ptr() as u64;
        b.length = 1;
        b.flags = BUF_FLAG_TIMESTAMP_COPY;
        b.field = FIELD_NONE;
        xioctl(fd, VIDIOC_QBUF, &mut b).context("queueing the source frame")?;

        let deadline = Instant::now() + Duration::from_secs(1);
        let (mut source_done, mut target_done, mut error) = (false, false, false);
        loop {
            if !source_done {
                if let Some((_, _, flags)) = dequeue_buffer(fd, BUF_TYPE_OUTPUT_MPLANE, MEMORY_DMABUF, 1)? {
                    source_done = true;
                    error |= flags & BUF_FLAG_ERROR != 0;
                }
            }
            if !target_done {
                if let Some((_, _, flags)) = dequeue_buffer(fd, BUF_TYPE_CAPTURE_MPLANE, MEMORY_MMAP, self.planes)? {
                    target_done = true;
                    error |= flags & BUF_FLAG_ERROR != 0;
                }
            }
            if source_done && target_done {
                break;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                bail!("{}: no frame within 1 s", self.card);
            }
            poll(fd, libc::POLLIN | libc::POLLOUT, left)?;
        }
        if error {
            bail!("{}: frame with error flag", self.card);
        }
        Ok(())
    }

    /// Returns all queued buffers after a failed frame.
    fn reset(&mut self) {
        self.slots.iter_mut().for_each(|s| *s = None);
        for t in [BUF_TYPE_OUTPUT_MPLANE, BUF_TYPE_CAPTURE_MPLANE] {
            let _ = stream(self.fd(), t, false);
            let _ = stream(self.fd(), t, true);
        }
    }
}

impl Drop for V4l2Converter {
    fn drop(&mut self) {
        for t in [BUF_TYPE_OUTPUT_MPLANE, BUF_TYPE_CAPTURE_MPLANE] {
            let _ = stream(self.fd(), t, false);
        }
        self.targets.clear();
        let _ = request(self.fd(), BUF_TYPE_OUTPUT_MPLANE, MEMORY_DMABUF, 0);
        let _ = request(self.fd(), BUF_TYPE_CAPTURE_MPLANE, MEMORY_MMAP, 0);
    }
}
