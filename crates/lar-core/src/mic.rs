//! Chấm điểm chọn mic. Hàm thuần, không gọi API âm thanh.
//!
//! score = 40*U + 50*R + 10*T
//! U: tần suất dùng, giảm một nửa sau mỗi 7 ngày, chia cho giá trị lớn nhất.
//! R: thứ tự kết nối trong các thiết bị rời: mới nhất 1, tiếp theo 0.5, 0.25...
//! T: chất lượng theo loại kết nối.

pub const HALF_LIFE_DAYS: f64 = 7.0;
/// Thiết bị đang dùng chỉ bị thay khi thiết bị khác hơn nhiều hơn mức này.
pub const HYSTERESIS: f64 = 5.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Usb,
    Wired,
    Builtin,
    Bluetooth,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Mic {
    /// Khóa ổn định, ví dụ node.name.
    pub id: String,
    pub kind: Kind,
    /// Audio/Source thật, không phải monitor, route không báo "not available".
    pub usable: bool,
    /// Lần thu gần nhất chỉ có mẫu 0.
    pub silent: bool,
    /// Người dùng ghim trong cài đặt.
    pub pinned: bool,
    /// Tuổi (ngày) của từng phiên đã dùng.
    pub used_days_ago: Vec<f64>,
    /// Thời điểm kết nối; số lớn là mới hơn. None với thiết bị gắn sẵn.
    pub connected_at: Option<u64>,
}

fn usage(m: &Mic) -> f64 {
    m.used_days_ago.iter().map(|d| 0.5f64.powf(d / HALF_LIFE_DAYS)).sum()
}

fn transport(k: Kind) -> f64 {
    match k {
        Kind::Usb | Kind::Wired => 1.0,
        Kind::Builtin => 0.6,
        Kind::Unknown => 0.4,
        Kind::Bluetooth => 0.3,
    }
}

/// Điểm của mọi thiết bị dùng được.
pub fn scores(mics: &[Mic]) -> Vec<(String, f64)> {
    // Mic câm chỉ bị bỏ khi còn mic khác: thà thử lại còn hơn báo không có mic.
    let all_silent = mics.iter().filter(|m| m.usable).all(|m| m.silent);
    let ok: Vec<&Mic> = mics.iter().filter(|m| m.usable && (all_silent || !m.silent)).collect();
    let max_u = ok.iter().map(|m| usage(m)).fold(0.0, f64::max);
    ok.iter()
        .map(|m| {
            let u = if max_u > 0.0 { usage(m) / max_u } else { 0.0 };
            let r = m.connected_at.map_or(0.0, |t| {
                let newer = ok.iter().filter(|o| o.connected_at.is_some_and(|x| x > t)).count();
                0.5f64.powi(newer as i32)
            });
            (m.id.clone(), 40.0 * u + 50.0 * r + 10.0 * transport(m.kind))
        })
        .collect()
}

/// `current` là mic đang chọn, None nếu chưa có.
pub fn choose(mics: &[Mic], current: Option<&str>) -> Option<String> {
    if let Some(p) = mics.iter().find(|m| m.pinned && m.usable) {
        return Some(p.id.clone());
    }
    let s = scores(mics);
    let best = s.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    match s.iter().find(|(id, _)| Some(id.as_str()) == current) {
        Some(cur) if best.1 - cur.1 <= HYSTERESIS => Some(cur.0.clone()),
        _ => Some(best.0.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mic(id: &str, kind: Kind, uses: usize, at: Option<u64>) -> Mic {
        Mic { id: id.into(), kind, usable: true, silent: false, pinned: false, used_days_ago: vec![1.0; uses], connected_at: at }
    }

    #[test]
    fn t01_khong_co_mic() {
        assert_eq!(choose(&[], None).as_deref(), None);
    }

    #[test]
    fn t02_chi_co_mic_gan_san() {
        assert_eq!(choose(&[mic("builtin", Kind::Builtin, 0, None)], None).as_deref(), Some("builtin"));
    }

    #[test]
    fn t03_lan_dau_cam_usb() {
        let m = [mic("builtin", Kind::Builtin, 0, None), mic("usb", Kind::Usb, 0, Some(1))];
        assert_eq!(choose(&m, Some("builtin")).as_deref(), Some("usb"));
    }

    #[test]
    fn t04_quen_mic_gan_san_roi_ket_noi_bluetooth() {
        let m = [mic("builtin", Kind::Builtin, 20, None), mic("bt", Kind::Bluetooth, 0, Some(1))];
        assert_eq!(choose(&m, Some("builtin")).as_deref(), Some("bt"));
    }

    #[test]
    fn t05_quen_usb_roi_ket_noi_bluetooth() {
        let m = [mic("usb", Kind::Usb, 20, Some(1)), mic("bt", Kind::Bluetooth, 0, Some(2))];
        assert_eq!(choose(&m, Some("usb")).as_deref(), Some("usb"));
    }

    #[test]
    fn t06_rut_thiet_bi_dang_dung() {
        let m = [mic("builtin", Kind::Builtin, 0, None)];
        assert_eq!(choose(&m, Some("usb")).as_deref(), Some("builtin"));
    }

    #[test]
    fn t07_ghim_thang_moi_diem() {
        let mut a = mic("builtin", Kind::Builtin, 0, None);
        a.pinned = true;
        let m = [a, mic("usb", Kind::Usb, 20, Some(5))];
        assert_eq!(choose(&m, Some("usb")).as_deref(), Some("builtin"));
    }

    #[test]
    fn t08_thiet_bi_ghim_bi_rut_thi_dung_diem() {
        let mut a = mic("usb", Kind::Usb, 0, Some(1));
        a.pinned = true;
        a.usable = false;
        let m = [a, mic("builtin", Kind::Builtin, 0, None)];
        assert_eq!(choose(&m, None).as_deref(), Some("builtin"));
    }

    #[test]
    fn t09_mic_cam_bi_loai() {
        let mut a = mic("usb", Kind::Usb, 20, Some(2));
        a.silent = true;
        let m = [a, mic("builtin", Kind::Builtin, 0, None)];
        assert_eq!(choose(&m, Some("usb")).as_deref(), Some("builtin"));
    }

    #[test]
    fn t10_thoi_quen_cu_phai_nhat_dan() {
        let mut old = mic("usb", Kind::Usb, 0, Some(1));
        old.used_days_ago = vec![60.0; 20];
        let m = [old, mic("bt", Kind::Bluetooth, 5, Some(2))];
        assert_eq!(choose(&m, None).as_deref(), Some("bt"));
    }

    #[test]
    fn t11_hysteresis_giu_thiet_bi_hien_tai() {
        let m = [mic("a", Kind::Builtin, 10, None), mic("b", Kind::Usb, 10, None)];
        assert_eq!(choose(&m, Some("a")).as_deref(), Some("a"));
        assert_eq!(choose(&m, None).as_deref(), Some("b"));
    }

    #[test]
    fn t12_bluetooth_khong_co_mic_bi_loai() {
        let mut s = mic("soundbar", Kind::Bluetooth, 0, Some(9));
        s.usable = false;
        assert_eq!(choose(&[s], None).as_deref(), None);
    }
}
