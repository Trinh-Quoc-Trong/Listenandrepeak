//! Biến sự kiện phím thô thành lệnh thu âm.
//!
//! Mutter có hai hành vi phải xử lý: giữ phím sinh nhiều `Pressed` (autorepeat), và nếu
//! nhả Super/Alt trước phím chính thì không có `Released`. Khi đó autorepeat cũng ngừng, nên
//! việc autorepeat ngừng được xem là đã nhả phím.
use std::time::Duration;

/// Khoảng cách tối đa giữa hai `Pressed` của cùng một lần giữ (trễ autorepeat đầu tiên là 500 ms).
const REPEAT_GAP: Duration = Duration::from_millis(700);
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
    /// Khoảng cách autorepeat đo được trong lần giữ này.
    interval: Option<Duration>,
}

impl PushToTalk {
    pub fn pressed(&mut self, now: Duration) -> Option<Action> {
        let repeat = self.held && self.last_press.is_some_and(|l| now.saturating_sub(l) < REPEAT_GAP);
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
    pub fn released(&mut self, now: Duration) -> Option<Action> {
        self.held = false;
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
pub struct Debounce(Option<Duration>);
impl Debounce {
    pub fn pressed(&mut self, now: Duration) -> bool {
        let fresh = self.0.is_none_or(|l| now.saturating_sub(l) >= REPEAT_GAP);
        self.0 = Some(now);
        fresh
    }
    pub fn released(&mut self) {
        self.0 = None;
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
    fn debounce_cho_tts() {
        let mut d = Debounce::default();
        assert!(d.pressed(ms(0)));
        assert!(!d.pressed(ms(500)));
        assert!(!d.pressed(ms(533)));
        d.released();
        assert!(d.pressed(ms(600)));
    }
}
