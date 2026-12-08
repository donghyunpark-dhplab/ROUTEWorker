// 릴리스 빌드에서는 콘솔 창을 띄우지 않는다 (Windows).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod i18n;
mod icons;
mod model;
mod platform;
mod selection;
mod settings;
mod text;
mod theme;

use eframe::egui;

/// Linux(Wayland/X11)의 앱 id. `.desktop` 파일 이름과 같아야 창에 아이콘이 붙는다.
#[cfg(target_os = "linux")]
const APP_ID: &str = "com.dhplab.routeworker";

fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default().with_title(app::APP_TITLE);
    #[cfg(target_os = "linux")]
    let viewport = viewport.with_app_id(APP_ID);
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_icon(
                eframe::icon_data::from_png_bytes(app::APP_ICON_PNG)
                    .expect("the embedded icon PNG is valid"),
            )
            .with_inner_size([1080.0, 640.0])
            .with_min_inner_size([760.0, 420.0]),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        app::APP_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
