//! 아이콘과 글꼴: lucide 아이콘 부분 글꼴 둘(공용 크레이트 worker-ui 것과 RouteWorker 것)과 OS 글꼴.
//!
//! 기호(이모지/유니코드)는 PC에 설치된 글꼴에 따라 모양이 달라져서 쓰지 않는다. 아이콘은 모두 lucide
//! 한 세트(lucide-static 1.82.0)이고 글자 색을 따른다. 상태를 알리는 아이콘만 상태색을 쓴다(RULES COL-4).
//!
//! - 크레이트에 있는 아이콘(정렬 화살표, 복사, 성공, 경고 등)은 `worker_ui::icons::Icon` 을 쓴다.
//! - RouteWorker 만 그리는 아이콘은 여기의 [`Icon`] 이다. 글꼴 `assets/lucide-subset.ttf` 와 표
//!   `lucide.gen.rs` 는 `tools/gen-icon-font.mjs` 가 만든다(라이선스 `assets/LICENSE-lucide.txt`).
//!   크레이트에 이미 있는 아이콘은 이 목록에 넣지 않는다.
//! - 두 부분 글꼴은 `worker_ui::fonts::install` 이 같은 아이콘 군(크레이트 것 다음 RouteWorker 것)에 넣는다
//!   ([`install_fonts`]). 그래서 RouteWorker 의 `icons::install`(글꼴 이름 "lucide")은 없앴다.
//! - 크기는 크레이트의 네 단계(`worker_ui::icons::ICON_SMALL` 등)만 쓴다(RULES ICN-1). 아이콘만 있는 버튼에는
//!   툴팁을 단다.

use eframe::egui::{self, Align, Color32, TextFormat, TextStyle, Ui, text::LayoutJob};
use worker_ui::fonts::{FontReport, ICON_FAMILY};
use worker_ui::icons::{ICON_SMALL, ICON_TEXT_GAP, IconGlyph};

#[path = "lucide.gen.rs"]
#[rustfmt::skip]
// 생성된 표에는 지금 UI가 쓰지 않는 보조 함수(`ALL`, `lucide_name`)도 있다.
#[allow(dead_code)]
mod lucide;

pub use lucide::Icon;

/// 크레이트 부품(버튼, 도구 줄, 대화 창)이 RouteWorker 아이콘도 그대로 받게 한다.
impl IconGlyph for Icon {
    fn glyph(self) -> char {
        self.char()
    }
}

/// RouteWorker 만 그리는 아이콘의 lucide 부분 글꼴.
const PRODUCT_ICONS_TTF: &[u8] = include_bytes!("../assets/lucide-subset.ttf");

/// OS 글꼴과 lucide 부분 글꼴 둘을 `ctx` 에 넣는다 (egui 내장 글꼴은 켜지 않는다). 찾지 못한 글꼴은 건너뛰고
/// 돌려준 보고의 `warnings` 에 적힌다.
pub fn install_fonts(ctx: &egui::Context) -> FontReport {
    worker_ui::fonts::install(ctx, Some(PRODUCT_ICONS_TTF))
}

/// 상태를 알리는 아이콘 + 글자 (경고 줄, 폼의 오류). 아이콘(`glyph`, 크레이트나 RouteWorker 아이콘의
/// `IconGlyph::glyph`)은 `icon_color`(상태색, COL-4), 글자는 `text_color`(없으면 보통 글자색)다. 성공은 글자색을
/// 따로 두지 않는다(RULES COL-3 U-45). 글자가 길면 줄을 바꾼다.
pub fn state_label(
    ui: &mut Ui,
    glyph: char,
    icon_color: Color32,
    text_color: Option<Color32>,
    text: &str,
) -> egui::Response {
    let job = state_job(ui, glyph, icon_color, text_color, text);
    ui.label(job)
}

/// 아이콘 글리프 하나를 `ICON_SMALL` 로 (아이콘 군에서만 그린다).
pub fn glyph_text(glyph: char) -> egui::RichText {
    egui::RichText::new(glyph.to_string()).font(icon_font())
}

