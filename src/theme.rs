//! 테마: 공용 크레이트 worker-ui 의 색·글자 크기·위젯 모양에 RouteWorker 의 강조색을 준다.
//!
//! - 강조색은 SockWorker 파랑이다 (소유자 결정 O-3, SockWorker `infra/theme.rs` 의 `SOCK_ACCENT` 와 같은 값).
//!   고른 것·켠 것·선택한 것·기본 버튼에만 쓴다 (RULES COL-1).
//! - 상태색(초록·노랑·빨강·회색), 경고·오류 글자색, 입력 칸 테두리는 시리즈 공통 값이다(`worker_ui::theme`).
//!   RouteWorker 에 따로 두던 상태색 상수는 없앴다.
//! - 테마 설정은 없다: 시스템 설정을 따른다 (`ThemePreference::System`).

use eframe::egui::{self, Color32, ThemePreference};
use worker_ui::theme::{Accent, ThemeColor};

/// RouteWorker 의 강조색 (두 테마). `soft` 는 선택 행·안내 띠의 옅은 바탕이다.
pub const ROUTE_ACCENT: Accent = Accent {
    fill: ThemeColor::new(
        Color32::from_rgb(0xDB, 0xEA, 0xFE),
        Color32::from_rgb(0x1E, 0x3A, 0x8A),
    ),
    text: ThemeColor::new(
        Color32::from_rgb(0x1D, 0x4E, 0xD8),
        Color32::from_rgb(0x93, 0xC5, 0xFD),
    ),
    hover: ThemeColor::new(
        Color32::from_rgb(0xBF, 0xDB, 0xFE),
        Color32::from_rgb(0x1E, 0x40, 0xAF),
    ),
    soft: ThemeColor::new(
        Color32::from_rgb(0xEF, 0xF6, 0xFF),
        Color32::from_rgb(0x17, 0x25, 0x54),
    ),
};

/// 시스템 테마를 따르고, 두 테마에 RouteWorker 강조색과 시리즈의 글자 크기·위젯 모양을 준다.
pub fn apply(ctx: &egui::Context) {
    worker_ui::theme::apply(ctx, ThemePreference::System, ROUTE_ACCENT);
}

#[cfg(test)]
mod tests {
    use super::*;
    use worker_ui::test_support::{accent_hue_distance, contrast_ratio};
    use worker_ui::theme::palette;

    /// SockWorker 0.1.1 의 강조색 값 그대로다 (O-3).
    #[test]
    fn the_accent_is_sockworkers_blue() {
        let hex = |c: Color32| format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b());
        let a = ROUTE_ACCENT;
        assert_eq!(
            [a.fill, a.text, a.hover, a.soft].map(|c| (hex(c.light), hex(c.dark))),
            [
                ("#DBEAFE".into(), "#1E3A8A".into()),
                ("#1D4ED8".into(), "#93C5FD".into()),
                ("#BFDBFE".into(), "#1E40AF".into()),
                ("#EFF6FF".into(), "#172554".into()),
            ]
        );
    }

    #[test]
    fn apply_sets_the_accent_for_both_themes() {
        let ctx = egui::Context::default();
        apply(&ctx);
        assert_eq!(ctx.options(|o| o.theme_preference), ThemePreference::System);
        for (theme, fill) in [
            (egui::Theme::Light, ROUTE_ACCENT.fill.light),
            (egui::Theme::Dark, ROUTE_ACCENT.fill.dark),
        ] {
            let v = ctx.style_of(theme).visuals.clone();
            assert_eq!(v.selection.bg_fill, fill, "{theme:?}");
            assert_eq!(
                palette(&v, worker_ui::theme::accent(&ctx)).accent_soft.a(),
                255
            );
        }
    }

    /// 강조색은 상태 초록과 색상각이 떨어져 있다 (COL-1). SockWorker 와 같은 값이라 같은 거리다.
    #[test]
    fn the_accent_hue_is_apart_from_state_green() {
        let d = accent_hue_distance(&ROUTE_ACCENT).expect("not a grey");
        assert!((d - 72.2).abs() < 0.1, "{d}");
    }

    /// 선택 행 왼쪽 막대(강조 글자색)는 옅은 바탕과 3:1 이상이다 (COL-2, U-1). 두 테마 모두.
    #[test]
    fn the_selected_row_bar_stands_out() {
        for dark in [false, true] {
            let bar = ROUTE_ACCENT.text.get(dark);
            let bg = ROUTE_ACCENT.soft.get(dark);
            let ratio = contrast_ratio(bar, bg);
            assert!(ratio >= 3.0, "dark {dark}: {ratio:.2}");
        }
    }
}
