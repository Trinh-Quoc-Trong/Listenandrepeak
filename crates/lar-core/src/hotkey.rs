//! Biến sự kiện phím thô thành lệnh thu âm.
//!
//! Mutter có hai hành vi phải xử lý: giữ phím sinh nhiều `Pressed` (autorepeat), và nếu
//! nhả Super/Alt trước phím chính thì không có `Released`. Khi đó autorepeat cũng ngừng, nên
//! việc autorepeat ngừng được xem là đã nhả phím.
use std::time::Duration;

/// Hết khoảng này mà không có `Pressed` mới thì chắc chắn phím đã được nhả.
const REPEAT_GAP: Duration = Duration::from_millis(700);
/// Autorepeat gửi `Pressed` cách nhau khoảng 30 ms. Người không bấm nhanh tới mức này.
const FASTEST_HUMAN: Duration = Duration::from_millis(120);
const DEFAULT_DELAY: Duration = Duration::from_millis(500);

/// Phân biệt `Pressed` do autorepeat với `Pressed` do người bấm.
///
/// Không được dựa vào `Released`, vì nó không đến khi người dùng nhả Ctrl/Alt/Shift trước phím
/// chính. Nếu chỉ lấy một ngưỡng thời gian chung thì các lần bấm dồn đều bị nuốt mất.
struct Repeat {
    last: Option<Duration>,
    repeating: bool,
    /// Trễ trước lần lặp đầu tiên, lấy từ cài đặt bàn phím của hệ thống.
    delay: Duration,
}
impl Default for Repeat {
    fn default() -> Self {
        Repeat { last: None, repeating: false, delay: DEFAULT_DELAY }
    }
}
impl Repeat {
    /// `true` nếu lần này là autorepeat.
    fn pressed(&mut self, now: Duration) -> bool {
        let Some(gap) = self.last.replace(now).map(|l| now.saturating_sub(l)) else {
            self.repeating = false;
            return false;
        };
        let first = !self.repeating && gap.abs_diff(self.delay) <= Duration::from_millis(40);
        self.repeating = first || gap <= FASTEST_HUMAN;
        self.repeating
    }
    fn released(&mut self) {
        self.last = None;
        self.repeating = false;
    }
}
/// Nhả trước mốc này là bấm nhanh: thu tiếp cho đến lần bấm sau.
const TAP: Duration = Duration::from_millis(350);

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Action {
    Start,
    Stop,
}

#[derive(Default)]
pub struct PushToTalk {
    recording: bool,
    held: bool,
    started: Duration,
    last_press: Option<Duration>,
    repeat: Repeat,
    /// Khoảng cách autorepeat đo được trong lần giữ này.
    interval: Option<Duration>,
}

impl PushToTalk {
    pub fn pressed(&mut self, now: Duration) -> Option<Action> {
        let repeat = self.repeat.pressed(now) && self.held;
        // Khoảng đầu tiên là trễ khởi động của autorepeat, không phải chu kỳ, nên có thể rất dài.
        let gap = self.last_press.map(|l| now.saturating_sub(l));
        self.interval = if repeat { gap } else { None };
        self.last_press = Some(now);
        self.held = true;
        if repeat {
            return None;
        }
        self.recording = !self.recording;
        if self.recording {
            self.started = now;
            Some(Action::Start)
        } else {
            Some(Action::Stop)
        }
    }
    pub fn set_delay(&mut self, d: Duration) {
        self.repeat.delay = d;
    }
    pub fn released(&mut self, now: Duration) -> Option<Action> {
        self.held = false;
        self.repeat.released();
        if self.recording && now.saturating_sub(self.started) >= TAP {
            self.recording = false;
            return Some(Action::Stop);
        }
        None
    }
    pub fn held(&self) -> bool {
        self.held && self.recording
    }
    /// Đã có autorepeat, cần gọi `tick` đều.
    fn watching(&self) -> bool {
        self.held && self.recording && self.interval.is_some()
    }
    /// Phát hiện nhả phím khi portal không báo: autorepeat đã có rồi ngừng.
    pub fn tick(&mut self, now: Duration) -> Option<Action> {
        let (Some(i), Some(l)) = (self.interval.filter(|_| self.watching()), self.last_press) else { return None };
        if now.saturating_sub(l) < (i * 4).clamp(Duration::from_millis(250), REPEAT_GAP) {
            return None;
        }
        self.held = false;
        self.recording = false;
        Some(Action::Stop)
    }
    /// Gọi khi việc thu dừng vì lý do khác, ví dụ quá thời gian hoặc mất mic.
    pub fn reset(&mut self) {
        self.recording = false;
    }
}