fn icon_font() -> egui::FontId {
    egui::FontId::new(ICON_SMALL, egui::FontFamily::Name(ICON_FAMILY.into()))
}

/// [`state_label`] 의 글자 (아이콘 `ICON_SMALL`, 사이 `ICON_TEXT_GAP`, 본문 크기).
pub fn state_job(
    ui: &Ui,
    glyph: char,
    icon_color: Color32,
    text_color: Option<Color32>,
    text: &str,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(
        &glyph.to_string(),
        0.0,
        TextFormat {
            font_id: icon_font(),
            color: icon_color,
            valign: Align::Center,
            ..Default::default()
        },
    );
    job.append(
        text,
        ICON_TEXT_GAP,
        TextFormat {
            font_id: TextStyle::Body.resolve(ui.style()),
            color: text_color.unwrap_or_else(|| ui.visuals().text_color()),
            valign: Align::Center,
            ..Default::default()
        },
    );
    job
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use eframe::egui::{FontFamily, FontId};
    use worker_ui::test_support::run_frame;

    /// RouteWorker 만 그리는 아이콘 (lucide 이름).
    const WANTED: [&str; 8] = [
        "check",
        "circle-x",
        "pencil",
        "plus",
        "refresh-cw",
        "search",
        "shield",
        "trash",
    ];

    #[test]
    fn the_icon_set_is_the_design_list() {
        let have: BTreeSet<&str> = Icon::ALL.iter().map(|i| i.lucide_name()).collect();
        let want: BTreeSet<&str> = WANTED.into_iter().collect();
        assert_eq!(have, want);
    }

    /// 크레이트에 있는 아이콘은 RouteWorker 글꼴에 다시 넣지 않는다 (같은 글리프가 두 번 실리지 않게).
    #[test]
    fn no_icon_is_also_in_the_crate() {
        let crate_chars: BTreeSet<char> = worker_ui::icons::Icon::ALL
            .iter()
            .map(|i| i.glyph())
            .collect();
        for icon in Icon::ALL {
            assert!(
                !crate_chars.contains(&icon.char()),
                "{} is in worker-ui's subset",
                icon.lucide_name()
            );
        }
    }

    /// 두 부분 글꼴은 같은 lucide 꾸러미에서 나왔다 (같은 코드포인트는 같은 글리프).
    #[test]
    fn the_icon_font_has_the_lucide_source_of_worker_ui() {
        worker_ui::test_support::assert_same_lucide_source(include_str!("lucide.gen.rs"));
    }

    /// 넣은 글꼴이 생성된 것이다: 표 머리의 바이트 수와 같고 TrueType 이다.
    #[test]
    fn embedded_font_is_the_generated_one() {
        let header = include_str!("lucide.gen.rs");
        let line = header
            .lines()
            .find(|l| l.starts_with("// output-bytes: "))
            .unwrap();
        assert_eq!(
            line,
            format!("// output-bytes: {}", PRODUCT_ICONS_TTF.len())
        );
        assert_eq!(&PRODUCT_ICONS_TTF[..4], &[0, 1, 0, 0], "TrueType");
    }

    /// 진짜 egui: RouteWorker 아이콘과 크레이트 아이콘이 아이콘 군과 두 글자 군에서 모두 그려진다.
    #[test]
    fn icons_resolve_in_every_family() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let mut checked = 0;
        let _ = run_frame(&ctx, |ui| {
            for family in [
                FontFamily::Name(ICON_FAMILY.into()),
                FontFamily::Proportional,
                FontFamily::Monospace,
            ] {
                let id = FontId::new(ICON_SMALL, family.clone());
                let chars = Icon::ALL.iter().map(|i| (i.lucide_name(), i.char())).chain(
                    worker_ui::icons::Icon::ALL
                        .iter()
                        .map(|i| ("worker-ui", i.glyph())),
                );
                for (name, c) in chars {
                    let ok = ui.ctx().fonts_mut(|f| f.has_glyph(&id, c));
                    assert!(ok, "{name} {c:?} missing in {family}");
                    checked += 1;
                }
            }
        });
        assert!(checked > 3 * Icon::ALL.len());
    }
}
