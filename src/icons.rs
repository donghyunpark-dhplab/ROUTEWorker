//! 아이콘: lucide 아이콘 글꼴의 부분 집합 (`assets/lucide-subset.ttf`).
//!
//! 기호(이모지/유니코드)는 PC에 설치된 글꼴에 따라 모양이 달라져서 쓰지 않는다. 아이콘은 모두 lucide
//! 한 세트이고, 글꼴 자체의 선 굵기(2)를 쓴다. 아이콘은 글자 색을 따르며(상태 표시만 `COLOR_*`),
//! 강조색은 선택된 항목에만 쓴다.
//!
//! 글꼴과 `lucide.gen.rs`는 `tools/gen-icon-font.mjs`가 만든다 (lucide-static 1.82.0, 라이선스는
//! `assets/LICENSE-lucide.txt`). 아이콘을 늘리려면 그 스크립트의 `ICONS`에 추가해 다시 만든다.
//!
//! 크기는 역할마다 하나다. 아이콘만 있는 버튼 13 또는 15 (지금은 없음), 글자 옆 아이콘
//! [`TEXT_SIZE`], 빈 화면 28 (지금은 없음). 아이콘만 있는 버튼에는 반드시 툴팁을 붙인다.

use eframe::egui::{
    self, Align, Color32, FontData, FontFamily, FontId, RichText, TextFormat, TextStyle, Ui,
    text::LayoutJob,
};

#[path = "lucide.gen.rs"]
#[rustfmt::skip]
// 생성된 표에는 지금 UI가 쓰지 않는 보조 함수(`ALL`, `lucide_name`)도 있다.
#[allow(dead_code)]
mod lucide;

pub use lucide::Icon;

/// 아이콘 글꼴의 `FontFamily::Name`.
const FAMILY: &str = "lucide";

/// 글자 옆에 놓는 아이콘 크기 (13 또는 14 중 14).
pub const TEXT_SIZE: f32 = 14.0;

static FONT: &[u8] = include_bytes!("../assets/lucide-subset.ttf");

/// 아이콘 글꼴을 등록한다. 기존 글꼴(한글은 eframe의 시스템 글꼴 대체)은 그대로 두고 아이콘
/// 패밀리만 더한다. 글꼴에 힌트 정보가 없고 24칸 격자 윤곽이 휘면 안 되므로 힌팅과 서브픽셀
/// 위치는 끈다.
pub fn install(ctx: &egui::Context) {
    let tweak = egui::FontTweak {
        hinting: Some(false),
        subpixel_binning: Some(false),
        ..Default::default()
    };
    ctx.add_font(egui::FontInsert::new(
        FAMILY,
        FontData::from_static(FONT).tweak(tweak),
        vec![egui::epaint::text::InsertFontFamily {
            family: FontFamily::Name(FAMILY.into()),
            priority: egui::epaint::text::FontPriority::Highest,
        }],
    ));
}

fn font_id(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY.into()))
}

/// 버튼/라벨의 첫 요소로 쓰는 아이콘 (`Button::new((icons::rich(..), "글자"))`). 색을 정하지
/// 않으므로 버튼의 글자 색(비활성이면 흐리게)을 따른다.
pub fn rich(icon: Icon) -> RichText {
    RichText::new(icon.char().to_string()).font(font_id(TEXT_SIZE))
}

/// 아이콘 + 글자 라벨. 색은 `color` 하나로 아이콘과 글자에 같이 적용한다 (상태 색용).
/// 글자가 길면 줄바꿈된다.
pub fn label(ui: &mut Ui, icon: Icon, color: Color32, text: impl AsRef<str>) -> egui::Response {
    let format = |font_id| TextFormat {
        font_id,
        color,
        valign: Align::Center,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.append(&icon.char().to_string(), 0.0, format(font_id(TEXT_SIZE)));
    job.append(
        text.as_ref(),
        4.0,
        format(TextStyle::Body.resolve(ui.style())),
    );
    ui.label(job)
}
