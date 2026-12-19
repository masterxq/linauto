//! Times colour conversion and software encoding of a moving picture.
use std::time::Instant;

use linauto_encode::{EncoderSettings, Nv12Frame};

fn main() {
    for (width, height) in [(800u32, 480u32), (1280, 720)] {
        let s = EncoderSettings { width, height, fps: 30, bitrate: width * height * 30 / 8 };
        let mut enc = linauto_encode::create("software", &s).expect("encoder");
        let (w, h) = (width as usize, height as usize);
        let mut rgb = vec![0u8; w * h * 4];
        let (mut y, mut uv) = (vec![0u8; w * h], vec![0u8; w * h / 2]);
        const N: usize = 90;
        let (mut conv, mut code, mut worst) = (0.0f64, 0.0f64, 0.0f64);
        for n in 0..N {
            for (i, p) in rgb.chunks_exact_mut(4).enumerate() {
                let v = (((i % w + n * 4) / 40) as u8).wrapping_mul(37);
                p.copy_from_slice(&[v, v ^ 0x5a, v.wrapping_add(60), 0]);
            }
            let t = Instant::now();
            linauto_encode::xrgb_to_nv12(&rgb, w * 4, width, height, &mut y, w, &mut uv, w, enc.colorimetry());
            let c = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            let f = Nv12Frame { width, height, y: &y, y_stride: w, uv: &uv, uv_stride: w };
            enc.encode(&f, n == 0).expect("encode");
            let e = t.elapsed().as_secs_f64() * 1e3;
            conv += c;
            code += e;
            worst = worst.max(c + e);
        }
        let n = N as f64;
        println!(
            "{width}x{height}: convert {:.1} ms, encode {:.1} ms, worst {worst:.1} ms, possible {:.0}/s",
            conv / n, code / n, 1000.0 * n / (conv + code)
        );
    }
}
