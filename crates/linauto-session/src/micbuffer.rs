//! Microphone samples between the car, which sends them in pieces at the
//! pace of its connection, and PipeWire, which takes them at a steady one.

use std::collections::VecDeque;

/// Samples that wait beyond those taken when the first one is handed out,
/// and again after they ran out: a piece that comes late then leaves no gap in a word.
const RESERVE_MS: usize = 80;
/// More than this waiting means that the reader is slower than the car.
const LIMIT_MS: usize = 400;

pub struct MicBuffer {
    queue: VecDeque<u8>,
    frame: usize,
    reserve: usize,
    limit: usize,
    flowing: bool,
}

impl MicBuffer {
    /// 16 bit samples.
    pub fn new(rate: u32, channels: u32) -> Self {
        let frame = channels as usize * 2;
        let bytes = |ms: usize| rate as usize * ms / 1000 * frame;
        Self { queue: VecDeque::new(), frame, reserve: bytes(RESERVE_MS), limit: bytes(LIMIT_MS), flowing: false }
    }

    /// A new recording starts: what is left of the last one is not part of it.
    pub fn clear(&mut self) {
        self.queue.clear();
        self.flowing = false;
    }

    pub fn push(&mut self, pcm: Vec<u8>) {
        self.queue.extend(pcm);
        if self.queue.len() > self.limit {
            let excess = (self.queue.len() - self.reserve) / self.frame * self.frame;
            self.queue.drain(..excess);
        }
    }

    /// Fills `out` with samples, or with silence while there are none.
    pub fn pull(&mut self, out: &mut [u8]) {
        if !self.flowing && self.queue.len() >= self.reserve + out.len() {
            self.flowing = true;
        }
        let n = if self.flowing { self.queue.len().min(out.len()) / self.frame * self.frame } else { 0 };
        for (o, b) in out.iter_mut().zip(self.queue.drain(..n)) {
            *o = b;
        }
        out[n..].fill(0);
        if n < out.len() {
            self.flowing = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(from: i16, count: i16) -> Vec<u8> {
        (from..from + count).flat_map(|v| v.to_le_bytes()).collect()
    }

    fn values(d: &[u8]) -> Vec<i16> {
        d.chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
    }

    /// Pieces of 20 ms that come up to 60 ms late leave the samples in one
    /// piece, whatever the reader takes at once.
    #[test]
    fn late_pieces_leave_no_gap() {
        for quantum_ms in [5usize, 21, 43, 64] {
            let mut b = MicBuffer::new(16000, 1);
            let mut got = Vec::new();
            let mut sent = 0;
            for ms in 0..1500usize {
                // Piece k is due at 20k ms; every third one is 60 ms late,
                // and those after it wait for it.
                while sent < 60 && ms >= sent * 20 + if sent % 6 < 3 { 60 - (sent % 6) * 20 } else { 0 } {
                    b.push(samples(1 + sent as i16 * 320, 320));
                    sent += 1;
                }
                if ms % quantum_ms == 0 {
                    let mut out = vec![0; quantum_ms * 32];
                    b.pull(&mut out);
                    got.extend(values(&out));
                }
            }
            let first = got.iter().position(|v| *v != 0).unwrap();
            assert!(first <= (60 + 20 + RESERVE_MS + 2 * quantum_ms) * 16, "{first} samples late at {quantum_ms} ms");
            let want: Vec<i16> = (1..=60 * 320).collect();
            let n = want.len() - quantum_ms * 16;
            assert!(got[first..first + n] == want[..n], "gap at {quantum_ms} ms");
        }
    }

    #[test]
    fn slow_reader_and_restart() {
        let mut b = MicBuffer::new(16000, 1);
        for i in 0..50 {
            b.push(samples(i * 320, 320));
            assert!(b.queue.len() <= b.limit);
        }
        let mut out = vec![1; 640];
        b.pull(&mut out);
        assert_ne!(values(&out)[0], 0);
        b.clear();
        b.pull(&mut out);
        assert!(out.iter().all(|v| *v == 0));
    }
}