/// Bỏ autorepeat cho phím bật/tắt.
#[derive(Default)]
pub struct Debounce(Repeat);
impl Debounce {
    pub fn new(delay: Duration) -> Debounce {
        Debounce(Repeat { delay, ..Default::default() })
    }
    pub fn pressed(&mut self, now: Duration) -> bool {
        !self.0.pressed(now)
    }
    pub fn released(&mut self) {
        self.0.released();
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, *};
    fn ms(x: u64) -> Duration {
        Duration::from_millis(x)
    }
    #[test]
    fn giu_de_noi_co_autorepeat() {
        let mut p = PushToTalk::default();
        assert_eq!(p.pressed(ms(0)), Some(Start));
        for t in (500..2000).step_by(33) {
            assert_eq!(p.pressed(ms(t)), None);
        }
        assert_eq!(p.released(ms(2000)), Some(Stop));
        assert_eq!(p.pressed(ms(2100)), Some(Start));
    }
    #[test]
    fn bam_nhanh_thi_bat_tat() {
        let mut p = PushToTalk::default();
        assert_eq!(p.pressed(ms(0)), Some(Start));
        assert_eq!(p.released(ms(80)), None);
        assert_eq!(p.pressed(ms(3000)), Some(Stop));
        assert_eq!(p.released(ms(3080)), None);
        assert_eq!(p.pressed(ms(3300)), Some(Start));
    }
    #[test]
    fn mat_su_kien_nha_phim_thi_bam_lai_de_dung() {
        let mut p = PushToTalk::default();
        p.pressed(ms(0));
        p.pressed(ms(500));
        p.pressed(ms(533));
        assert_eq!(p.pressed(ms(2500)), Some(Stop));
    }
    #[test]
    fn nha_modifier_truoc_thi_tu_dung() {
        let mut p = PushToTalk::default();
        p.pressed(ms(0));
        assert_eq!(p.tick(ms(400)), None, "chưa có autorepeat thì chưa kết luận");
        for t in (500..2000).step_by(30) {
            p.pressed(ms(t));
            assert_eq!(p.tick(ms(t + 20)), None);
        }
        assert_eq!(p.tick(ms(2300)), Some(Stop));
        assert_eq!(p.tick(ms(2400)), None);
        assert_eq!(p.released(ms(2500)), None);
        assert_eq!(p.pressed(ms(2600)), Some(Start), "bấm lại ngay thì thu câu mới");
    }
    #[test]
    fn het_gio_roi_bam_lai_thi_thu_moi() {
        let mut p = PushToTalk::default();
        p.pressed(ms(0));
        p.released(ms(50));
        p.reset();
        assert_eq!(p.pressed(ms(70_000)), Some(Start));
    }
    #[test]
    fn bam_don_ma_khong_co_su_kien_nha_phim() {
        // Nhả modifier trước: portal không báo nhả. Mỗi lần bấm vẫn phải có tác dụng.
        let mut d = Debounce::default();
        for t in [0, 350, 700, 1000, 1250, 1900, 2300] {
            assert!(d.pressed(ms(t)), "lần bấm ở {t} ms bị nuốt");
        }
        let mut p = PushToTalk::default();
        assert_eq!(p.pressed(ms(0)), Some(Start));
        assert_eq!(p.pressed(ms(400)), Some(Stop));
        assert_eq!(p.pressed(ms(800)), Some(Start));
    }
    #[test]
    fn giu_phim_roi_nha_modifier_truoc_thi_lan_sau_van_nhan() {
        let mut d = Debounce::new(ms(300));
        assert!(d.pressed(ms(0)));
        for t in (300..1000).step_by(30) {
            assert!(!d.pressed(ms(t)), "autorepeat ở {t} ms");
        }
        assert!(d.pressed(ms(1200)));
    }
    #[test]
    fn debounce_cho_tts() {
        let mut d = Debounce::default();
        assert!(d.pressed(ms(0)));
        assert!(!d.pressed(ms(500)));
        assert!(!d.pressed(ms(533)));
        d.released();
        assert!(d.pressed(ms(600)));
    }
}
