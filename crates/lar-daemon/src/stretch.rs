//! Đổi tốc độ đọc mà giữ cao độ giọng (WSOLA), chạy theo dòng.
const HOP: usize = 720; // 15 ms ở 48 kHz
const SEEK: usize = 480; // tìm chỗ nối trong ±10 ms

pub struct Stretch {
    speed: f64,
    buf: Vec<f32>,
    pos: f64,
    tail: Vec<f32>,
}

impl Stretch {
    pub fn new(speed: f32) -> Stretch {
        Stretch { speed: speed as f64, buf: vec![], pos: 0.0, tail: vec![] }
    }

    /// Đổi tốc độ giữa chừng, không làm đứt tiếng.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed as f64;
    }

    pub fn push(&mut self, x: &[f32], out: &mut Vec<f32>) {
        if (self.speed - 1.0).abs() < 0.01 && self.buf.is_empty() && self.tail.is_empty() {
            out.extend_from_slice(x);
            return;
        }
        self.buf.extend_from_slice(x);
        if self.tail.is_empty() {
            if self.buf.len() < 2 * HOP {
                return;
            }
            out.extend_from_slice(&self.buf[..HOP]);
            self.tail = self.buf[HOP..2 * HOP].to_vec();
            self.pos = HOP as f64 * self.speed;
        }
        while self.pos as usize + SEEK + 2 * HOP <= self.buf.len() {
            let k = self.best(self.pos as usize);
            for i in 0..HOP {
                let w = i as f32 / HOP as f32;
                out.push(self.tail[i] * (1.0 - w) + self.buf[k + i] * w);
            }
            self.tail.copy_from_slice(&self.buf[k + HOP..k + 2 * HOP]);
            self.pos += HOP as f64 * self.speed;
        }
        let used = (self.pos as usize).saturating_sub(SEEK).min(self.buf.len());
        self.buf.drain(..used);
        self.pos -= used as f64;
    }

    pub fn finish(&mut self, out: &mut Vec<f32>) {
        if !self.tail.is_empty() {
            self.push(&[0.0; SEEK + 2 * HOP], out);
        } else {
            out.append(&mut self.buf);
        }
        self.buf.clear();
        self.tail.clear();
        self.pos = 0.0;
    }

    /// Vị trí có dạng sóng giống phần nối tiếp nhất.
    fn best(&self, at: usize) -> usize {
        let score = |k: usize| {
            let (mut dot, mut e) = (0.0f32, 1e-6f32);
            for i in (0..HOP).step_by(3) {
                let b = self.buf[k + i];
                dot += self.tail[i] * b;
                e += b * b;
            }
            dot / e.sqrt()
        };
        let pick = |it: &mut dyn Iterator<Item = usize>| {
            it.map(|k| (k, score(k))).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(at, |x| x.0)
        };
        let (lo, hi) = (at.saturating_sub(SEEK), at + SEEK);
        let c = pick(&mut (lo..=hi).step_by(8));
        pick(&mut (c.saturating_sub(7).max(lo)..=(c + 7).min(hi)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(speed: f32) -> (usize, f32) {
        let x: Vec<f32> = (0..96_000).map(|i| (i as f32 * 200.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).collect();
        let (mut s, mut out) = (Stretch::new(speed), vec![]);
        for c in x.chunks(1000) {
            s.push(c, &mut out);
        }
        s.finish(&mut out);
        let mid = &out[4800..out.len() - 9600];
        let cross = mid.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert!(mid.windows(2).all(|w| (w[1] - w[0]).abs() < 0.03), "không có tiếng lách tách");
        (out.len(), cross as f32 * 48_000.0 / mid.len() as f32)
    }
    #[test]
    fn doi_do_dai_nhung_giu_cao_do() {
        for sp in [0.5, 0.8, 1.25, 1.5, 2.0] {
            let (n, hz) = run(sp);
            let want = 96_000.0 / sp;
            assert!((n as f32 - want).abs() < 4000.0, "{sp}: {n} so với {want}");
            assert!((hz - 200.0).abs() < 3.0, "{sp}: {hz} Hz");
        }
        assert_eq!(run(1.0).0, 96_000);
    }
}
