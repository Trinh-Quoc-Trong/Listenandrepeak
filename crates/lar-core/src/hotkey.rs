//! Biến sự kiện phím thô thành lệnh thu âm.
//!
//! Mutter có hai hành vi phải xử lý: giữ phím sinh nhiều `Pressed` (autorepeat), và nếu
//! nhả Super/Alt trước phím chính thì không có `Released`.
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
}

impl PushToTalk {
    pub fn pressed(&mut self, now: Duration) -> Option<Action> {
        let repeat = self.held && self.last_press.is_some_and(|l| now.saturating_sub(l) < REPEAT_GAP);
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
