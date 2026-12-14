//! egui 기반 UI. 부품·테마·글꼴은 Worker 시리즈 공용 크레이트 worker-ui 0.4.0 을 거친다 (RULES GEN-1):
//! 도구 줄(`toolbar`), 버튼·세그먼트·토글·안내 띠·폼 격자(`widgets`, `toggle_button`), 대화 창(`dialog`),
//! 상태 줄(`status_bar`), 표 머리·열 폭·선택 행(`table`), 끊지 않는 값(`value`).

use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Rect, RichText, TextStyle};
use egui_extras::{Column as BuilderColumn, TableBuilder};
use worker_ui::dialog::{Answer, Dialog, DialogButtons};
use worker_ui::icons::{ICON_SMALL, Icon as UiIcon, icon_label, icon_text};
use worker_ui::status_bar::{StatusRight, status_bar, status_line};
use worker_ui::table::{
    BuilderColumns, Column, ColumnHeadings, RowSelection, SortOrder, shown_value_width, value_width,
};
use worker_ui::theme::palette_of;
use worker_ui::toggle_button::{ToggleButton, toggle_button};
use worker_ui::toolbar::{Block, toolbar};
use worker_ui::value::unbroken_value;
use worker_ui::widgets::{
    self, Choice, FactsGrid, FormGrid, NoticeKind, notice_band, primary_button, segmented,
    term_label, text_input,
};

use crate::i18n::{self, Lang, t, tf, tn};
use crate::icons::{self, Icon};
use crate::model::{self, Interface, PersistentRoute, Route, RouteKey, RouteKind, RouteSpec};
use crate::platform::{
    self, CommandStyle, EditMode, Error, PersistentEntry, PersistentGroup, PersistentMode,
    PersistentState, PlatformCaps, RouteNotes,
};
use crate::selection::Selection;
use crate::settings::{self, LangSetting, Settings};
use crate::text;
use crate::theme;

pub const APP_TITLE: &str = text::APP_NAME;
/// 창 아이콘과 "정보" 대화 상자에 쓰는 앱 아이콘 (256px).
pub const APP_ICON_PNG: &[u8] = include_bytes!("../assets/routeworker-icon-256.png");
/// "정보" 대화 상자의 회사 로고 (밝은 배경용 가로형). 색·비율을 바꾸지 말 것 (브랜드 규칙).
const COMPANY_LOGO_PNG: &[u8] = include_bytes!("../assets/dhplab-logo-horizontal-640.png");
/// 어두운 배경용 가로형 로고 (브랜드 폴더의 on-dark 2000px 를 밝은 쪽과 같은 방법으로 640 으로 줄임).
const COMPANY_LOGO_ON_DARK_PNG: &[u8] =
    include_bytes!("../assets/dhplab-logo-horizontal-on-dark-640.png");

/// 테마에 맞는 회사 로고: 어두운 테마는 어두운 배경용 (BRAND). 다시 칠하지 않고 정해진 파일만 고른다.
fn company_logo_png(dark_mode: bool) -> &'static [u8] {
    if dark_mode {
        COMPANY_LOGO_ON_DARK_PNG
    } else {
        COMPANY_LOGO_PNG
    }
}
const WEBSITE_URL: &str = "https://dhplab.com";
const REPO_URL: &str = "https://github.com/donghyunpark-dhplab/ROUTEWorker";
/// 배포물에 함께 넣는 서드파티 라이선스 고지. 저장소 루트의 일반 텍스트 파일로,
/// `tools/gen-third-party-notices.mjs` 가 만든다 (SockWorker 와 같은 이름·방식).
/// Windows zip 은 exe 옆에, Linux .deb 는 `/usr/share/doc/routeworker` 에 넣는다.
const NOTICES_FILE: &str = "THIRD-PARTY-NOTICES.txt";

const AUTO_REFRESH_INTERVAL: Duration = Duration::from_secs(3);
/// 자동 새로 고침 때 NetworkManager 상태를 다시 읽는 간격 (Linux). 수동 새로 고침과 변경 뒤에는 바로 읽는다.
const NM_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
/// 작업이 이보다 오래 걸리면 인증 창을 기다리는 것으로 본다 (도우미·NM 쓰기 자체는 1초 안에 끝난다).
const AUTH_WAIT_AFTER: Duration = Duration::from_secs(1);
const ROW_HEIGHT: f32 = worker_ui::table::ROW_HEIGHT;
/// 행마다 [삭제] 버튼이 있는 영구 표의 행 높이: 이웃 행 버튼 사이를 6 띄운다 (`ROW_BUTTON_HEIGHT` + 6).
const BUTTON_ROW_HEIGHT: f32 = 32.0;
/// 영구 표 행 안의 [삭제] 버튼 높이.
const ROW_BUTTON_HEIGHT: f32 = 26.0;

/// 대화 창 내용의 폭 (창마다 하나, 내용·언어에 따라 바뀌지 않는다, RULES WIN-2).
const FORM_W: f32 = 460.0;
const CONFIRM_W: f32 = 520.0;
const ABOUT_W: f32 = 400.0;
const SETTINGS_W: f32 = worker_ui::card::MIN_CONTENT_WIDTH;
/// 버튼 줄이 있는 대화 창의 묶음 사이 간격: 크레이트 `Dialog` 가 버튼 줄 위에 두는 8 과 같은 값
/// (한 창 안에서는 한 값, RULES SPC-4 U-4. 묶음 안은 egui `item_spacing.y` 3).
const DIALOG_GROUP_GAP: f32 = 8.0;
/// 정보 창의 묶음 사이 간격. 회사 로고 위아래 여백은 마크 높이의 1/4 이상이다 (브랜드 규칙).
const ABOUT_GROUP_GAP: f32 = 14.0;
/// 영구 탭의 프로필 묶음 사이 간격.
const PROFILE_GROUP_GAP: f32 = 12.0;
/// 검색 칸의 폭.
const SEARCH_W: f32 = 220.0;

/// 목적지·게이트웨이 열은 값 범위가 정해진 열이다 (U-27): 목적지는 IPv6 전체 주소에 접두사를 붙인 최대 43자
/// (`xxxx:…:xxxx/128`), 게이트웨이는 IPv6 최대 39자다. 처음 폭은 보이는 행의 값으로 정하되 이 글자 수의 고정폭
/// 폭('0' 폭 × 글자 수)을 넘지 않는다. 값이 이 범위를 넘는 일이 없어 "…" 로 줄이지 않는다.
const DEST_MAX_CHARS: usize = 43;
const GATEWAY_MAX_CHARS: usize = 39;
/// 값에 끝이 없는 열(인터페이스 이름, Linux 유형, NM 테이블·속성)의 위 끝 (RULES LOG-2, SPC-1, FRM-7 U-31):
/// 처음 폭은 보이는 행의 값으로 정하되 이보다 넓히지 않고, 넘는 값은 "…" 로 줄이고 툴팁으로 다 보인다.
/// 인터페이스 이름, Linux 유형, NM 테이블·속성 열의 위 끝 (0.3.0 의 처음 폭).
const INTERFACE_UPPER: f32 = 200.0;
const LINUX_TYPE_UPPER: f32 = 200.0;
const NM_ATTRS_UPPER: f32 = 160.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Active,
    Persistent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FamilyFilter {
    All,
    V4,
    V6,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Dest,
    Gateway,
    Interface,
    Metric,
    Kind,
    Persistent,
}

/// 추가/편집 대화 상자의 입력 상태.
struct RouteForm {
    /// 편집 중인 원본 라우트. `None`이면 새 라우트 추가.
    editing: Option<Route>,
    dest: String,
    mask: String,
    gateway: String,
    /// `None`이면 게이트웨이 기준으로 자동 선택.
    if_index: Option<u32>,
    metric: u32,
    /// 메트릭 입력 칸의 글자 (칸은 입력 칸 모양이다). 숫자로 읽히면 `metric` 이 따라간다.
    metric_text: String,
    persistent: bool,
    error: Option<Error>,
}

impl RouteForm {
    fn new() -> Self {
        Self {
            editing: None,
            dest: String::new(),
            mask: String::new(),
            gateway: String::new(),
            if_index: None,
            metric: 1,
            metric_text: "1".to_owned(),
            persistent: false,
            error: None,
        }
    }

    fn from_route(route: &Route, persistent: bool) -> Self {
        Self {
            editing: Some(route.clone()),
            dest: route.dest.to_string(),
            mask: match route.dest {
                IpAddr::V4(_) => route.mask_text(),
                IpAddr::V6(_) => route.prefix_len.to_string(),
            },
            gateway: if route.is_on_link() {
                String::new()
            } else {
                route.next_hop.to_string()
            },
            if_index: Some(route.if_index),
            metric: route.metric,
            metric_text: route.metric.to_string(),
            persistent,
            error: None,
        }
    }

    /// 입력을 검증해 라우트 사양으로 바꾼다.
    fn build(&self, interfaces: &[Interface], mode: PersistentMode) -> Result<RouteSpec, String> {
        let (dest, prefix_len) = model::parse_destination(&self.dest, &self.mask)?;
        let gateway = model::parse_gateway(&self.gateway, dest)?;
        let if_index = match (self.if_index, gateway) {
            (Some(index), _) => index,
            (None, Some(gw)) => model::pick_interface(gw, interfaces).ok_or_else(|| {
                tf(
                    "form.err_no_interface_for_gateway",
                    &[("gateway", &gw.to_string())],
                )
            })?,
            (None, None) => {
                return Err(t("form.err_on_link_needs_interface").to_owned());
            }
        };
        // 레지스트리 저장소(Windows)는 IPv4 + 게이트웨이만 담는다. NM 프로필(Linux)은 IPv6·on-link 도 담는다.
        if mode == PersistentMode::Registry
            && self.persistent
            && !(dest.is_ipv4() && gateway.is_some())
        {
            return Err(t("form.err_persistent_ipv4_gateway").to_owned());
        }
        Ok(RouteSpec {
            dest,
            prefix_len,
            gateway,
            if_index,
            metric: self.metric,
        })
    }
}

enum Confirm {
    DeleteRoutes(Vec<Route>),
    DeletePersistent(PersistentRoute),
    /// NM 프로필의 항목 삭제 (Linux 영구 탭).
    ProfileEntry(PersistentEntry),
}

/// 작업 스레드(또는 Windows 에서는 화면 스레드)에서 할 변경. 성공하면 상태 표시줄 문구를 돌려준다.
/// 문구는 작업을 돌릴 때의 화면 언어다.
type Job = Box<dyn FnOnce() -> Result<String, Error> + Send + 'static>;

/// 작업 스레드에서 도는 변경 (Linux, `caps.background_writes`).
struct Busy {
    started: Instant,
    rx: mpsc::Receiver<Result<String, Error>>,
    /// 추가/편집 폼에서 시작했는지 (폼이 아직 열려 있으면 오류를 폼에 보인다).
    form: bool,
}

/// 테이블 행에서 발생한 동작 (그리는 도중에는 `self`를 바꿀 수 없어 모아 둔다).
enum RowAction {
    Click {
        key: RouteKey,
        ctrl: bool,
        shift: bool,
    },
    ContextClick(RouteKey),
    Edit(Route),
    DeleteSelected,
    CopySelected,
}

pub struct App {
    /// 화면이 OS 에 따라 숨기거나 바꿀 것.
    caps: PlatformCaps,
    elevated: bool,
    routes: Vec<Route>,
    /// `routes` 와 같은 순서의 OS 별 행 정보 (Windows: 모두 비어 있음).
    notes: Vec<RouteNotes>,
    interfaces: Vec<Interface>,
    /// 레지스트리 방식(Windows) 영구 라우트.
    persistent: Vec<PersistentRoute>,
    /// 프로필 방식(Linux NM) 영구 라우트: 마지막으로 읽은 상태와 그 묶음.
    pstate: PersistentState,
    groups: Vec<PersistentGroup>,
    /// NM 상태를 한 번이라도 읽었는지 (그 전에는 영구 탭에 "읽는 중" 을 보인다).
    pstate_loaded: bool,
    pstate_error: Option<String>,
    /// 작업 스레드에서 읽는 중인 NM 상태.
    pstate_rx: Option<mpsc::Receiver<Result<PersistentState, Error>>>,
    pstate_requested: Option<Instant>,
    /// 읽는 도중에 다시 읽기를 요청받았다 (변경 직후 등).
    pstate_again: bool,
    /// 작업 스레드에서 도는 변경. 있는 동안 다른 변경 동작은 끈다.
    busy: Option<Busy>,
    /// 작업 스레드가 끝났을 때 화면을 다시 그리게 한다.
    ctx: egui::Context,
    last_refresh: Instant,
    auto_refresh: bool,

    tab: Tab,
    family: FamilyFilter,
    search: String,
    /// 연결이 끊긴 인터페이스의 라우트도 보여 줄지 (`route print`는 숨긴다).
    show_disconnected: bool,
    /// main 이 아닌 테이블의 라우트도 보여 줄지 (`caps.route_filters`, Linux).
    all_tables: bool,
    /// IPv6 `fe80::/64` 라우트를 숨길지 (`caps.route_filters`, Linux).
    hide_link_local: bool,
    sort: SortColumn,
    sort_ascending: bool,
    selected: Selection<RouteKey>,

    form: Option<RouteForm>,
    confirm: Option<Confirm>,
    /// 기본 경로 삭제 확인 창의 처음 초점을 [취소]에 둔 뒤인지 (창이 닫히면 지운다).
    confirm_focus_done: bool,
    about_open: bool,
    /// "정보" 대화 상자를 처음 열 때 만든다: (앱 아이콘, 회사 로고).
    /// (앱 아이콘, 밝은 배경용 로고, 어두운 배경용 로고)
    about_textures: Option<(
        egui::TextureHandle,
        egui::TextureHandle,
        egui::TextureHandle,
    )>,
    /// 설정 창 (화면 언어).
    settings_open: bool,
    settings: Settings,
    /// 상태 표시줄: 성공 문구, 또는 실패(종류로 색을 고른다).
    status: Option<Result<String, Error>>,
}

/// IPv6 링크 로컬 연결 라우트 `fe80::/64` (Linux 기본 숨김).
fn is_fe80_64(r: &Route) -> bool {
    r.prefix_len == 64 && r.dest == IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0))
}

/// 레지스트리 항목 가운데 이 라우트와 대상/마스크/게이트웨이가 같은 첫 항목 (IPv4 + 게이트웨이만).
fn registry_entry<'a>(list: &'a [PersistentRoute], r: &Route) -> Option<&'a PersistentRoute> {
    let (IpAddr::V4(dest), IpAddr::V4(gw)) = (r.dest, r.next_hop) else {
        return None;
    };
    let mask = model::prefix_to_mask_v4(r.prefix_len);
    list.iter().find(|p| p.matches(dest, mask, gw))
}

/// 여러 라우트 삭제 결과를 한 문구로 ("N개 삭제, M개 실패 · 첫 실패").
/// 인증 취소(Linux)로 못 지운 것은 실패가 아니라 "바꾸지 않았다"고 따로 알린다 (종류로 가려 `failures` 에서 뺀다).
fn delete_summary(deleted: usize, failures: Vec<Error>, last_ok: String) -> Result<String, Error> {
    let (canceled, mut failures): (Vec<Error>, Vec<Error>) =
        failures.into_iter().partition(Error::is_auth_canceled);
    let count = |n: usize| n.to_string();
    match (deleted, failures.len(), canceled.len()) {
        (1, 0, 0) => Ok(last_ok),
        (n, 0, 0) => Ok(tn("result.routes_deleted", n, &[])),
        (0, 1, 0) => Err(failures.remove(0)),
        // 전부 취소: 취소 문구 그대로 (한 개든 여러 개든 같은 뜻).
        (0, 0, _) => Err(canceled[0].clone()),
        (n, 0, c) => Err(Error::canceled(tf(
            "error.delete_partial_canceled",
            &[("deleted", &count(n)), ("canceled", &count(c))],
        ))),
        (n, f, 0) => Err(Error::failed(tf(
            "error.delete_partial",
            &[
                ("deleted", &count(n)),
                ("failed", &count(f)),
                ("first_error", failures[0].message()),
            ],
        ))),
        (n, f, c) => Err(Error::failed(tf(
            "error.delete_partial_failed_canceled",
            &[
                ("deleted", &count(n)),
                ("failed", &count(f)),
                ("first_error", failures[0].message()),
                ("canceled", &count(c)),
            ],
        ))),
    }
}

/// 삭제 실패 한 줄: "{목적지} · {이유}" (상태 표시줄 항목, STS-1). 인증 취소는 목적지 접두어 없이 취소 문구
/// 그대로 둔다 (모아서 [`delete_summary`] 가 한 문구로 만든다).
fn failure_line(route: &Route, error: Error) -> Error {
    if error.is_auth_canceled() {
        error
    } else {
        error.map(|m| format!("{}{}{m}", route.dest_text(), text::SEP))
    }
}

/// 일부를 이미 적용한 뒤의 실패: "{한 일} · {오류}" (`key` 의 틀, 자리표시 `{error}`). 실패가 인증 취소면 오류
/// 대신 `canceled_key` 의 문구(적용한 것과 바꾸지 않은 것을 함께 알리는 문장)를 인증 취소 종류로 돌려준다.
fn after_partial(key: &str, error: Error, canceled_key: &str) -> Error {
    if error.is_auth_canceled() {
        Error::canceled(t(canceled_key))
    } else {
        error.map(|m| tf(key, &[("error", m)]))
    }
}

/// 이미 한 일을 앞에 붙인 실패: "{한 일} · {오류}" (`key` 의 틀, 자리표시 `{error}`). 종류는 그대로.
fn after(key: &str, error: Error) -> Error {
    error.map(|m| tf(key, &[("error", m)]))
}

/// "{작업} 실패 · {이유}" (`op` 는 작업 이름의 사전 키).
fn op_failed(op: &str, reason: &str) -> Error {
    Error::failed(tf("error.op_failed", &[("op", t(op)), ("reason", reason)]))
}

/// 이번 패스에 `rect` 자리에 그려진 누를 수 있는 위젯에 키보드 초점을 둔다. 초점이 실제로 그 위젯에 있으면 true
/// (창이 처음 나타나는 패스에는 아직 안 그려졌을 수 있어 다음 패스에 다시 한다).
fn focus_widget_at(ctx: &egui::Context, rect: Rect) -> bool {
    let id = ctx.viewport(|v| {
        v.this_pass
            .widgets
            .layers()
            .flat_map(|(_, widgets)| widgets.iter())
            .find(|w| w.sense.senses_click() && w.enabled && w.rect == rect)
            .map(|w| w.id)
    });
    let Some(id) = id else { return false };
    ctx.memory_mut(|m| m.request_focus(id));
    ctx.memory(|m| m.has_focus(id))
}

/// 단축키 툴팁: "{동작} ({키})" (사전 `common.shortcut_tip`).
fn shortcut_tip(action: &str, key: &str) -> String {
    tf("common.shortcut_tip", &[("action", action), ("key", key)])
}

/// 설정의 화면 언어 (`System` 은 OS 언어를 따른다).
fn lang_of(setting: LangSetting) -> Lang {
    match setting {
        LangSetting::System => i18n::os_lang(),
        LangSetting::Ko => Lang::Ko,
        LangSetting::En => Lang::En,
    }
}

/// 언어 고르기에 보일 이름. 한국어·English 는 어느 화면에서나 그 언어 자신의 글자다.
fn lang_setting_name(setting: LangSetting) -> &'static str {
    match setting {
        LangSetting::System => t("settings.lang_system"),
        LangSetting::Ko => text::LANG_NAME_KO,
        LangSetting::En => text::LANG_NAME_EN,
    }
}

/// 실패의 아이콘과 색: 인증 취소는 안내(경고 아이콘·경고 글자색), 그 밖에는 오류(오류 아이콘·오류 글자색). 오류 아이콘은 크레이트 토스트가 오류에 쓰는 것(circle-alert)과 같다.
/// 종류로 가린다(문구의 글자로 가리지 않는다). 색은 시리즈 공통 값(`worker_ui::theme`)이다.
fn error_look(ui: &egui::Ui, e: &Error) -> (char, egui::Color32) {
    use worker_ui::icons::IconGlyph as _;
    let pal = palette_of(ui);
    if e.is_auth_canceled() {
        (UiIcon::TriangleAlert.glyph(), pal.warn_text)
    } else {
        (UiIcon::CircleAlert.glyph(), pal.error_text)
    }
}

/// 실패 문구 한 덩어리 (폼, 영구 탭): 아이콘은 종류의 색, 글자는 같은 색 (오류·경고 글자색, COL-1).
/// 원문(도우미의 영어 문구 등)이 있으면 툴팁에만 보인다.
fn error_label(ui: &mut egui::Ui, e: &Error) {
    let (glyph, color) = error_look(ui, e);
    let response = icons::state_label(ui, glyph, color, Some(color), e.message());
    if let Some(detail) = e.detail() {
        response.on_hover_text(detail);
    }
}

/// 경고 한 줄: 경고 아이콘과 경고 글자색 (폼·확인 창·영구 탭의 주의).
fn warning_label(ui: &mut egui::Ui, text: &str) -> egui::Response {
    use worker_ui::icons::IconGlyph as _;
    let color = palette_of(ui).warn_text;
    icons::state_label(ui, UiIcon::TriangleAlert.glyph(), color, Some(color), text)
}

/// 레지스트리 방식(Windows)의 추가/편집. v0.2.1 의 `App::apply_form` 과 같은 순서·문구.
fn registry_apply(
    editing: Option<Route>,
    old_entry: Option<PersistentRoute>,
    spec: &RouteSpec,
    persistent: bool,
) -> Result<String, Error> {
    let target = format!("{}/{}", spec.dest, spec.prefix_len);
    let message = match &editing {
        None => {
            platform::add_route(spec)?;
            tf("result.route_added", &[("target", &target)])
        }
        Some(old) => {
            // Windows: 키가 같으면 메트릭만, 다르면 "추가 → 기존 삭제" (v0.2.1 그대로).
            platform::edit_route(old, spec)?;
            if let Some(entry) = old_entry {
                platform::persistent_delete(&entry)
                    .map_err(|e| after("error.active_changed_but", e))?;
            }
            tf("result.route_changed", &[("target", &target)])
        }
    };

    if persistent
        && matches!(
            (spec.dest, spec.gateway),
            (IpAddr::V4(_), Some(IpAddr::V4(_)))
        )
    {
        platform::persistent_add(spec).map_err(|e| after("error.active_applied_but", e))?;
        return Ok(tf("result.persistent_suffix", &[("message", &message)]));
    }
    Ok(message)
}

/// 레지스트리 방식(Windows)의 삭제: 라우트를 차례로 지우고, 영구 항목이 있으면 그것도 지운다.
/// 일부가 실패해도 나머지는 계속한다. `persistent` 는 지금의 영구 목록이고, 지운 항목은 빼 가며
/// 다음 라우트의 항목을 찾는다 (v0.2.1 의 `self.persistent.retain` 과 같음).
fn registry_delete(
    routes: &[Route],
    mut persistent: Vec<PersistentRoute>,
) -> Result<String, Error> {
    let mut deleted = 0usize;
    let mut failures = Vec::new();
    let mut last_ok = String::new();
    for r in routes {
        let entry = registry_entry(&persistent, r).cloned();
        let result = platform::delete_route(r).and_then(|()| {
            if let Some(entry) = &entry {
                platform::persistent_delete(entry)
                    .map_err(|e| after("error.active_deleted_but", e))?;
                // 같은 영구 항목을 공유하는 다른 라우트가 다시 지우려 하지 않게 한다.
                persistent.retain(|p| p.value_name != entry.value_name);
            }
            Ok(tf("result.route_deleted", &[("target", &r.dest_text())]))
        });
        match result {
            Ok(msg) => {
                deleted += 1;
                last_ok = msg;
            }
            Err(e) => failures.push(failure_line(r, e)),
        }
    }
    delete_summary(deleted, failures, last_ok)
}

/// 커널 main 테이블에 이 라우트(키)가 아직 있는가.
fn still_present(old: &Route) -> bool {
    platform::list_routes().is_ok_and(|all| all.iter().any(|r| r.key() == old.key()))
}

/// 프로필 방식(Linux NM)의 추가/편집 (docs/LINUX.md 6절).
///
/// - "영구"면 NM 프로필에 저장하고 Reapply 한다. 라우트는 NM 이 설치하므로 도우미로 따로 넣지 않는다.
/// - Reapply 는 그 장치에서 프로필에 없는 라우트를 지우므로, 도우미로 넣는 일은 언제나 NM 쓰기 **뒤에** 한다.
/// - 옛 라우트가 프로필 항목이면 프로필에서 바꾸거나 지운다 (그러면 NM 이 활성 라우트도 바꾼다).
fn profiles_apply(
    editing: Option<Route>,
    old_entry: Option<PersistentEntry>,
    spec: &RouteSpec,
    persistent: bool,
) -> Result<String, Error> {
    let target = format!("{}/{}", spec.dest, spec.prefix_len);
    // 영구면 "(영구 라우트로 저장)" 을 붙인다.
    let done = |key: &str| {
        let message = tf(key, &[("target", &target)]);
        if persistent {
            tf("result.persistent_suffix", &[("message", &message)])
        } else {
            message
        }
    };
    let Some(old) = editing else {
        if persistent {
            platform::persistent_add(spec)?;
        } else {
            platform::add_route(spec)?;
        }
        return Ok(done("result.route_added"));
    };
    match (old_entry, persistent) {
        (Some(entry), true) => platform::persistent_replace(&entry, spec)?,
        (Some(entry), false) => {
            // 프로필에서 지우면 NM 이 옛 라우트를 지운다. 그 뒤에 "지금만" 라우트를 넣는다.
            platform::persistent_remove(std::slice::from_ref(&entry))?;
            platform::add_route(spec).map_err(|e| {
                after_partial(
                    "error.persistent_removed_but",
                    e,
                    "error.persistent_removed_canceled",
                )
            })?;
        }
        (None, true) => {
            platform::persistent_add(spec)?;
            // 같은 장치의 옛 라우트는 Reapply 가 이미 지웠을 수 있다. 남아 있으면 정확히 지운다.
            if old.key() != spec.key() && still_present(&old) {
                // 실패하면 "영구 라우트로 저장했습니다 · 기존 라우트 삭제 실패 · {이유}".
                platform::delete_route_as(&old, "op.delete_old_route").map_err(|e| {
                    after_partial(
                        "error.persistent_saved_delete_failed",
                        e,
                        "error.persistent_saved_canceled",
                    )
                })?;
            }
        }
        (None, false) => platform::edit_route(&old, spec)?,
    }
    Ok(done("result.route_changed"))
}

/// 프로필 방식(Linux NM)의 삭제. 프로필에 없는 라우트는 도우미 한 번(인증 한 번)으로 먼저 지우고,
/// 프로필 항목은 프로필마다 한 번 저장 + Reapply 한다 (Reapply 가 활성 라우트도 지운다).
fn profiles_delete(items: &[(Route, Option<PersistentEntry>)]) -> Result<String, Error> {
    let mut deleted = 0usize;
    let mut failures = Vec::new();
    let mut last_ok = String::new();
    platform::batch(|| {
        for (r, _) in items.iter().filter(|(_, e)| e.is_none()) {
            match platform::delete_route(r) {
                Ok(()) => {
                    deleted += 1;
                    last_ok = tf("result.route_deleted", &[("target", &r.dest_text())]);
                }
                Err(e) => failures.push(failure_line(r, e)),
            }
        }
    });
    // 프로필별로 모은다: (프로필 uuid, 라우트들, 항목들).
    let mut by_group: Vec<(&str, Vec<&Route>, Vec<PersistentEntry>)> = Vec::new();
    for (r, entry) in items {
        let Some(entry) = entry else { continue };
        match by_group.iter_mut().find(|(g, _, _)| *g == entry.group_id) {
            Some((_, routes, entries)) => {
                routes.push(r);
                if !entries.contains(entry) {
                    entries.push(entry.clone());
                }
            }
            None => by_group.push((&entry.group_id, vec![r], vec![entry.clone()])),
        }
    }
    for (_, routes, entries) in by_group {
        match platform::persistent_remove(&entries) {
            Ok(()) => {
                deleted += routes.len();
                last_ok = tf(
                    "result.route_deleted",
                    &[("target", &routes[0].dest_text())],
                );
            }
            Err(e) => failures.extend(routes.iter().map(|r| failure_line(r, e.clone()))),
        }
    }
    delete_summary(deleted, failures, last_ok)
}

/// Linux 삭제 확인 창: 지운 라우트가 다시 생기는지 (라우트를 만든 곳에 따라). `(문구, 경고인지)`.
/// NM 프로필 항목은 프로필에서도 지우므로 여기에 넣지 않는다.
#[cfg(test)]
fn linux_comeback_notes(routes: &[&Route]) -> Vec<(String, bool)> {
    comeback_entries(routes)
        .into_iter()
        .map(|(_, note, warn)| (note, warn))
        .collect()
}

/// 다시 생김 경고 가운데 `ip route` 의 원문 표기(proto kernel)가 든 사전 키 (LOG-4). 문구가 아니라 키로 가른다.
const RAW_COMEBACK_KEYS: [&str; 1] = ["confirm.comeback_kernel"];

/// 다시 생김 문구를 그리는 `Note` 로 만든다. 원문 표기가 든 키는 `Note::WarningRaw`.
fn comeback_note(key: &str, text: String, warn: bool) -> Note {
    if warn && RAW_COMEBACK_KEYS.contains(&key) {
        Note::WarningRaw(text)
    } else if warn {
        Note::Warning(text)
    } else {
        Note::Hint(text)
    }
}

/// `(사전 키, 문구, 경고인지)`.
fn comeback_entries(routes: &[&Route]) -> Vec<(&'static str, String, bool)> {
    let count = |f: &dyn Fn(RouteKind) -> bool| routes.iter().filter(|r| f(r.kind)).count();
    let kernel = count(&|k| k == RouteKind::System);
    let leased = count(&|k| matches!(k, RouteKind::Dhcp | RouteKind::RouterAdvert));
    let manual = count(&|k| matches!(k, RouteKind::Static | RouteKind::Manual));
    let other = routes.len() - kernel - leased - manual;
    [
        (kernel, "confirm.comeback_kernel", true),
        (leased, "confirm.comeback_leased", true),
        (other, "confirm.comeback_other", true),
        // 다시 생기지 않는다는 것도 되돌릴 수 없는 결과라 경고다.
        (manual, "confirm.comeback_manual", true),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, key, warn)| (key, tn(key, n, &[]), warn))
    .collect()
}

/// `exe_dir` 에 있는 프로그램의 고지 파일 후보 (SockWorker 와 같은 방식): 실행 파일 옆(Windows zip),
/// Linux 는 `bin/..` 아래 doc 폴더도 본다 (.deb `/usr/share/doc/routeworker`, AppImage 의 `AppDir/usr/...`).
fn notices_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    let mut v = vec![exe_dir.join(NOTICES_FILE)];
    if cfg!(target_os = "linux") {
        v.push(exe_dir.join("../share/doc/routeworker").join(NOTICES_FILE));
    }
    v
}

/// 고지 파일 위치. 한 번만 찾는다 (프레임마다 디스크를 보지 않게).
fn notices_path() -> Option<&'static Path> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        notices_candidates(exe.parent()?)
            .into_iter()
            .find(|p| p.is_file())
    })
    .as_deref()
}

/// 고지 파일을 찾지 못했을 때 정보 창에 보이는 글.
fn notices_missing_text() -> String {
    tf("about.notices_missing", &[("file", NOTICES_FILE)])
}

/// 파일을 OS 기본 프로그램으로 연다: Windows explorer.exe, Linux xdg-open.
fn open_file(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(program).arg(path).spawn()?;
    // 끝난 xdg-open 이 좀비로 남지 않게 따로 기다린다.
    std::thread::Builder::new()
        .name("open-file-reaper".into())
        .spawn(move || {
            let _ = child.wait();
        })?;
    Ok(())
}

/// 내장 PNG를 egui 텍스처로 올린다.
fn load_png_texture(ctx: &egui::Context, name: &str, png: &[u8]) -> egui::TextureHandle {
    let icon = eframe::icon_data::from_png_bytes(png).expect("the embedded PNG is valid");
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.rgba,
    );
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // 글꼴(OS 글꼴 + lucide 부분 글꼴 둘)과 테마(시리즈 값 + RouteWorker 강조색).
        let report = icons::install_fonts(&cc.egui_ctx);
        for warning in &report.warnings {
            eprintln!("routeworker: {warning}");
        }
        theme::apply(&cc.egui_ctx);
        // 화면 언어는 처음 문구를 만들기 전에 정한다 (설정, 없으면 OS 언어).
        let settings = settings::load();
        i18n::set_lang(lang_of(settings.lang));
        let mut app = Self::with(
            cc.egui_ctx.clone(),
            platform::caps(),
            platform::is_elevated(),
            settings,
        );
        app.refresh();
        app
    }

    /// 목록을 읽기 전의 앱 (화면 시험은 이것에 꾸민 목록을 넣는다).
    fn with(ctx: egui::Context, caps: PlatformCaps, elevated: bool, settings: Settings) -> Self {
        Self {
            caps,
            elevated,
            routes: Vec::new(),
            notes: Vec::new(),
            interfaces: Vec::new(),
            persistent: Vec::new(),
            pstate: PersistentState::default(),
            groups: Vec::new(),
            pstate_loaded: false,
            pstate_error: None,
            pstate_rx: None,
            pstate_requested: None,
            pstate_again: false,
            busy: None,
            ctx,
            last_refresh: Instant::now(),
            auto_refresh: true,
            tab: Tab::Active,
            family: FamilyFilter::V4,
            search: String::new(),
            show_disconnected: false,
            all_tables: false,
            hide_link_local: true,
            sort: SortColumn::Dest,
            sort_ascending: true,
            selected: Selection::default(),
            form: None,
            confirm: None,
            confirm_focus_done: false,
            about_open: false,
            about_textures: None,
            settings_open: false,
            settings,
            status: None,
        }
    }

    /// 설정 창에서 화면 언어를 바꿨다: 바로 바꾸고, 다음 실행을 위해 저장한다. 목록에서 만든 문구(행 메모,
    /// 영구 탭 묶음, 인터페이스 이름)도 새 언어로 다시 만든다. 상태 표시줄의 지난 문구는 그대로 둔다.
    fn language_changed(&mut self) {
        i18n::set_lang(lang_of(self.settings.lang));
        self.refresh_keep_status_with(false);
        self.groups = platform::persistent_groups(&self.pstate);
        if let Err(e) = settings::save(&self.settings) {
            self.status = Some(Err(op_failed("op.save_settings", &e.to_string())));
        }
    }

    /// 라우트/인터페이스/영구 라우트를 모두 다시 읽는다. 실패하면 상태 표시줄에 알린다.
    fn refresh(&mut self) {
        self.refresh_with(true);
    }

    /// `nm_now` 가 false 면 NM 상태는 [`NM_REFRESH_INTERVAL`] 마다만 다시 읽는다 (자동 새로 고침).
    fn refresh_with(&mut self, nm_now: bool) {
        self.last_refresh = Instant::now();
        let mut errors = Vec::new();
        match platform::list_interfaces() {
            Ok(v) => self.interfaces = v,
            Err(e) => errors.push(e),
        }
        match platform::list_routes() {
            Ok(v) => self.routes = v,
            Err(e) => errors.push(e),
        }
        self.notes = self
            .routes
            .iter()
            .map(|r| platform::route_notes(r, &self.routes))
            .collect();
        match self.caps.persistent_mode {
            PersistentMode::Registry => match platform::persistent_list() {
                Ok(v) => self.persistent = v,
                Err(e) => errors.push(e),
            },
            // NM D-Bus 는 여러 번 오가므로 작업 스레드에서 읽는다 (결과는 `poll_background`).
            PersistentMode::Profiles => self.request_pstate(nm_now),
        }
        if !errors.is_empty() {
            // 여러 실패는 상태 표시줄 항목으로 잇는다 (STS-1).
            let joined: Vec<&str> = errors.iter().map(Error::message).collect();
            self.status = Some(Err(Error::failed(joined.join(text::SEP))));
        }
    }

    /// NM 상태 읽기를 작업 스레드에 맡긴다. 이미 읽는 중이면 끝난 뒤 한 번 더 읽는다 (`force` 일 때).
    fn request_pstate(&mut self, force: bool) {
        if !self.caps.persistent || self.caps.persistent_mode != PersistentMode::Profiles {
            return;
        }
        if self.pstate_rx.is_some() {
            self.pstate_again |= force;
            return;
        }
        if !force
            && self
                .pstate_requested
                .is_some_and(|t| t.elapsed() < NM_REFRESH_INTERVAL)
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("routeworker-nm-read".to_owned())
            .spawn(move || {
                let _ = tx.send(platform::load_persistent_state());
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => {
                self.pstate_rx = Some(rx);
                self.pstate_requested = Some(Instant::now());
            }
            Err(e) => {
                self.pstate_error = Some(op_failed("op.nm_read", &e.to_string()).to_string());
            }
        }
    }

    /// 작업 스레드의 결과를 받는다 (매 프레임).
    fn poll_background(&mut self) {
        if let Some(rx) = &self.pstate_rx {
            let received = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(op_failed(
                    "op.nm_read",
                    t("persistent.nm_read_thread_died"),
                ))),
            };
            if let Some(result) = received {
                self.pstate_rx = None;
                self.pstate_loaded = true;
                match result {
                    Ok(state) => {
                        self.groups = platform::persistent_groups(&state);
                        self.pstate = state;
                        self.pstate_error = None;
                    }
                    // 지난 상태는 그대로 두고 영구 탭에 오류를 보인다.
                    Err(e) => self.pstate_error = Some(e.to_string()),
                }
                if std::mem::take(&mut self.pstate_again) {
                    self.request_pstate(true);
                }
            }
        }
        if let Some(busy) = &self.busy {
            let received = match busy.rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(Error::failed(t("error.job_thread_died"))))
                }
            };
            if let Some(result) = received {
                let form = busy.form;
                self.busy = None;
                self.job_done(form, result);
            }
        }
    }

    /// 변경을 시작한다. Linux: 작업 스레드에서 돌리고 끝나면 [`Self::job_done`].
    /// Windows: v0.2.1 처럼 화면 스레드에서 바로 부른다.
    fn start_job(&mut self, form: bool, job: Job) {
        if !self.caps.background_writes {
            let result = job();
            self.job_done(form, result);
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("routeworker-job".to_owned())
            .spawn(move || {
                let _ = tx.send(job());
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => {
                self.busy = Some(Busy {
                    started: Instant::now(),
                    rx,
                    form,
                });
            }
            Err(e) => self.job_done(form, Err(op_failed("op.start_job", &e.to_string()))),
        }
    }

    /// 변경 결과. 폼에서 시작했고 폼이 아직 열려 있으면 오류는 폼에 보이고 폼을 남긴다.
    fn job_done(&mut self, form: bool, result: Result<String, Error>) {
        match result {
            Err(e) if form && self.form.is_some() => {
                if let Some(f) = &mut self.form {
                    f.error = Some(e);
                }
                // 일부만 적용됐을 수 있으니 목록은 최신으로 맞춘다.
                self.refresh_keep_status();
            }
            result => {
                if form {
                    self.form = None;
                }
                self.finish(result);
            }
        }
    }

    /// 변경 중이면 그 안내 ("적용 중…" / "인증 대기 중…").
    fn busy_text(&self) -> Option<String> {
        let elapsed = self.busy.as_ref()?.started.elapsed();
        Some(if elapsed < AUTH_WAIT_AFTER {
            t("status.applying").to_owned()
        } else {
            tf(
                "status.auth_waiting",
                &[("seconds", &elapsed.as_secs().to_string())],
            )
        })
    }

    /// 지금 라우트를 바꿀 수 있는지 (권한이 있고, 다른 변경이 돌고 있지 않음).
    fn can_edit(&self) -> bool {
        self.elevated && self.busy.is_none()
    }

    fn interface(&self, index: u32) -> Option<&Interface> {
        self.interfaces.iter().find(|i| i.index == index)
    }

    fn is_connected(&self, index: u32) -> bool {
        self.interface(index).is_none_or(|i| i.connected)
    }

    /// `routes[i]` 의 링크가 살아 있는지. Linux 는 라우트의 linkdown 플래그, Windows 는 인터페이스 연결 상태.
    fn route_connected(&self, i: usize) -> bool {
        match self.notes[i].link_down {
            Some(down) => !down,
            None => self.is_connected(self.routes[i].if_index),
        }
    }

    /// 편집할 수 없는 이유 (Windows: 언제나 `None`).
    fn edit_block(&self, r: &Route) -> Option<String> {
        platform::route_notes(r, &self.routes).no_edit
    }

    /// 이 라우트들 가운데 지울 수 없는 것이 있으면 `(목적지, 이유)` (Windows: 언제나 `None`).
    fn delete_block(&self, routes: &[Route]) -> Option<(String, String)> {
        routes.iter().find_map(|r| {
            platform::route_notes(r, &self.routes)
                .no_delete
                .map(|e| (r.dest_text(), e))
        })
    }

    /// 지울 수 없는 이유의 툴팁: "{목적지}: {이유}" (사전 `common.target_error`).
    fn delete_block_tip((target, reason): &(String, String)) -> String {
        tf(
            "common.target_error",
            &[("target", target), ("error", reason)],
        )
    }

    fn interface_name(&self, index: u32) -> String {
        self.interface(index)
            .map_or_else(|| format!("#{index}"), |i| i.alias.clone())
    }

    /// `route print`에 보이는 값 = 라우트 메트릭 + 인터페이스 메트릭.
    fn effective_metric(&self, r: &Route) -> u32 {
        let if_metric = self
            .interface(r.if_index)
            .and_then(|i| i.metric_for(r.is_ipv4()));
        r.metric.saturating_add(if_metric.unwrap_or(0))
    }

    /// 레지스트리 방식(Windows): 이 라우트와 대상/마스크/게이트웨이가 같은 영구 항목.
    fn persistent_entry(&self, r: &Route) -> Option<&PersistentRoute> {
        registry_entry(&self.persistent, r)
    }

    /// 프로필 방식(Linux): 이 라우트를 설치한 NM 프로필 항목.
    fn profile_entry(&self, r: &Route) -> Option<&PersistentEntry> {
        self.groups
            .iter()
            .flat_map(|g| &g.entries)
            .find(|e| platform::entry_matches(e, r))
    }

    /// 이 활성 라우트가 영구 저장되어 있는지 ("영구" 열, 편집 폼의 체크, 삭제 확인).
    fn is_persistent(&self, r: &Route) -> bool {
        match self.caps.persistent_mode {
            PersistentMode::Registry => self.persistent_entry(r).is_some(),
            PersistentMode::Profiles => self.profile_entry(r).is_some(),
        }
    }

    /// 영구 라우트 수 (탭 이름, 상태 표시줄).
    fn persistent_count(&self) -> usize {
        match self.caps.persistent_mode {
            PersistentMode::Registry => self.persistent.len(),
            PersistentMode::Profiles => self.groups.iter().map(|g| g.entries.len()).sum(),
        }
    }

    /// 편집할 수 없을 때 버튼에 보이는 이유.
    fn no_edit_hint(&self) -> &'static str {
        if self.busy.is_some() {
            return t("toolbar.no_edit_busy");
        }
        t(match self.caps.edit_mode {
            EditMode::RelaunchElevated => "toolbar.no_edit_needs_admin",
            EditMode::Helper | EditMode::ReadOnly => "toolbar.no_edit_read_only",
            EditMode::AppImage => "toolbar.no_edit_appimage",
        })
    }

    /// 편집할 수 없을 때 도구 모음 아래에 보이는 안내.
    fn read_only_banner(&self) -> &'static str {
        t(match self.caps.edit_mode {
            EditMode::RelaunchElevated => "banner.read_only_windows",
            EditMode::Helper => "banner.read_only_helper_failed",
            EditMode::ReadOnly => "banner.read_only_no_helper",
            EditMode::AppImage => "banner.read_only_appimage",
        })
    }

    /// 상태 표시줄 오른쪽 끝의 권한 표시.
    fn edit_mode_text(&self) -> &'static str {
        t(match (self.caps.edit_mode, self.elevated) {
            (EditMode::RelaunchElevated, true) => "status.priv_admin",
            (EditMode::RelaunchElevated, false) => "status.priv_standard",
            (EditMode::Helper, true) => "status.edit_auth",
            (EditMode::Helper | EditMode::ReadOnly, _) => "status.read_only",
            (EditMode::AppImage, _) => "status.read_only_appimage",
        })
    }

    /// 권한 낱말의 툴팁: 편집할 수 있으면 어떻게 바뀌는지, 없으면 권한 띠와 같은 까닭.
    fn edit_mode_tip(&self) -> &'static str {
        match (self.caps.edit_mode, self.elevated) {
            (EditMode::RelaunchElevated, true) => t("status.priv_admin_tip"),
            (EditMode::Helper, true) => t("status.edit_auth_tip"),
            _ => self.read_only_banner(),
        }
    }

    /// 선택된 라우트를 화면에 보이는 순서대로 돌려준다.
    /// 필터에 가려 보이지 않는 라우트는 포함하지 않는다 (보이지 않는 것을 지우지 않도록).
    fn selected_routes(&self) -> Vec<Route> {
        if self.tab != Tab::Active || self.selected.is_empty() {
            return Vec::new();
        }
        self.visible_routes()
            .into_iter()
            .map(|i| &self.routes[i])
            .filter(|r| self.selected.contains(&r.key()))
            .cloned()
            .collect()
    }

    fn confirm_delete_selected(&mut self) {
        let routes = self.selected_routes();
        if let Some((target, reason)) = self.delete_block(&routes) {
            // 상태 표시줄 항목: "{목적지} · {이유}" (STS-1).
            self.status = Some(Err(Error::failed(format!("{target}{}{reason}", text::SEP))));
        } else if !routes.is_empty() {
            self.confirm = Some(Confirm::DeleteRoutes(routes));
        }
    }

    fn open_edit(&mut self, r: &Route) {
        let persistent = self.is_persistent(r);
        self.form = Some(RouteForm::from_route(r, persistent));
    }

    /// 다중 경로 nexthop 목록 (툴팁). 한 줄에 "via {게이트웨이} · {인터페이스} · 가중치 N · 링크 내려감".
    /// "via" 는 `ip route` 의 원문 표기라 맨 끝 줄에 그렇다고 적는다 (RULES LOG-4).
    fn hops_text(&self, hops: &[platform::RouteHop]) -> String {
        hops.iter()
            .map(|h| {
                let via = h.gateway.map_or_else(
                    || text::ON_LINK.to_owned(),
                    |g| format!("{} {g}", text::VIA),
                );
                let mut parts = vec![via, self.interface_name(h.if_index)];
                if h.weight > 1 {
                    parts.push(tf("table.hop_weight", &[("weight", &h.weight.to_string())]));
                }
                if h.down {
                    parts.push(t("table.hop_link_down").to_owned());
                }
                parts.join(text::SEP)
            })
            .chain([t("table.ip_route_note").to_owned()])
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 확인 대화 상자에 쓰는 한 줄 요약 (두 언어 같음).
    fn route_summary(&self, r: &Route) -> String {
        format!(
            "{}  →  {}  ·  {}",
            r.dest_text(),
            if r.is_on_link() {
                text::ON_LINK.to_owned()
            } else {
                r.next_hop.to_string()
            },
            self.interface_name(r.if_index)
        )
    }

    /// 사용자가 같은 일을 명령줄로 할 때 쓸 수 있는 명령.
    fn command_text(&self, r: &Route) -> String {
        // Linux: `ip route add ...` (다중 경로·blackhole·테이블 포함). Windows 는 아래 문구.
        if let Some(command) = platform::route_command(r, &|i| self.interface_name(i)) {
            return command;
        }
        match (r.dest, r.next_hop) {
            (IpAddr::V4(dest), IpAddr::V4(gw)) => format!(
                "route ADD {dest} MASK {} {gw} METRIC {} IF {}",
                r.mask_text(),
                r.metric.max(1),
                r.if_index
            ),
            _ => format!(
                "netsh interface ipv6 add route prefix={} interface={} nexthop={} metric={}",
                r.dest_text(),
                r.if_index,
                r.next_hop,
                r.metric
            ),
        }
    }

    // -----------------------------------------------------------------------
    // 변경 작업
    // -----------------------------------------------------------------------

    /// 추가/편집 폼의 변경을 만든다. 입력이 틀리면 그 오류 (폼에 보인다).
    /// 목록에서 찾을 것(영구 항목)은 여기서 미리 찾아 작업에 넘긴다.
    fn form_job(&self, form: &RouteForm) -> Result<Job, String> {
        let spec = form.build(&self.interfaces, self.caps.persistent_mode)?;
        let editing = form.editing.clone();
        let persistent = form.persistent;
        Ok(match self.caps.persistent_mode {
            PersistentMode::Registry => {
                let old_entry = editing
                    .as_ref()
                    .and_then(|old| self.persistent_entry(old).cloned());
                Box::new(move || registry_apply(editing, old_entry, &spec, persistent))
            }
            PersistentMode::Profiles => {
                if persistent
                    && let Some(reason) =
                        platform::persistent_add_check(&self.pstate, &spec).blocked
                {
                    return Err(reason);
                }
                let old_entry = editing
                    .as_ref()
                    .and_then(|old| self.profile_entry(old).cloned());
                Box::new(move || profiles_apply(editing, old_entry, &spec, persistent))
            }
        })
    }

    /// 열려 있는 폼을 적용한다.
    fn submit_form(&mut self) {
        let Some(form) = &self.form else {
            return;
        };
        match self.form_job(form) {
            Ok(job) => {
                if let Some(form) = &mut self.form {
                    form.error = None;
                }
                self.start_job(true, job);
            }
            Err(e) => {
                if let Some(form) = &mut self.form {
                    form.error = Some(Error::failed(e));
                }
                // 일부만 적용됐을 수 있으니 목록은 최신으로 맞춘다 (v0.2.1 과 같음).
                self.refresh_keep_status();
            }
        }
    }

    /// 확인 창에서 고른 라우트를 지우는 변경.
    fn delete_job(&self, routes: &[Route]) -> Job {
        match self.caps.persistent_mode {
            PersistentMode::Registry => {
                let routes = routes.to_vec();
                let persistent = self.persistent.clone();
                Box::new(move || platform::batch(|| registry_delete(&routes, persistent)))
            }
            PersistentMode::Profiles => {
                let items: Vec<(Route, Option<PersistentEntry>)> = routes
                    .iter()
                    .map(|r| (r.clone(), self.profile_entry(r).cloned()))
                    .collect();
                Box::new(move || profiles_delete(&items))
            }
        }
    }

    fn finish(&mut self, result: Result<String, Error>) {
        self.status = Some(result);
        self.refresh_keep_status();
    }

    fn refresh_keep_status(&mut self) {
        self.refresh_keep_status_with(true);
    }

    fn refresh_keep_status_with(&mut self, nm_now: bool) {
        let status = self.status.take();
        self.refresh_with(nm_now);
        if self.status.is_none() {
            self.status = status;
        }
    }

    // -----------------------------------------------------------------------
    // UI
    // -----------------------------------------------------------------------

    /// 도구 줄 두 줄과 권한 띠. 도구 줄은 `worker_ui::toolbar::toolbar` 로 그려 좁은 창에서는 묶음 단위로 줄을
    /// 바꾼다 (RULES TBR-1, SPC-1).
    ///
    /// - 첫 줄: [새로 고침] | [새 라우트][편집][삭제] | [활성 라우트|영구 라우트] … [자동 새로 고침] | [설정][정보]
    /// - 둘째 줄(필터): [IPv4|IPv6|전체] | [검색] | [연결 끊긴 인터페이스 포함], Linux 는
    ///   | [main 테이블|모든 테이블] | [fe80::/64 숨김] 이 더 있다. 영구 탭에서도 같은 자리를 비워 두어, 보기를 바꿔도
    ///   도구 줄의 줄 수와 표 머리의 자리가 그대로다 (U-30, U-38).
    /// - 하나 고르기는 세그먼트 (SEG-1~3, U-36), 보기 상태 셋은 토글 버튼 (SEG-5, U-37), 도구 줄의 버튼은 모두
    ///   툴팁이 있다 (BTN-5, U-32).
    /// - 권한 띠는 도구 줄 아래, 표 위다 (NTC-1 U-42). 해결 동작은 기본 버튼 하나다 (NTC-2).
    fn toolbar(&mut self, ui: &mut egui::Ui) -> ToolbarDrawn {
        let mut drawn = ToolbarDrawn::default();
        let mut left = vec![BarGroup::Refresh, BarGroup::Edit];
        // NetworkManager 가 없어 영구 라우트가 없어도 보기 세그먼트는 숨기지 않고 그 칸만 흐리게 둔다 (U-15).
        left.push(BarGroup::View);
        let right = [BarGroup::AutoRefresh, BarGroup::Window];
        let seps = |n: usize| -> Vec<bool> { (0..n).map(|i| i > 0).collect() };
        drawn.bar_rows = toolbar(
            ui,
            "routeworker_bar",
            &seps(left.len()),
            &seps(right.len()),
            |ui, block, i| {
                let group = match block {
                    Block::Left => left[i],
                    Block::Right => right[i],
                };
                self.bar_group(ui, group, &mut drawn);
            },
        )
        .len();
        ui.add_space(4.0);

        let mut filters = vec![
            FilterGroup::Family,
            FilterGroup::Search,
            FilterGroup::Disconnected,
        ];
        if self.caps.route_filters {
            filters.extend([FilterGroup::Tables, FilterGroup::LinkLocal]);
        }
        let shown = self.tab == Tab::Active;
        drawn.filter_top = ui.cursor().top();
        let slot_id = ui.make_persistent_id("routeworker_filter_slot");
        if shown {
            let filter_rows = ui.scope(|ui| {
                toolbar(
                    ui,
                    "routeworker_filters",
                    &seps(filters.len()),
                    &[],
                    |ui, _, i| self.filter_group(ui, filters[i], &mut drawn),
                )
                .len()
            });
            drawn.filter_rows = filter_rows.inner;
            drawn.filter_bottom = filter_rows.response.rect.bottom();
            // 영구 보기에서 이 자리에 안내문을 둘 때 같은 높이를 잡도록 기억한다.
            ui.data_mut(|d| {
                d.insert_temp(
                    slot_id,
                    (filter_rows.response.rect.height(), filter_rows.inner),
                );
            });
        } else {
            // 영구 보기: 필터는 쓰지 않으므로 그 자리(필터 줄)에 이 보기의 안내문을 둔다 (U-30: 도구 줄은 같은
            // 자리에서 시작한다). 안내문이 좁은 폭에서 더 높아지면 그만큼 아래가 내려간다.
            let (height, rows) = ui
                .data(|d| d.get_temp::<(f32, usize)>(slot_id))
                .unwrap_or((0.0, 0));
            drawn.filter_rows = rows;
            // 위쪽에 맞춰 그린다 (남은 높이를 다 차지하는 배치는 쓰지 않는다): 글이 꺾이면 그만큼만 높아진다.
            let slot = ui.scope(|ui| {
                ui.set_min_height(height);
                let r = ui.add(egui::Label::new(self.persistent_intro()).wrap());
                drawn.intro = Some(r.rect);
            });
            drawn.filter_bottom = slot.response.rect.bottom();
        }

        if !self.elevated {
            ui.add_space(4.0);
            let banner = self.read_only_banner();
            let relaunch = self.caps.edit_mode == EditMode::RelaunchElevated;
            let mut restart = false;
            notice_band(ui, NoticeKind::Warning, banner, |ui| {
                if relaunch {
                    let job =
                        icon_label(ui, Icon::Shield, ICON_SMALL, t("banner.btn_restart_admin"));
                    restart = primary_button(ui, None, job)
                        .on_hover_text(t("banner.restart_admin_tip"))
                        .clicked();
                }
            });
            if restart {
                match platform::relaunch_elevated() {
                    Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => self.status = Some(Err(e)),
                }
            }
        }
        drawn
    }

    /// 도구 줄 첫 줄의 묶음 하나.
    fn bar_group(&mut self, ui: &mut egui::Ui, group: BarGroup, drawn: &mut ToolbarDrawn) {
        match group {
            BarGroup::Refresh => {
                let refresh = t("toolbar.btn_refresh");
                let job = icon_label(ui, Icon::RefreshCw, ICON_SMALL, refresh);
                let r = ui
                    .button(job)
                    .on_hover_text(shortcut_tip(refresh, text::KEY_F5));
                drawn.buttons.push(r.rect);
                if r.clicked() {
                    self.refresh();
                    self.status = Some(Ok(t("status.refreshed").to_owned()));
                }
            }
            BarGroup::Edit => self.edit_buttons(ui, drawn),
            BarGroup::View => {
                let persistent = tf(
                    "toolbar.view_persistent",
                    &[("count", &self.persistent_count().to_string())],
                );
                let persistent_choice = Choice::new(Tab::Persistent, &persistent);
                let persistent_choice = if self.caps.persistent {
                    persistent_choice
                } else {
                    // 꺼진 칸은 까닭을 툴팁으로 말한다 (BTN-5).
                    persistent_choice
                        .enabled(false)
                        .tooltip(t("linux.persistent_needs_nm"))
                };
                let choices = [
                    Choice::new(Tab::Active, t("toolbar.view_active")),
                    persistent_choice,
                ];
                let seg = segmented(ui, "routeworker_view", &mut self.tab, &choices);
                drawn.items.push(seg.response.rect);
            }
            BarGroup::AutoRefresh => {
                let seconds = AUTO_REFRESH_INTERVAL.as_secs().to_string();
                let tip = tf("toolbar.auto_refresh_tip", &[("seconds", &seconds)]);
                let button =
                    ToggleButton::new(self.auto_refresh, t("toolbar.btn_auto_refresh"), &tip);
                let r = toggle_button(ui, button);
                drawn.buttons.push(r.rect);
                if r.clicked() {
                    self.auto_refresh = !self.auto_refresh;
                }
            }
            BarGroup::Window => {
                // [설정][정보] (SockWorker 와 같은 자리, 정보가 맨 끝).
                let r = widgets::button(ui, t("toolbar.btn_settings"))
                    .on_hover_text(tf("toolbar.settings_tip", &[("app", text::APP_NAME)]));
                drawn.buttons.push(r.rect);
                if r.clicked() {
                    self.settings_open = true;
                }
                let r = widgets::button(ui, t("toolbar.btn_about"))
                    .on_hover_text(tf("toolbar.about_tip", &[("app", text::APP_NAME)]));
                drawn.buttons.push(r.rect);
                if r.clicked() {
                    self.about_open = true;
                }
            }
        }
    }

    /// [새 라우트][편집][삭제]: 켜져 있으면 무엇을 하는지, 막혔으면 까닭이 툴팁이다 (BTN-4, BTN-5).
    fn edit_buttons(&mut self, ui: &mut egui::Ui, drawn: &mut ToolbarDrawn) {
        let hint = self.no_edit_hint();
        let can_edit = self.can_edit();
        let job = icon_label(ui, Icon::Plus, ICON_SMALL, t("toolbar.btn_new_route"));
        let r = ui
            .add_enabled(can_edit, egui::Button::new(job))
            .on_hover_text(t("toolbar.new_route_tip"))
            .on_disabled_hover_text(hint);
        drawn.buttons.push(r.rect);
        if r.clicked() {
            self.form = Some(RouteForm::new());
        }

        let selected = self.selected_routes();
        let edit_block = match selected.as_slice() {
            [r] => self.edit_block(r),
            _ => None,
        };
        let job = icon_label(ui, Icon::Pencil, ICON_SMALL, t("common.btn_edit"));
        let r = ui
            .add_enabled(
                can_edit && selected.len() == 1 && edit_block.is_none(),
                egui::Button::new(job),
            )
            .on_hover_text(t("toolbar.edit_tip"))
            .on_disabled_hover_text(match (can_edit, &edit_block) {
                (false, _) => hint.to_owned(),
                (true, Some(reason)) => reason.clone(),
                (true, None) => t("toolbar.no_single_selection").to_owned(),
            });
        drawn.buttons.push(r.rect);
        if r.clicked()
            && let Some(route) = selected.first()
        {
            self.open_edit(route);
        }

        let delete_label = if selected.len() > 1 {
            tf(
                "toolbar.btn_delete_count",
                &[("count", &selected.len().to_string())],
            )
        } else {
            t("common.btn_delete").to_owned()
        };
        let delete_block = self.delete_block(&selected);
        let job = icon_label(ui, Icon::Trash, ICON_SMALL, &delete_label);
        // 폭은 "삭제 (N)" 의 가장 넓은 꼴로 늘 잡아, 보기마다 도구 줄의 줄 수가 달라지지 않게 한다 (U-30, U-38).
        let widest = [
            t("common.btn_delete").to_owned(),
            tf("toolbar.btn_delete_count", &[("count", "9999")]),
        ]
        .iter()
        .map(|label| {
            let job = icon_label(ui, Icon::Trash, ICON_SMALL, label);
            egui::WidgetText::from(job)
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    TextStyle::Button,
                )
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
        let delete_width = widest + 2.0 * ui.spacing().button_padding.x;
        let r = ui
            .add_enabled(
                can_edit && !selected.is_empty() && delete_block.is_none(),
                egui::Button::new(job).min_size(egui::vec2(delete_width, 0.0)),
            )
            .on_hover_text(shortcut_tip(t("common.btn_delete"), text::KEY_DELETE))
            .on_disabled_hover_text(match (can_edit, &delete_block) {
                (false, _) => hint.to_owned(),
                (true, Some(block)) => Self::delete_block_tip(block),
                (true, None) => t("toolbar.no_selection").to_owned(),
            });
        drawn.buttons.push(r.rect);
        if r.clicked() {
            self.confirm = Some(Confirm::DeleteRoutes(selected));
        }
    }

    /// 영구 보기의 안내문 (Windows 레지스트리, Linux NetworkManager).
    fn persistent_intro(&self) -> &'static str {
        t(match self.caps.persistent_mode {
            PersistentMode::Registry => "persistent.registry_intro",
            PersistentMode::Profiles => "persistent.nm_intro",
        })
    }

    /// 도구 줄 둘째 줄(필터)의 묶음 하나.
    fn filter_group(&mut self, ui: &mut egui::Ui, group: FilterGroup, drawn: &mut ToolbarDrawn) {
        match group {
            FilterGroup::Family => {
                let choices = [
                    Choice::new(FamilyFilter::V4, text::IPV4),
                    Choice::new(FamilyFilter::V6, text::IPV6),
                    Choice::new(FamilyFilter::All, t("filter.family_all")),
                ];
                let seg = segmented(ui, "routeworker_family", &mut self.family, &choices);
                drawn.items.push(seg.response.rect);
            }
            FilterGroup::Search => {
                let hint = icon_label(ui, Icon::Search, ICON_SMALL, t("filter.search_hint"));
                // 크레이트 `toolbar` 는 묶음을 지난 프레임의 크기로 그려서 첫 프레임은 폭 0 이고, `TextEdit` 은
                // 남은 폭에 맞춰 줄어 0 에 머문다. 칸 크기를 직접 정해 그 틀에서 빠져나온다.
                let edit = egui::TextEdit::singleline(&mut self.search).hint_text(hint);
                let r = ui.add_sized(
                    [SEARCH_W, ui.spacing().interact_size.y],
                    widgets::text_edit(ui, edit, false),
                );
                drawn.items.push(r.rect);
            }
            FilterGroup::Disconnected => {
                let tip = t(match self.caps.command_style {
                    CommandStyle::Windows => "filter.show_disconnected_tip_windows",
                    CommandStyle::IpRoute => "filter.show_disconnected_tip_linux",
                });
                let button = ToggleButton::new(
                    self.show_disconnected,
                    t("filter.btn_show_disconnected"),
                    tip,
                );
                let r = toggle_button(ui, button);
                drawn.buttons.push(r.rect);
                if r.clicked() {
                    self.show_disconnected = !self.show_disconnected;
                }
            }
            FilterGroup::Tables => {
                let choices = [
                    Choice::new(false, t("filter.table_main")).tooltip(t("filter.table_main_tip")),
                    Choice::new(true, t("filter.table_all")).tooltip(t("filter.table_all_tip")),
                ];
                let seg = segmented(ui, "routeworker_tables", &mut self.all_tables, &choices);
                drawn.items.push(seg.response.rect);
            }
            FilterGroup::LinkLocal => {
                let tip = t("filter.hide_link_local_tip");
                let button =
                    ToggleButton::new(self.hide_link_local, t("filter.btn_hide_link_local"), tip);
                let r = toggle_button(ui, button);
                drawn.buttons.push(r.rect);
                if r.clicked() {
                    self.hide_link_local = !self.hide_link_local;
                }
            }
        }
    }

    /// 상태 표시줄 (`worker_ui::status_bar`, RULES STS-1·2): 왼쪽은 결과 문구, 그 오른쪽에 개수, 맨 끝에 구분선과
    /// 권한 낱말(툴팁). 결과 문구는 " · " 로 나뉜 항목 단위로 "…" 로 줄여 개수·권한 낱말과 겹치지 않는다.
    fn status_bar(&self, ui: &mut egui::Ui) {
        let right = StatusRight {
            text: self.edit_mode_text(),
            tooltip: self.edit_mode_tip(),
        };
        let counts = self.status_counts();
        status_bar(ui, Some(right), |ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.weak(counts);
                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                    self.status_message(ui);
                });
            });
        });
    }

    /// 상태 표시줄 왼쪽의 결과 문구. 성공은 초록 체크와 보통 글자 (COL-3 U-45), 실패는 종류의 아이콘과 색.
    fn status_message(&self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = worker_ui::icons::ICON_TEXT_GAP;
        let parts = |s: &str| -> Vec<String> { s.split(text::SEP).map(str::to_owned).collect() };
        match &self.status {
            // 작업 스레드에서 변경 중 (Linux). Windows 는 화면 스레드에서 바로 끝나므로 보이지 않는다.
            _ if self.busy.is_some() => {
                ui.spinner();
                status_line(ui, None, &parts(&self.busy_text().unwrap_or_default()));
            }
            Some(Ok(msg)) => {
                let green = palette_of(ui).state_green;
                ui.label(icon_text(UiIcon::CircleCheck, ICON_SMALL).color(green));
                status_line(ui, None, &parts(msg));
            }
            Some(Err(e)) => {
                let (glyph, color) = error_look(ui, e);
                ui.label(icons::glyph_text(glyph).color(color));
                let line = status_line(ui, None, &parts(e.message()));
                if let Some(detail) = e.detail() {
                    line.on_hover_text(detail);
                }
            }
            None => {
                ui.weak(t("status.ready"));
            }
        }
    }

    /// 상태 표시줄의 개수: "[선택 N개 · ]M개 중 K개 표시[ · 영구 N개]" (항목 구분 " · ", STS-1).
    fn status_counts(&self) -> String {
        // 영구 보기에서는 활성 표의 개수를 빼고 영구 보기의 개수만 보인다.
        if self.tab == Tab::Persistent {
            return tf(
                "status.persistent",
                &[("count", &self.persistent_count().to_string())],
            );
        }
        let selected = self.selected_routes().len();
        let mut items = Vec::new();
        if selected > 0 {
            items.push(tf("status.selected", &[("count", &selected.to_string())]));
        }
        items.push(tf(
            "status.shown",
            &[
                ("shown", &self.visible_routes().len().to_string()),
                ("total", &self.routes.len().to_string()),
            ],
        ));
        if self.caps.persistent {
            items.push(tf(
                "status.persistent",
                &[("count", &self.persistent_count().to_string())],
            ));
        }
        worker_ui::status_bar::join_status(&items)
    }

    /// 필터와 정렬을 적용한 라우트 인덱스 목록.
    fn visible_routes(&self) -> Vec<usize> {
        let needle = self.search.trim().to_lowercase();
        let mut indices: Vec<usize> = (0..self.routes.len())
            .filter(|&i| {
                let r = &self.routes[i];
                let family_ok = match self.family {
                    FamilyFilter::All => true,
                    FamilyFilter::V4 => r.is_ipv4(),
                    FamilyFilter::V6 => !r.is_ipv4(),
                };
                family_ok
                    && (self.show_disconnected || self.route_connected(i))
                    && (self.all_tables || self.notes[i].other_table.is_none())
                    && !(self.caps.route_filters && self.hide_link_local && is_fe80_64(r))
                    && (needle.is_empty()
                        || r.dest_text().contains(&needle)
                        || r.next_hop.to_string().contains(&needle)
                        || self
                            .interface_name(r.if_index)
                            .to_lowercase()
                            .contains(&needle))
            })
            .collect();

        let dest_key = |r: &Route| (r.dest, r.prefix_len, self.effective_metric(r));
        indices.sort_by(|&a, &b| {
            let (a, b) = (&self.routes[a], &self.routes[b]);
            let ord = match self.sort {
                SortColumn::Dest => std::cmp::Ordering::Equal,
                SortColumn::Gateway => a.next_hop.cmp(&b.next_hop),
                SortColumn::Interface => self
                    .interface_name(a.if_index)
                    .cmp(&self.interface_name(b.if_index)),
                SortColumn::Metric => self.effective_metric(a).cmp(&self.effective_metric(b)),
                SortColumn::Kind => a.kind_text().cmp(&b.kind_text()),
                SortColumn::Persistent => self.is_persistent(b).cmp(&self.is_persistent(a)),
            }
            .then_with(|| dest_key(a).cmp(&dest_key(b)));
            if self.sort_ascending {
                ord
            } else {
                ord.reverse()
            }
        });
        indices
    }

    /// 활성 표의 정렬을 크레이트 정렬 머리의 꼴로 (열 번호와 방향).
    fn sort_order(&self) -> SortOrder {
        let column = ACTIVE_SORT
            .iter()
            .position(|c| *c == Some(self.sort))
            .unwrap_or(0);
        SortOrder::new(column, self.sort_ascending)
    }

    fn set_sort_order(&mut self, order: SortOrder) {
        if let Some(Some(column)) = ACTIVE_SORT.get(order.column) {
            self.sort = *column;
            self.sort_ascending = order.ascending;
        }
    }

    /// 활성 표의 한 행에 보일 글자 (열 폭을 정할 때와 그릴 때 같은 것을 쓴다).
    fn active_row(&self, index: usize) -> ActiveRow {
        let r = &self.routes[index];
        let notes = &self.notes[index];
        let gateway = if !notes.hops.is_empty() {
            // 다중 경로 (Linux): nexthop 은 툴팁으로.
            GatewayCell::Multipath {
                text: tf(
                    "table.multipath",
                    &[("count", &notes.hops.len().to_string())],
                ),
                hops: self.hops_text(&notes.hops),
            }
        } else if let (Some(id), true) = (notes.nhid, r.is_on_link()) {
            GatewayCell::Nhid(format!("{} {id}", text::NHID))
        } else if notes.type_text.is_some() && r.is_on_link() {
            // blackhole 등 (Linux): 게이트웨이가 없다.
            GatewayCell::Empty
        } else if r.is_on_link() {
            GatewayCell::OnLink
        } else {
            GatewayCell::Address(r.next_hop.to_string())
        };
        let connected = self.route_connected(index);
        let name = if !notes.hops.is_empty() {
            let mut names: Vec<String> = notes
                .hops
                .iter()
                .map(|h| self.interface_name(h.if_index))
                .collect();
            names.dedup();
            names.join(", ")
        } else if r.if_index == 0 && self.caps.route_filters {
            // 인터페이스가 없는 라우트 (Linux blackhole 등).
            text::EMPTY.to_owned()
        } else {
            self.interface_name(r.if_index)
        };
        let interface = if connected {
            name
        } else {
            tf("table.disconnected", &[("name", &name)])
        };
        let (metric, metric_tip) = if self.caps.interface_metric {
            let effective = self.effective_metric(r);
            let tip = tf(
                "table.metric_tip",
                &[
                    ("route", &r.metric.to_string()),
                    ("interface", &(effective - r.metric).to_string()),
                ],
            );
            (effective.to_string(), Some(tip))
        } else {
            (r.metric.to_string(), None)
        };
        let mut kind = vec![r.kind_text()];
        if let Some(type_text) = &notes.type_text {
            kind.push(type_text.clone());
        }
        if let Some(table) = &notes.other_table {
            kind.push(tf("table.table_name", &[("table", table)]));
        }
        ActiveRow {
            dest: r.dest_text(),
            mask: r.mask_text(),
            gateway,
            interface,
            metric,
            metric_tip,
            kind: kind.join(text::SEP),
            kind_is_raw: notes.type_text.is_some() || notes.other_table.is_some(),
            persistent: self.caps.persistent && self.is_persistent(r),
            connected,
        }
    }

    /// 활성 표의 열 (RULES LOG-1·LOG-2, U-3·U-27·U-39): 머리는 보조 크기이고 값과 같은 쪽에서 시작하며, 처음 폭은
    /// 열의 가장 넓은 글자다. 값에 끝이 없는 열(목적지, 게이트웨이, 인터페이스, Linux 유형)은 보이는 행의 값으로
    /// 정하고 위 끝을 둔다. 값의 범위가 정해진 열(넷마스크, 메트릭, Windows 유형, 영구)은 가장 큰 값의 폭이다.
    fn active_columns(&self, ui: &egui::Ui, rows: &[ActiveRow]) -> TableColumns {
        let mono = TextStyle::Monospace;
        let body = TextStyle::Body;
        let mut headings = vec![
            t("table.col_destination"),
            t("table.col_netmask"),
            t("table.col_gateway"),
            t("table.col_interface"),
            t("table.col_metric"),
            t("table.col_type"),
        ];
        if self.caps.persistent {
            headings.push(t("table.col_persistent"));
        }
        let sortable: Vec<bool> = ACTIVE_SORT.iter().map(Option::is_some).collect();
        let heads = ColumnHeadings::new_sortable(ui, &headings, &sortable);

        let dest = shown_value_width(ui, rows.iter().map(|r| &r.dest), mono.clone(), None);
        let gateway_mono = shown_value_width(
            ui,
            rows.iter()
                .filter(|r| r.gateway.mono())
                .map(|r| r.gateway.text()),
            mono.clone(),
            None,
        );
        let gateway_body = shown_value_width(
            ui,
            rows.iter()
                .filter(|r| !r.gateway.mono())
                .map(|r| r.gateway.text()),
            body.clone(),
            None,
        );
        let interface =
            shown_value_width(ui, rows.iter().map(|r| &r.interface), body.clone(), None);
        let mut values = vec![
            ValueWidth::shown(
                dest,
                Some(value_width(ui, &"0".repeat(DEST_MAX_CHARS), mono.clone())),
            ),
            ValueWidth::bounded(value_width(ui, "255.255.255.255", mono.clone())),
            ValueWidth::shown(
                gateway_mono.max(gateway_body),
                Some(value_width(
                    ui,
                    &"0".repeat(GATEWAY_MAX_CHARS),
                    mono.clone(),
                )),
            ),
            ValueWidth::shown(interface, Some(INTERFACE_UPPER)),
            ValueWidth::bounded(value_width(ui, &u32::MAX.to_string(), body.clone())),
        ];
        values.push(if self.caps.route_filters {
            // Linux: 종류·테이블이 붙어 끝이 없다.
            let kind = shown_value_width(ui, rows.iter().map(|r| &r.kind), body.clone(), None);
            ValueWidth::shown(kind, Some(LINUX_TYPE_UPPER))
        } else {
            ValueWidth::bounded(kinds_width(ui))
        });
        if self.caps.persistent {
            let job = icon_label(ui, Icon::Check, ICON_SMALL, t("table.persistent_yes"));
            values.push(ValueWidth::bounded(job_width(ui, job)));
        }
        TableColumns::new(heads, &values)
    }

    /// 활성 라우트 표. 행은 클릭(하나)·Ctrl(토글)·Shift(범위)로 고르고, 고른 행은 옅은 강조 바탕과 왼쪽 막대로
    /// 보인다 (RULES COL-2 U-1, 글자색은 그대로). 머리를 누르면 그 열로 정렬한다.
    fn active_table(&mut self, ui: &mut egui::Ui) -> DrawnTable {
        let visible = self.visible_routes();
        let keys: Vec<RouteKey> = visible.iter().map(|&i| self.routes[i].key()).collect();
        // 사라졌거나 필터에 가려진 라우트는 선택에서 뺀다.
        self.selected.retain(|k| keys.contains(k));
        let rows: Vec<ActiveRow> = visible.iter().map(|&i| self.active_row(i)).collect();
        let cols = self.active_columns(ui, &rows);
        let mut drawn = DrawnTable::new(&cols);
        let mut order = self.sort_order();
        let mut action: Option<RowAction> = None;
        let elevated = self.can_edit();
        let hint = self.no_edit_hint();
        let modifiers = ui.input(|i| i.modifiers);
        let selection = RowSelection::of(ui);
        // 끊긴 행의 흐린 글은 선택한 행의 옅은 바탕 위에서 4.5:1 에 못 미치므로(밝은 테마 4.44) 선택한 끊긴 행은 보통 글자색.
        let normal = palette_of(ui).text_normal;

        table_hscroll(ui, "routeworker_active", &cols, |ui| {
            ui.scope(|ui| {
                // 행 클릭이 라벨의 텍스트 선택에 가로채이지 않게 한다.
                ui.style_mut().interaction.selectable_labels = false;
                let table =
                    table_builder(ui, "routeworker_active", &cols).sense(egui::Sense::click());
                table
                    .header(worker_ui::table::HEADER_HEIGHT, |mut header| {
                        for i in 0..cols.len() {
                            header.col(|ui| {
                                let r = cols.heads.cell(ui, i, Align::Min, &mut order);
                                drawn.headings.push(r.rect);
                            });
                        }
                    })
                    .body(|mut body| {
                        let painter = body.ui_mut().painter().clone();
                        body.rows(ROW_HEIGHT, rows.len(), |mut row| {
                            let ri = row.index();
                            let index = visible[ri];
                            let r = &self.routes[index];
                            let cells = &rows[ri];
                            let notes = &self.notes[index];
                            let key = &keys[ri];
                            let selected = self.selected.contains(key);
                            if selected {
                                row.set_hovered(false);
                            }
                            // 연결이 끊긴 인터페이스의 라우트는 행 전체를 흐리게 표시한다.
                            let cell = |value: &str, monospace: bool| {
                                let mut value = RichText::new(value);
                                if monospace {
                                    value = value.monospace();
                                }
                                if !cells.connected {
                                    value = if selected {
                                        value.color(normal)
                                    } else {
                                        value.weak()
                                    };
                                }
                                value
                            };
                            let sel = selected.then_some((&painter, selection));
                            let paint = |ui: &egui::Ui, first: bool| {
                                if let Some((painter, selection)) = sel {
                                    paint_cell_selection(painter, ui, first, selection);
                                }
                            };
                            row.col(|ui| {
                                data_cell(ui);
                                paint(ui, true);
                                let r =
                                    mono_cell(ui, |ui| unbroken_value(ui, cell(&cells.dest, true)));
                                drawn.values[0].push(r.rect);
                            });
                            row.col(|ui| {
                                data_cell(ui);
                                paint(ui, false);
                                let r = mono_cell(ui, |ui| ui.label(cell(&cells.mask, true)));
                                drawn.values[1].push(r.rect);
                            });
                            row.col(|ui| {
                                data_cell(ui);
                                paint(ui, false);
                                let r = match &cells.gateway {
                                    GatewayCell::Address(a) => {
                                        mono_cell(ui, |ui| unbroken_value(ui, cell(a, true)))
                                    }
                                    GatewayCell::Multipath { text, hops } => {
                                        unbroken_value(ui, cell(text, false)).on_hover_text(hops)
                                    }
                                    // nexthop 객체 번호는 `ip route` 의 원문 표기다 (LOG-4).
                                    GatewayCell::Nhid(id) => {
                                        mono_cell(ui, |ui| unbroken_value(ui, cell(id, true)))
                                            .on_hover_text(t("table.ip_route_note"))
                                    }
                                    GatewayCell::Empty => ui.label(cell(text::EMPTY, false)),
                                    // 게이트웨이를 거치지 않는 라우트. 링크 연결 상태와는 무관하다 (용어 툴팁, FRM-6).
                                    GatewayCell::OnLink => {
                                        term_label(ui, text::ON_LINK, Some(t("table.on_link_tip")))
                                    }
                                };
                                drawn.values[2].push(r.rect);
                            });
                            row.col(|ui| {
                                data_cell(ui);
                                paint(ui, false);
                                let r = unbroken_value(ui, cell(&cells.interface, false));
                                drawn.values[3].push(r.rect);
                            });
                            row.col(|ui| {
                                data_cell(ui);
                                paint(ui, false);
                                let r = ui.label(cell(&cells.metric, false));
                                drawn.values[4].push(r.rect);
                                if let Some(tip) = &cells.metric_tip {
                                    r.on_hover_text(tip);
                                }
                            });
                            row.col(|ui| {
                                data_cell(ui);
                                paint(ui, false);
                                let r = unbroken_value(ui, cell(&cells.kind, false));
                                drawn.values[5].push(r.rect);
                                if cells.kind_is_raw {
                                    // 커널 종류·테이블 이름은 `ip route` 의 원문 표기다 (LOG-4).
                                    r.on_hover_text(t("table.ip_route_note"));
                                }
                            });
                            if cols.len() > 6 {
                                row.col(|ui| {
                                    data_cell(ui);
                                    paint(ui, false);
                                    if cells.persistent {
                                        // 상태가 아니라 값이므로 상태색을 쓰지 않는다 (COL-1).
                                        let job = icon_label(
                                            ui,
                                            Icon::Check,
                                            ICON_SMALL,
                                            t("table.persistent_yes"),
                                        );
                                        drawn.values[6].push(ui.label(job).rect);
                                    }
                                });
                            }

                            let response = row.response();
                            if response.clicked() {
                                action = Some(RowAction::Click {
                                    key: key.clone(),
                                    ctrl: modifiers.command,
                                    shift: modifiers.shift,
                                });
                            }
                            if response.secondary_clicked() {
                                action = Some(RowAction::ContextClick(key.clone()));
                            }
                            if response.double_clicked()
                                && elevated
                                && !modifiers.any()
                                && notes.no_edit.is_none()
                            {
                                action = Some(RowAction::Edit(r.clone()));
                            }
                            response.context_menu(|ui| {
                                if let Some(a) = self.row_menu(ui, r, key, notes, elevated, hint) {
                                    action = Some(a);
                                }
                            });
                        });
                    });
            });
        });

        if order != self.sort_order() {
            self.set_sort_order(order);
        }
        match action {
            Some(RowAction::Click { key, ctrl, shift }) => {
                self.selected.click(&key, &keys, ctrl, shift);
            }
            Some(RowAction::ContextClick(key)) => self.selected.context_click(&key),
            Some(RowAction::Edit(r)) => {
                self.selected.select_only(r.key());
                self.open_edit(&r);
            }
            Some(RowAction::DeleteSelected) => self.confirm_delete_selected(),
            Some(RowAction::CopySelected) => {
                let commands: Vec<String> = self
                    .selected_routes()
                    .iter()
                    .map(|r| self.command_text(r))
                    .collect();
                if !commands.is_empty() {
                    // 붙여 넣을 셸의 줄바꿈 (Windows: CRLF).
                    let newline = if cfg!(windows) { "\r\n" } else { "\n" };
                    ui.ctx().copy_text(commands.join(newline));
                    self.status = Some(Ok(tn("status.copied_commands", commands.len(), &[])));
                }
            }
            None => {}
        }
        drawn
    }

    /// 행 메뉴: 편집, 삭제, 명령으로 복사. 막힌 항목은 까닭을 툴팁으로 보인다 (BTN-4). 선택되지 않은 행에서 메뉴를
    /// 열면 그 행 하나만 대상이 된다.
    fn row_menu(
        &self,
        ui: &mut egui::Ui,
        r: &Route,
        key: &RouteKey,
        notes: &RouteNotes,
        elevated: bool,
        hint: &str,
    ) -> Option<RowAction> {
        // 메뉴 항목의 글은 보통 굵기다 (TXT-3).
        widgets::menu_items(ui);
        let mut action = None;
        let in_selection = self.selected.contains(key);
        let count = if in_selection { self.selected.len() } else { 1 };
        let delete_block = if in_selection {
            self.delete_block(&self.selected_routes())
        } else {
            self.delete_block(std::slice::from_ref(r))
        };
        let job = icon_label(ui, Icon::Pencil, ICON_SMALL, t("common.btn_edit"));
        let edit = ui
            .add_enabled(
                elevated && count == 1 && notes.no_edit.is_none(),
                egui::Button::new(job),
            )
            .on_disabled_hover_text(match (elevated, &notes.no_edit) {
                (false, _) => hint.to_owned(),
                (true, Some(reason)) => reason.clone(),
                (true, None) => t("toolbar.no_single_selection").to_owned(),
            });
        if edit.clicked() {
            action = Some(RowAction::Edit(r.clone()));
            ui.close();
        }
        let delete_label = if count > 1 {
            tf("menu.btn_delete_selected", &[("count", &count.to_string())])
        } else {
            t("common.btn_delete").to_owned()
        };
        let job = icon_label(ui, Icon::Trash, ICON_SMALL, &delete_label);
        let delete = ui
            .add_enabled(elevated && delete_block.is_none(), egui::Button::new(job))
            .on_disabled_hover_text(match &delete_block {
                Some(block) if elevated => Self::delete_block_tip(block),
                _ => hint.to_owned(),
            });
        if delete.clicked() {
            action = Some(RowAction::DeleteSelected);
            ui.close();
        }
        ui.separator();
        let copy_label = if count > 1 {
            tf("menu.btn_copy_selected", &[("count", &count.to_string())])
        } else {
            t("menu.btn_copy_command").to_owned()
        };
        let job = icon_label(ui, UiIcon::Copy, ICON_SMALL, &copy_label);
        if ui.button(job).clicked() {
            action = Some(RowAction::CopySelected);
            ui.close();
        }
        action
    }

    fn persistent_table(&mut self, ui: &mut egui::Ui) -> DrawnTable {
        if self.caps.persistent_mode == PersistentMode::Profiles {
            return self.profiles_table(ui);
        }
        if self.persistent.is_empty() {
            ui.label(t("persistent.registry_empty"));
            return DrawnTable::default();
        }

        let mono = TextStyle::Monospace;
        let headings = [
            t("table.col_destination"),
            t("table.col_netmask"),
            t("table.col_gateway"),
            t("table.col_metric"),
            t("persistent.col_status"),
            "",
        ];
        let heads = ColumnHeadings::new(ui, &headings);
        let list = &self.persistent;
        let values = [
            // 레지스트리 항목은 IPv4 만 담아 주소 폭에 끝이 있다.
            ValueWidth::shown(
                shown_value_width(
                    ui,
                    list.iter().map(|p| p.dest.to_string()),
                    mono.clone(),
                    None,
                ),
                None,
            ),
            ValueWidth::bounded(value_width(ui, "255.255.255.255", mono.clone())),
            ValueWidth::shown(
                shown_value_width(
                    ui,
                    list.iter().map(|p| p.gateway.to_string()),
                    mono.clone(),
                    None,
                ),
                None,
            ),
            ValueWidth::bounded(metric_width(ui)),
            ValueWidth::bounded(states_width(ui)),
            ValueWidth::shown(delete_button_width(ui), None),
        ];
        let cols = TableColumns::new(heads, &values);
        let mut drawn = DrawnTable::new(&cols);
        let mut delete: Option<PersistentRoute> = None;
        let elevated = self.can_edit();
        let hint = self.no_edit_hint();
        let mut order = SortOrder::new(usize::MAX, true);
        table_hscroll(ui, "routeworker_registry", &cols, |ui| {
            ui.scope(|ui| {
                table_builder(ui, "routeworker_registry", &cols)
                    .header(worker_ui::table::HEADER_HEIGHT, |mut header| {
                        for i in 0..cols.len() {
                            header.col(|ui| {
                                let r = cols.heads.cell(ui, i, Align::Min, &mut order);
                                drawn.headings.push(r.rect);
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(BUTTON_ROW_HEIGHT, self.persistent.len(), |mut row| {
                            let p = &self.persistent[row.index()];
                            let active = self.routes.iter().any(|r| {
                                r.dest == IpAddr::V4(p.dest)
                                    && model::prefix_to_mask_v4(r.prefix_len) == p.mask
                                    && r.next_hop == IpAddr::V4(p.gateway)
                            });
                            let mono = |s: String| RichText::new(s).monospace();
                            let texts = [
                                mono(p.dest.to_string()),
                                mono(p.mask.to_string()),
                                mono(p.gateway.to_string()),
                                RichText::new(if p.metric < 0 {
                                    t("persistent.metric_default").to_owned()
                                } else {
                                    p.metric.to_string()
                                }),
                                RichText::new(state_text(active)),
                            ];
                            for (i, value) in texts.into_iter().enumerate() {
                                row.col(|ui| {
                                    data_cell(ui);
                                    let r = if i < 3 {
                                        mono_cell(ui, |ui| ui.label(value))
                                    } else {
                                        ui.label(value)
                                    };
                                    drawn.values[i].push(r.rect);
                                });
                            }
                            row.col(|ui| {
                                data_cell(ui);
                                if delete_button(ui, elevated, None, hint) {
                                    delete = Some(p.clone());
                                }
                            });
                        });
                    });
            });
        });

        if let Some(p) = delete {
            self.confirm = Some(Confirm::DeletePersistent(p));
        }
        drawn
    }

    /// 프로필 방식(Linux NM)의 영구 탭: NM 연결 프로필별로 묶어, 머리(이름과 이름표·값 격자, FRM-7)와 표를 보인다.
    /// 표는 모든 프로필이 같은 열 폭을 써서 열이 위아래로 맞는다.
    fn profiles_table(&mut self, ui: &mut egui::Ui) -> DrawnTable {
        if let Some(error) = &self.pstate_error {
            error_label(ui, &Error::failed(error.clone()));
        }
        ui.add_space(6.0);
        if self.groups.is_empty() {
            ui.label(t(if self.pstate_loaded {
                "persistent.nm_empty"
            } else {
                "persistent.nm_loading"
            }));
            return DrawnTable::default();
        }

        let mono = TextStyle::Monospace;
        let body = TextStyle::Body;
        let entries = || self.groups.iter().flat_map(|g| &g.entries);
        let headings = [
            t("table.col_destination"),
            t("table.col_gateway"),
            t("table.col_metric"),
            t("persistent.col_table_attrs"),
            t("persistent.col_status"),
            "",
        ];
        let heads = ColumnHeadings::new(ui, &headings);
        let gateway_mono = shown_value_width(
            ui,
            entries().filter_map(|e| e.gateway.map(|g| g.to_string())),
            mono.clone(),
            None,
        );
        let gateway_body = if entries().any(|e| e.gateway.is_none()) {
            value_width(ui, text::ON_LINK, body.clone())
        } else {
            0.0
        };
        let attrs = shown_value_width(ui, entries().map(entry_attrs), body.clone(), None);
        let values = [
            ValueWidth::shown(
                shown_value_width(
                    ui,
                    entries().map(PersistentEntry::dest_text),
                    mono.clone(),
                    None,
                ),
                Some(value_width(ui, &"0".repeat(DEST_MAX_CHARS), mono.clone())),
            ),
            ValueWidth::shown(
                gateway_mono.max(gateway_body),
                Some(value_width(
                    ui,
                    &"0".repeat(GATEWAY_MAX_CHARS),
                    mono.clone(),
                )),
            ),
            ValueWidth::bounded(metric_width(ui)),
            ValueWidth::shown(attrs, Some(NM_ATTRS_UPPER)),
            ValueWidth::bounded(states_width(ui)),
            ValueWidth::shown(delete_button_width(ui), None),
        ];
        let cols = TableColumns::new(heads, &values);
        let mut drawn = DrawnTable::new(&cols);
        let mut delete: Option<PersistentEntry> = None;
        let can_edit = self.can_edit();
        let hint = self.no_edit_hint();
        let names = [t("table.col_interface"), t("persistent.storage")];
        let mut order = SortOrder::new(usize::MAX, true);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let name_w = FactsGrid::name_width_for(ui, &names);
                let value_w = (ui.available_width() - name_w - ui.spacing().item_spacing.x).floor();
                let facts = FactsGrid::new(name_w, value_w);
                for (gi, group) in self.groups.iter().enumerate() {
                    if gi > 0 {
                        ui.add_space(PROFILE_GROUP_GAP);
                    }
                    facts.heading(ui, &group.name);
                    let devices = if group.devices.is_empty() {
                        t("persistent.group_no_interface").to_owned()
                    } else {
                        group.devices.join(", ")
                    };
                    facts.text_row(ui, names[0], &devices);
                    // 파일 경로는 폴더 구분자 뒤에서만 줄을 바꾼다 (TST-2 U-41). "메모리 전용" 같은 문구는 글자로.
                    if group.storage.starts_with('/') {
                        facts.path_row(ui, names[1], &group.storage);
                    } else {
                        facts.text_row(ui, names[1], &group.storage);
                    }
                    for note in group.note.iter().chain(&group.locked) {
                        warning_label(ui, note);
                    }
                    ui.add_space(2.0);
                    table_hscroll(ui, "routeworker_profile", &cols, |ui| {
                        ui.push_id(("nm_profile", gi), |ui| {
                            table_builder(ui, "routeworker_profile", &cols)
                                .vscroll(false)
                                .header(worker_ui::table::HEADER_HEIGHT, |mut header| {
                                    for i in 0..cols.len() {
                                        header.col(|ui| {
                                            let r = cols.heads.cell(ui, i, Align::Min, &mut order);
                                            if gi == 0 {
                                                drawn.headings.push(r.rect);
                                            }
                                        });
                                    }
                                })
                                .body(|body| {
                                    body.rows(BUTTON_ROW_HEIGHT, group.entries.len(), |mut row| {
                                        let e = &group.entries[row.index()];
                                        let active = self
                                            .routes
                                            .iter()
                                            .any(|r| platform::entry_matches(e, r));
                                        let mut push = |i: usize, rect: Rect| {
                                            if gi == 0 {
                                                drawn.values[i].push(rect);
                                            }
                                        };
                                        row.col(|ui| {
                                            data_cell(ui);
                                            let r = mono_cell(ui, |ui| {
                                                unbroken_value(
                                                    ui,
                                                    RichText::new(e.dest_text()).monospace(),
                                                )
                                            });
                                            push(0, r.rect);
                                        });
                                        row.col(|ui| {
                                            data_cell(ui);
                                            let r = match e.gateway {
                                                Some(gw) => mono_cell(ui, |ui| {
                                                    unbroken_value(
                                                        ui,
                                                        RichText::new(gw.to_string()).monospace(),
                                                    )
                                                }),
                                                None => term_label(
                                                    ui,
                                                    text::ON_LINK,
                                                    Some(t("table.on_link_tip")),
                                                ),
                                            };
                                            push(1, r.rect);
                                        });
                                        row.col(|ui| {
                                            data_cell(ui);
                                            let r = match e.metric {
                                                Some(m) => ui.label(m.to_string()),
                                                None => ui
                                                    .label(t("persistent.metric_default"))
                                                    .on_hover_text(t(
                                                        "persistent.metric_default_tip",
                                                    )),
                                            };
                                            push(2, r.rect);
                                        });
                                        row.col(|ui| {
                                            data_cell(ui);
                                            let attrs = entry_attrs(e);
                                            let r = if attrs.is_empty() {
                                                ui.label(text::EMPTY)
                                            } else if e.attrs.is_empty() {
                                                unbroken_value(ui, attrs)
                                            } else {
                                                // 속성 이름=값은 NetworkManager 의 원문 표기다 (LOG-4).
                                                unbroken_value(ui, attrs)
                                                    .on_hover_text(t("persistent.nm_attrs_note"))
                                            };
                                            push(3, r.rect);
                                        });
                                        row.col(|ui| {
                                            data_cell(ui);
                                            push(4, ui.label(state_text(active)).rect);
                                        });
                                        row.col(|ui| {
                                            data_cell(ui);
                                            let locked = group.locked.as_deref();
                                            if delete_button(ui, can_edit, locked, hint) {
                                                delete = Some(e.clone());
                                            }
                                        });
                                    });
                                });
                        });
                    });
                }
            });

        if let Some(e) = delete {
            self.confirm = Some(Confirm::ProfileEntry(e));
        }
        drawn
    }

    /// 새 라우트·라우트 편집 창 (`worker_ui::dialog::Dialog`): 창 제목, 고정 폭, 이름표와 입력 칸의 격자
    /// (FormGrid, FRM-1), [취소][기본] (BTN-1~3). 기본 버튼이 막히면 까닭이 툴팁이다 (BTN-4).
    fn form_dialog(&mut self, ctx: &egui::Context) -> Option<DialogDrawn> {
        let mut form = self.form.take()?;
        let built = form.build(&self.interfaces, self.caps.persistent_mode);
        let check = match &built {
            Ok(spec)
                if self.caps.persistent_mode == PersistentMode::Profiles && form.persistent =>
            {
                Some(platform::persistent_add_check(&self.pstate, spec))
            }
            _ => None,
        };
        let busy = self.busy_text();
        // 변경 중(Linux 작업 스레드)이거나 영구 저장을 할 수 없으면 끈다. Windows 는 언제나 켜져 있다.
        let blocked = if busy.is_some() {
            Some(t("toolbar.no_edit_busy").to_owned())
        } else {
            check.as_ref().and_then(|c| c.blocked.clone())
        };
        let editing = form.editing.is_some();
        let title = t(if editing {
            "form.title_edit"
        } else {
            "form.title_new"
        });
        let primary = t(if editing {
            "form.btn_apply"
        } else {
            "form.btn_add"
        });
        let buttons =
            DialogButtons::new(primary, t("common.btn_cancel")).blocked(blocked.as_deref());
        let mut open = true;
        let mut content = Rect::NOTHING;
        let shown = Dialog::new("routeworker_route_form", title, FORM_W).show(
            ctx,
            &mut open,
            &buttons,
            |ui| {
                self.form_body(ui, &mut form, &built, check.as_ref(), busy.as_deref());
                content = ui.min_rect();
            },
        );
        let drawn = shown.as_ref().map(|s| DialogDrawn {
            window: s.window,
            primary: s.primary,
            cancel: s.cancel,
            body: s.body,
            scrolls: s.scrolls,
            content,
        });
        match shown.and_then(|s| s.answer) {
            // 닫아도 이미 시작한 변경은 끝까지 가고, 결과는 상태 표시줄에 보인다.
            Some(Answer::Cancel) => {}
            Some(Answer::Primary) => {
                self.form = Some(form);
                self.submit_form();
            }
            None => self.form = Some(form),
        }
        drawn
    }

    /// 새 라우트·편집 창의 내용: 입력 격자, 그 아래(입력 칸의 세로선) 적용 내용·경고·오류.
    fn form_body(
        &self,
        ui: &mut egui::Ui,
        form: &mut RouteForm,
        built: &Result<RouteSpec, String>,
        check: Option<&platform::PersistentAddCheck>,
        busy: Option<&str>,
    ) {
        let labels = [
            t("form.destination"),
            t("form.netmask"),
            t("form.gateway"),
            t("form.interface"),
            t("form.metric"),
            t("form.persistent"),
        ];
        let label_w = FormGrid::label_width_for(ui, &labels);
        let input_w = (ui.available_width() - label_w - ui.spacing().item_spacing.x).floor();
        let grid = FormGrid::new(label_w, input_w);
        grid.row(ui, labels[0], None, None, |ui| {
            text_input(ui, &mut form.dest, t("form.destination_hint"), false)
        });
        grid.row(ui, labels[1], Some(t("form.netmask_tip")), None, |ui| {
            text_input(ui, &mut form.mask, t("form.netmask_hint"), false)
        });
        grid.row(ui, labels[2], Some(t("form.gateway_tip")), None, |ui| {
            text_input(ui, &mut form.gateway, t("form.gateway_hint"), false)
        });
        grid.row(ui, labels[3], None, None, |ui| {
            let selected_text = match form.if_index {
                None => t("form.interface_auto").to_owned(),
                Some(index) => self
                    .interface(index)
                    .map_or_else(|| format!("#{index}"), Interface::label),
            };
            egui::ComboBox::from_id_salt("route_form_iface")
                .selected_text(selected_text)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    widgets::menu_items(ui);
                    ui.selectable_value(&mut form.if_index, None, t("form.interface_auto"));
                    for iface in &self.interfaces {
                        ui.selectable_value(&mut form.if_index, Some(iface.index), iface.label());
                    }
                });
        });
        grid.row(ui, labels[4], Some(t("form.metric_tip")), None, |ui| {
            let r = text_input(ui, &mut form.metric_text, "", false);
            if r.changed() {
                form.metric_text.retain(|c| c.is_ascii_digit());
                if let Ok(n) = form.metric_text.parse::<u64>() {
                    form.metric = u32::try_from(n)
                        .unwrap_or(u32::MAX)
                        .min(self.caps.max_metric);
                }
            }
            // 칸을 떠나면 글자를 실제 값으로 맞춘다 (빈 칸·범위 밖 값).
            if r.lost_focus() {
                form.metric_text = form.metric.to_string();
            }
        });
        if self.caps.interface_metric {
            // 메트릭 설명은 보통 글자색이다 (크레이트 `hint` 는 흐린 글이라 쓰지 않는다).
            grid.below(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(t("form.metric_effective_note")).small()).wrap(),
                )
            });
        }
        if self.caps.persistent {
            grid.row(ui, labels[5], None, None, |ui| {
                // 칸의 폭을 넘지 않게 글자를 줄 바꿈한다 (창 폭은 고정이다).
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                widgets::checkbox(
                    ui,
                    &mut form.persistent,
                    t(match self.caps.persistent_mode {
                        PersistentMode::Registry => "form.persistent_check_registry",
                        PersistentMode::Profiles => "form.persistent_check_nm",
                    }),
                );
            });
        }

        // 입력이 어떻게 해석되는지 미리 보여 준다.
        let mut notes: Vec<Note> = Vec::new();
        match built {
            Ok(spec) => {
                let gateway = spec
                    .gateway
                    .map_or_else(|| text::ON_LINK_LOWER.to_owned(), |g| g.to_string());
                notes.push(Note::Hint(tf(
                    "form.preview",
                    &[
                        ("target", &format!("{}/{}", spec.dest, spec.prefix_len)),
                        ("gateway", &gateway),
                        ("interface", &self.interface_name(spec.if_index)),
                    ],
                )));
                if !self.caps.interface_metric && spec.dest.is_ipv6() && spec.metric == 0 {
                    notes.push(Note::Hint(t("form.ipv6_metric_zero").to_owned()));
                }
                if let Some(check) = check {
                    // NM 프로필에 저장 (Linux): 어느 프로필에 들어가는지, 새 파일, Reapply 의 부작용.
                    if let Some(reason) = &check.blocked {
                        notes.push(Note::Error(Error::failed(reason.clone())));
                    }
                    if let Some(target) = &check.target {
                        notes.push(Note::Hint(target.clone()));
                    }
                    notes.extend(check.warnings.iter().cloned().map(Note::Warning));
                } else if let Some(warning) = platform::add_route_warning(&self.pstate, spec) {
                    // "지금만" 추가·편집 (Linux: NM 이 관리하는 인터페이스면 NM 이 지울 수 있다).
                    notes.push(Note::Warning(warning));
                }
            }
            Err(e) if !form.dest.trim().is_empty() => notes.push(Note::Warning(e.clone())),
            Err(_) => {}
        }
        if let Some(error) = &form.error {
            notes.push(Note::Error(error.clone()));
        }
        if !notes.is_empty() || busy.is_some() {
            ui.add_space(DIALOG_GROUP_GAP);
        }
        for note in &notes {
            grid.below(ui, |ui| note.show(ui));
        }
        if let Some(text) = busy {
            grid.below(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text);
                })
            });
        }
    }

    /// 삭제 확인 창 (`worker_ui::dialog::Dialog`): 목록이 있어 `confirm` 대신 창 틀을 쓴다. 물음은 머리에 두고
    /// 목록·안내는 본문이다. 앱 창이 작을 때만 본문이 스크롤한다 (WIN-1). [취소][삭제] (BTN-3).
    fn confirm_dialog(&mut self, ctx: &egui::Context) -> Option<DialogDrawn> {
        let Some(confirm) = self.confirm.take() else {
            self.confirm_focus_done = false;
            return None;
        };
        let title = match &confirm {
            Confirm::DeleteRoutes(routes) if routes.len() > 1 => tf(
                "confirm.delete_many_title",
                &[("count", &routes.len().to_string())],
            ),
            Confirm::DeleteRoutes(_) => t("confirm.delete_title").to_owned(),
            Confirm::DeletePersistent(_) | Confirm::ProfileEntry(_) => {
                t("confirm.persistent_delete_title").to_owned()
            }
        };
        // 변경 중(Linux 작업 스레드)에는 끈다. Windows 는 언제나 켜져 있다.
        let blocked = self.busy.is_some().then(|| t("toolbar.no_edit_busy"));
        let buttons =
            DialogButtons::new(t("common.btn_delete"), t("common.btn_cancel")).blocked(blocked);
        let mut open = true;
        let mut content = Rect::NOTHING;
        let shown = Dialog::new("routeworker_confirm", &title, CONFIRM_W).show_with_header(
            ctx,
            &mut open,
            &buttons,
            |ui, body| {
                self.confirm_question(ui, &confirm);
                ui.add_space(DIALOG_GROUP_GAP);
                body.show(ui, |ui| {
                    self.confirm_body(ui, &confirm);
                    content = ui.min_rect();
                });
            },
        );
        let drawn = shown.as_ref().map(|s| DialogDrawn {
            window: s.window,
            primary: s.primary,
            cancel: s.cancel,
            body: s.body,
            scrolls: s.scrolls,
            content,
        });
        // 기본 경로가 들어 있으면 처음 초점은 [취소]다: Enter 로 바로 삭제되지 않게 한다. 기본 버튼은 그대로 하나다.
        if let (Some(d), Confirm::DeleteRoutes(routes)) = (&drawn, &confirm)
            && !self.confirm_focus_done
            && routes.iter().any(Route::is_default)
        {
            self.confirm_focus_done = focus_widget_at(ctx, d.cancel);
        }
        match shown.and_then(|s| s.answer) {
            Some(Answer::Primary) => {
                let job: Job = match confirm {
                    // Linux: 도우미를 한 번 띄워 차례로 지운다 (인증 한 번). Windows: 그대로.
                    Confirm::DeleteRoutes(routes) => self.delete_job(&routes),
                    Confirm::DeletePersistent(p) => Box::new(move || {
                        platform::persistent_delete(&p).map(|()| {
                            tf(
                                "result.persistent_deleted",
                                &[("target", &p.dest.to_string())],
                            )
                        })
                    }),
                    Confirm::ProfileEntry(e) => Box::new(move || {
                        platform::persistent_remove(std::slice::from_ref(&e)).map(|()| {
                            tf("result.persistent_deleted", &[("target", &e.dest_text())])
                        })
                    }),
                };
                self.start_job(false, job);
            }
            Some(Answer::Cancel) => {}
            None => self.confirm = Some(confirm),
        }
        drawn
    }

    /// 확인 창의 물음 (머리, 스크롤하지 않음).
    fn confirm_question(&self, ui: &mut egui::Ui, confirm: &Confirm) {
        let question = match confirm {
            Confirm::DeleteRoutes(routes) if routes.len() > 1 => tf(
                "confirm.delete_many_question",
                &[("count", &routes.len().to_string())],
            ),
            Confirm::DeleteRoutes(_) => t("confirm.delete_question").to_owned(),
            Confirm::DeletePersistent(_) => t("confirm.registry_delete_question").to_owned(),
            Confirm::ProfileEntry(e) => {
                tf("confirm.profile_delete_question", &[("profile", &e.group)])
            }
        };
        ui.add(egui::Label::new(question).wrap());
    }

    /// 확인 창의 본문: 지울 것의 한 줄 요약(끊지 않는 값, U-31)과 안내.
    fn confirm_body(&self, ui: &mut egui::Ui, confirm: &Confirm) {
        let summary = |ui: &mut egui::Ui, text: String| {
            unbroken_value(ui, RichText::new(text).monospace());
        };
        match confirm {
            Confirm::DeleteRoutes(routes) => {
                for r in routes {
                    summary(ui, self.route_summary(r));
                }
                let mut notes: Vec<Note> = Vec::new();
                let persistent = routes.iter().filter(|r| self.is_persistent(r)).count();
                if persistent > 0 {
                    // 영구 라우트도 함께 삭제된다: 고른 라우트 밖에 미치는 결과라 경고다.
                    notes.push(Note::Warning(tn(
                        match self.caps.persistent_mode {
                            PersistentMode::Registry => "confirm.also_registry",
                            PersistentMode::Profiles => "confirm.also_profile",
                        },
                        persistent,
                        &[],
                    )));
                }
                if routes.iter().any(Route::is_default) {
                    notes.push(Note::Warning(t("confirm.default_route_warning").to_owned()));
                }
                match self.caps.persistent_mode {
                    PersistentMode::Registry => {
                        let automatic = routes.iter().filter(|r| !r.is_static()).count();
                        if automatic > 0 {
                            notes.push(Note::Warning(tn(
                                "confirm.automatic_warning",
                                automatic,
                                &[],
                            )));
                        }
                    }
                    PersistentMode::Profiles => {
                        // Linux: 다시 생기는지는 라우트를 만든 곳(proto)에 따라 다르다.
                        let pending: Vec<&Route> =
                            routes.iter().filter(|r| !self.is_persistent(r)).collect();
                        for (key, note, warn) in comeback_entries(&pending) {
                            notes.push(comeback_note(key, note, warn));
                        }
                    }
                }
                if !notes.is_empty() {
                    ui.add_space(DIALOG_GROUP_GAP);
                }
                for note in &notes {
                    note.show(ui);
                }
            }
            Confirm::DeletePersistent(p) => {
                summary(
                    ui,
                    format!("{} {} {}  →  {}", p.dest, text::MASK, p.mask, p.gateway),
                );
                ui.add_space(DIALOG_GROUP_GAP);
                Note::Hint(t("confirm.registry_delete_note").to_owned()).show(ui);
            }
            Confirm::ProfileEntry(e) => {
                summary(ui, e.summary());
                ui.add_space(DIALOG_GROUP_GAP);
                // Windows 와 달리 활성 라우트도 삭제된다 (Reapply, docs/LINUX.md 6절): 활성 라우트에 미치면 경고,
                // 활성 라우트가 바뀌지 않는다는 사실 안내는 안내다.
                if e.if_indexes.is_empty() {
                    Note::Hint(t("confirm.profile_delete_inactive").to_owned())
                } else {
                    Note::Warning(t("confirm.profile_delete_active").to_owned())
                }
                .show(ui);
            }
        }
    }

    /// 정보 창 (`Dialog::show_plain`: 카드 아래 [닫기] 하나, Esc 로도 닫음). 카드 위의 제목이 앱 이름을 말하므로
    /// 본문에서 되풀이하지 않는다 (TXT-2). 이름표·값은 격자로 보인다 (FRM-7). 가로선은 쓰지 않는다 (SPC-3).
    /// 창의 자리를 돌려준다 (화면 시험: 작은 앱 창 안에 드는지, WIN-1·SPC-2).
    fn about_dialog(&mut self, ctx: &egui::Context) -> Option<DialogDrawn> {
        if !self.about_open {
            return None;
        }
        let (icon, logo_light, logo_dark) = self
            .about_textures
            .get_or_insert_with(|| {
                (
                    load_png_texture(ctx, "app_icon", APP_ICON_PNG),
                    load_png_texture(ctx, "company_logo", company_logo_png(false)),
                    load_png_texture(ctx, "company_logo_on_dark", company_logo_png(true)),
                )
            })
            .clone();
        let logo = if ctx.theme() == egui::Theme::Dark {
            logo_dark
        } else {
            logo_light
        };
        let title = tf("about.title", &[("app", text::APP_NAME)]);
        let mut open = true;
        let mut open_failed: Option<Error> = None;
        let mut content = Rect::NOTHING;
        // 앱 창이 작으면 본문만 스크롤하고 창은 앱 창 가장자리에서 16 떨어진다 (크레이트 `Dialog`).
        let shown = Dialog::new("routeworker_about", &title, ABOUT_W).show_plain(
            ctx,
            &mut open,
            t("common.btn_close"),
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new((icon.id(), egui::vec2(72.0, 72.0))));
                    ui.label(tf(
                        "about.version",
                        &[("version", env!("CARGO_PKG_VERSION"))],
                    ));
                    ui.add(
                        egui::Label::new(tf("about.description", &[("os", self.caps.os_name)]))
                            .wrap(),
                    );
                    ui.add_space(ABOUT_GROUP_GAP);
                    // 로고 여백: 마크 높이의 1/4 이상 (브랜드 규칙). 최소 폭 140px.
                    let w = 180.0;
                    let [lw, lh] = logo.size();
                    ui.add(egui::Image::new((
                        logo.id(),
                        egui::vec2(w, w * lh as f32 / lw as f32),
                    )));
                });
                ui.add_space(ABOUT_GROUP_GAP);
                let names = [
                    t("about.name_license"),
                    t("about.name_copyright"),
                    t("about.third_party"),
                    t("about.name_links"),
                ];
                let name_w = FactsGrid::name_width_for(ui, &names);
                // 본문 폭은 스크롤 막대가 자리를 차지하면 ABOUT_W 보다 좁다: 지금 남은 폭에 맞춘다.
                let value_w = (ui.available_width() - name_w - ui.spacing().item_spacing.x).floor();
                let grid = FactsGrid::new(name_w, value_w);
                grid.text_row(ui, names[0], text::LICENSE);
                grid.text_row(ui, names[1], text::COPYRIGHT);
                // 서드파티 라이선스 고지 (용어: GLOSSARY G-33). 파일이 없으면 버튼을 끄고 까닭을 툴팁으로 보인다.
                grid.row(ui, names[2], |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(NOTICES_FILE).strong());
                        let notices = notices_path();
                        let resp = ui
                            .add_enabled(
                                notices.is_some(),
                                egui::Button::new(widgets::button_text(
                                    ui,
                                    t("about.btn_open_notices"),
                                )),
                            )
                            .on_disabled_hover_text(notices_missing_text());
                        if resp.clicked()
                            && let Some(p) = notices
                            && let Err(e) = open_file(p)
                        {
                            let op = tf("op.open_notices", &[("file", NOTICES_FILE)]);
                            open_failed = Some(Error::failed(tf(
                                "error.op_failed",
                                &[("op", &op), ("reason", &e.to_string())],
                            )));
                        }
                    });
                });
                grid.row(ui, names[3], |ui| {
                    ui.hyperlink_to(
                        tf("about.product_page", &[("app", text::APP_NAME)]),
                        t("about.product_url"),
                    );
                    ui.hyperlink_to(text::WEBSITE_LABEL, WEBSITE_URL);
                    ui.hyperlink_to(t("about.repository"), REPO_URL);
                });
                content = ui.min_rect();
            },
        );
        if let Some(e) = open_failed {
            self.status = Some(Err(e));
        }
        if !open {
            self.about_open = false;
        }
        shown.map(|s| plain_drawn(&s, content))
    }

    /// 설정 창 (SockWorker 설정 창과 같은 방식, `Dialog::show_plain`): 화면 언어. 고르면 바로 바뀌고 설정 파일에
    /// 남는다.
    fn settings_dialog(&mut self, ctx: &egui::Context) -> Option<DialogDrawn> {
        if !self.settings_open {
            return None;
        }
        let before = self.settings.lang;
        let mut open = true;
        let mut lang = self.settings.lang;
        let mut content = Rect::NOTHING;
        let shown = Dialog::new("routeworker_settings", t("settings.title"), SETTINGS_W)
            .show_plain(ctx, &mut open, t("common.btn_close"), |ui| {
                let labels = [t("settings.lang")];
                let label_w = FormGrid::label_width_for(ui, &labels);
                let input_w =
                    (ui.available_width() - label_w - ui.spacing().item_spacing.x).floor();
                let grid = FormGrid::new(label_w, input_w);
                grid.row(ui, labels[0], None, None, |ui| {
                    egui::ComboBox::from_id_salt("settings_lang")
                        .selected_text(lang_setting_name(lang))
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            widgets::menu_items(ui);
                            for v in LangSetting::ALL {
                                ui.selectable_value(&mut lang, v, lang_setting_name(v));
                            }
                        });
                });
                content = ui.min_rect();
            });
        self.settings.lang = lang;
        if self.settings.lang != before {
            self.language_changed();
        }
        if !open {
            self.settings_open = false;
        }
        shown.map(|s| plain_drawn(&s, content))
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

impl App {
    /// 한 프레임: 도구 줄·상태 줄·가운데 영역과 창들. (`eframe::App::ui` 는 이것을 부른다. 시험은 `Frame` 없이 부른다.)
    fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // 작업 스레드(Linux: NM 조회, 변경)의 결과. Windows 에는 작업 스레드가 없다.
        self.poll_background();
        if self.busy.is_some() {
            // 경과 시간 표시를 갱신한다.
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let dialog_open =
            self.form.is_some() || self.confirm.is_some() || self.about_open || self.settings_open;

        if !dialog_open && ui.input(|i| i.key_pressed(egui::Key::F5)) {
            self.refresh();
            self.status = Some(Ok(t("status.refreshed").to_owned()));
        }
        // 목록 단축키. 검색창 등에 입력 중일 때는 가로채지 않는다.
        if !dialog_open && self.tab == Tab::Active && !ctx.text_edit_focused() {
            let (delete, select_all, escape) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Delete),
                    i.modifiers.command && i.key_pressed(egui::Key::A),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if select_all {
                let keys: Vec<RouteKey> = self
                    .visible_routes()
                    .into_iter()
                    .map(|i| self.routes[i].key())
                    .collect();
                self.selected.select_all(&keys);
            } else if escape {
                self.selected.clear();
            } else if delete && self.can_edit() {
                self.confirm_delete_selected();
            }
        }
        if self.auto_refresh {
            // 대화 상자가 떠 있는 동안에는 목록을 건드리지 않는다.
            if !dialog_open && self.last_refresh.elapsed() >= AUTO_REFRESH_INTERVAL {
                self.refresh_keep_status_with(false);
            }
            ctx.request_repaint_after(AUTO_REFRESH_INTERVAL);
        }

        // 창이 떠 있는 동안 뒤의 영역은 반응하지 않는다 (SRF-2). 뿌리 `Ui` 가 아니라 판마다 끈다: 뿌리를 끄면
        // 판의 바탕이 반투명으로 그려져 가림막과 겹쳐 뒤가 너무 어두워진다.
        egui::Panel::top("toolbar")
            .frame(worker_ui::theme::bar_frame(&ctx))
            .show(ui, |ui| {
                if dialog_open {
                    ui.disable();
                }
                self.toolbar(ui);
            });
        egui::Panel::bottom("status")
            .frame(worker_ui::theme::bar_frame(&ctx))
            .show(ui, |ui| {
                if dialog_open {
                    ui.disable();
                }
                // 한 줄의 글만 있는 띠라 컨트롤 높이(30)가 아니라 글줄 높이로 둔다: 띠 높이가 STATUS_HEIGHT 다.
                let line = ui.text_style_height(&TextStyle::Body);
                ui.spacing_mut().interact_size.y = line;
                self.status_bar(ui);
            });
        egui::CentralPanel::default().show(ui, |ui| {
            if dialog_open {
                ui.disable();
            }
            match self.tab {
                Tab::Active => {
                    self.active_table(ui);
                }
                Tab::Persistent => {
                    self.persistent_table(ui);
                }
            }
        });

        self.form_dialog(&ctx);
        self.confirm_dialog(&ctx);
        self.about_dialog(&ctx);
        self.settings_dialog(&ctx);
        worker_ui::focus::paint_ring(&ctx);
    }
}

// ---------------------------------------------------------------------------
// 화면 조각
// ---------------------------------------------------------------------------

/// 도구 줄 첫 줄의 묶음.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarGroup {
    Refresh,
    /// [새 라우트][편집][삭제]
    Edit,
    /// [활성 라우트|영구 라우트]
    View,
    AutoRefresh,
    /// [설정][정보]
    Window,
}

/// 도구 줄 둘째 줄(필터)의 묶음.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterGroup {
    Family,
    Search,
    Disconnected,
    /// main 테이블 / 모든 테이블 (Linux)
    Tables,
    /// fe80::/64 숨김 (Linux)
    LinkLocal,
}

/// 활성 표의 열 순서와 정렬 열 (넷마스크는 정렬하지 않는다). 영구 열은 영구 라우트를 쓸 때만 있다.
const ACTIVE_SORT: [Option<SortColumn>; 7] = [
    Some(SortColumn::Dest),
    None,
    Some(SortColumn::Gateway),
    Some(SortColumn::Interface),
    Some(SortColumn::Metric),
    Some(SortColumn::Kind),
    Some(SortColumn::Persistent),
];

/// 도구 줄에 그린 버튼의 자리 (화면 시험이 높이를 본다).
#[derive(Default)]
#[cfg_attr(not(test), allow(dead_code))]
struct ToolbarDrawn {
    /// 버튼과 토글 버튼.
    buttons: Vec<Rect>,
    /// 세그먼트와 검색 칸 (버튼과 함께 겹침·잘림을 본다).
    items: Vec<Rect>,
    /// 첫 줄과 필터 줄이 쓴 줄 수.
    bar_rows: usize,
    filter_rows: usize,
    /// 필터 줄 자리가 시작하는 y (영구 보기에서는 안내문이 그 자리에 선다).
    filter_top: f32,
    /// 그 자리가 끝나는 y.
    filter_bottom: f32,
    /// 영구 보기의 안내문 글의 자리.
    intro: Option<Rect>,
}

/// 대화 창의 자리와 버튼 줄 (화면 시험이 [취소][기본] 순서를 본다).
#[cfg_attr(not(test), allow(dead_code))]
struct DialogDrawn {
    window: Rect,
    primary: Rect,
    cancel: Rect,
    /// 본문의 보이는 자리, 스크롤하는지, 본문 내용 전체의 자리 (내용이 잘리는지·여백을 시험이 잰다).
    body: Rect,
    scrolls: bool,
    content: Rect,
}

/// 버튼 줄 없는 대화 창(정보·설정)의 자리.
fn plain_drawn<R>(s: &worker_ui::dialog::PlainDialogResponse<R>, content: Rect) -> DialogDrawn {
    DialogDrawn {
        window: s.window,
        primary: Rect::NOTHING,
        cancel: s.close,
        body: s.body,
        scrolls: s.scrolls,
        content,
    }
}

/// 표의 값 칸: 라벨의 보통 글자색을 데이터 색(강한 글자색)으로 바꾼다 (RULES 6: 표·값은 강한 글자색, 이름표·본문은
/// 보통 색). 흐린 글·상태색처럼 글자에 따로 정한 색은 그대로다.
fn data_cell(ui: &mut egui::Ui) {
    let strong = ui.visuals().strong_text_color();
    ui.visuals_mut().widgets.noninteractive.fg_stroke.color = strong;
}

/// 고정폭 글꼴의 글자는 줄 상자 안에서 보통 글꼴과 다른 높이에 앉는다(Consolas 는 약 3px 위, Linux 는 1.5px 아래): 같은 행의 두 글꼴이 가운데 줄이
/// 어긋나 보인다 (LOG-6). 두 글꼴의 숫자 모양(잉크) 가운데가 줄 상자 가운데에서 떨어진 차이만큼 고정폭 칸을 아래나 위로
/// 옮겨 맞춘다 (정수 픽셀). 글꼴마다 다른 값이라 지금 쓰는 글꼴로 잰다.
fn mono_drop(ui: &egui::Ui) -> f32 {
    let ink_offset = |font: egui::FontId| -> f32 {
        ui.fonts_mut(|f| {
            let galley = f.layout_no_wrap("0123456789".to_owned(), font, egui::Color32::WHITE);
            let rect = galley.rect;
            let shape =
                egui::epaint::TextShape::new(egui::Pos2::ZERO, galley, egui::Color32::WHITE);
            shape.visual_bounding_rect().center().y - rect.center().y
        })
    };
    let plain = ink_offset(TextStyle::Body.resolve(ui.style()));
    let mono = ink_offset(TextStyle::Monospace.resolve(ui.style()));
    (plain - mono).round().clamp(-6.0, 6.0)
}

/// 고정폭 값 하나를 `mono_drop` 만큼 옮겨 그린다(글꼴에 따라 아래나 위로) (칸 안의 가운데 맞춤은 그대로).
fn mono_cell<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let rect = ui.max_rect().translate(egui::vec2(0.0, mono_drop(ui)));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(*ui.layout()));
    add(&mut child)
}

/// 표에 그린 머리와 값의 자리 (화면 시험이 RULES LOG-1·LOG-2 를 `assert_table_columns` 로 본다).
#[derive(Default)]
#[cfg_attr(not(test), allow(dead_code))]
struct DrawnTable {
    headings: Vec<Rect>,
    /// 열마다 그린 값 (보이는 행).
    values: Vec<Vec<Rect>>,
    /// 열마다 재는 폭: 값 범위가 정해진 열은 가장 큰 값의 폭(U-27), 위 끝까지 차서 줄인 열은 위 끝.
    fixed: Vec<Option<f32>>,
}

impl DrawnTable {
    fn new(cols: &TableColumns) -> Self {
        Self {
            headings: Vec::with_capacity(cols.len()),
            values: vec![Vec::new(); cols.len()],
            fixed: cols.fixed.clone(),
        }
    }
}

/// 활성 표 한 행의 글자.
struct ActiveRow {
    dest: String,
    mask: String,
    gateway: GatewayCell,
    interface: String,
    metric: String,
    metric_tip: Option<String>,
    kind: String,
    /// 유형에 커널 종류·테이블 이름(`ip route` 원문 표기)이 붙었는지.
    kind_is_raw: bool,
    persistent: bool,
    connected: bool,
}

/// 게이트웨이 칸.
enum GatewayCell {
    Address(String),
    /// 다중 경로 (Linux): "다중 경로 (n)" 과 nexthop 툴팁.
    Multipath {
        text: String,
        hops: String,
    },
    /// nexthop 객체 (Linux): "nhid {id}".
    Nhid(String),
    /// 게이트웨이가 없는 종류 (Linux blackhole 등): 빈 값.
    Empty,
    OnLink,
}

impl GatewayCell {
    fn text(&self) -> &str {
        match self {
            GatewayCell::Address(s) | GatewayCell::Nhid(s) => s,
            GatewayCell::Multipath { text, .. } => text,
            GatewayCell::Empty => text::EMPTY,
            GatewayCell::OnLink => text::ON_LINK,
        }
    }

    /// 고정폭 글꼴인지 (주소와 nhid).
    fn mono(&self) -> bool {
        matches!(self, GatewayCell::Address(_) | GatewayCell::Nhid(_))
    }
}

/// 대화 창·폼의 안내 한 줄.
enum Note {
    /// 안내 (보통 글자색).
    Hint(String),
    /// 경고 아이콘과 경고 글자색.
    Warning(String),
    /// 경고인데 `ip route` 의 원문 표기(proto kernel 등)가 들어 있어 툴팁으로 그렇다고 적는다 (LOG-4).
    WarningRaw(String),
    /// 실패 (아이콘과 색은 종류에 따라).
    Error(Error),
}

impl Note {
    fn show(&self, ui: &mut egui::Ui) {
        match self {
            // 안내도 보통 글자색이다: 흐린 글은 쓰지 않는다 (경고 뜻의 문장이 흐려지지 않게).
            Note::Hint(text) => {
                ui.add(egui::Label::new(text).wrap());
            }
            Note::Warning(text) => {
                warning_label(ui, text);
            }
            Note::WarningRaw(text) => {
                warning_label(ui, text).on_hover_text(t("table.ip_route_note"));
            }
            Note::Error(e) => error_label(ui, e),
        }
    }
}

/// 열 하나의 처음 폭을 정할 값 폭.
#[derive(Clone, Copy, Debug)]
struct ValueWidth {
    width: f32,
    /// 시험이 재는 폭 ([`DrawnTable::fixed`]).
    fixed: Option<f32>,
}

impl ValueWidth {
    /// 값 범위가 정해진 열 (U-27): 가장 큰 값의 폭으로 고정한다.
    fn bounded(width: f32) -> Self {
        Self {
            width,
            fixed: Some(width),
        }
    }

    /// 보이는 행의 값으로 정하는 열 (LOG-2): 가장 넓은 값의 폭. `upper` 가 있으면 그보다 넓히지 않고, 넘는 값은
    /// "…" 로 줄인다 (그때 간격은 위 끝에서 잰다).
    fn shown(widest: f32, upper: Option<f32>) -> Self {
        match upper {
            Some(upper) if widest > upper => Self {
                width: upper,
                fixed: Some(upper),
            },
            _ => Self {
                width: widest,
                fixed: None,
            },
        }
    }
}

/// 표의 열: 머리, `TableBuilder` 에 넘길 처음 폭과 열 사이 간격 (`BuilderColumns`, 글자 사이 14, U-3).
struct TableColumns {
    heads: ColumnHeadings,
    builder: BuilderColumns,
    fixed: Vec<Option<f32>>,
}

impl TableColumns {
    fn new(heads: ColumnHeadings, values: &[ValueWidth]) -> Self {
        let columns: Vec<Column> = heads
            .widths()
            .into_iter()
            .zip(values)
            .map(|(heading_width, v)| Column {
                value_width: v.width,
                heading_width,
                align: Align::Min,
            })
            .collect();
        Self {
            builder: BuilderColumns::new(&columns),
            fixed: values.iter().map(|v| v.fixed).collect(),
            heads,
        }
    }

    fn len(&self) -> usize {
        self.builder.widths.len()
    }
}

/// 열 폭의 합(열 사이 간격 포함)이 `ui` 의 폭보다 넓으면 표를 가로 스크롤 영역에 둔다: 머리와 값이 함께 움직이고
/// 열 폭은 그대로다 (LOG-2). 좁은 창에서 끝 열의 머리가 잘리지 않고, 끝 열을 줄이지도 않는다.
fn table_hscroll<R>(
    ui: &mut egui::Ui,
    id: &str,
    cols: &TableColumns,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let gaps = cols.len().saturating_sub(1) as f32 * cols.builder.spacing;
    let need = (cols.builder.widths.iter().sum::<f32>() + gaps).ceil();
    if need <= ui.available_width() {
        return add(ui);
    }
    egui::ScrollArea::horizontal()
        .id_salt(("routeworker_table_hscroll", id))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_width(need);
            add(ui)
        })
        .inner
}

/// `cols` 의 처음 폭과 간격으로 표를 만든다. 마지막 열은 남은 폭을 다 쓴다. 처음 폭이 바뀌면(보이는 행의 값이
/// 바뀜) 표가 기억한 폭을 지워 새 처음 폭을 쓴다. 사용자가 끌어 바꾼 폭은 처음 폭이 바뀔 때까지 남는다 (U-39).
/// 열 사이 간격(`item_spacing.x`)을 바꾸므로 `ui` 는 표만 담은 scope 여야 한다.
fn table_builder<'a>(ui: &'a mut egui::Ui, id: &str, cols: &TableColumns) -> TableBuilder<'a> {
    ui.spacing_mut().item_spacing.x = cols.builder.spacing;
    // 행 사이에 틈을 두지 않는다: 행의 쌓는 간격이 ROW_HEIGHT 그대로다 (LOG-6). 줄무늬·선택 칠도 행을 꽉 채운다.
    ui.spacing_mut().item_spacing.y = 0.0;
    let n = cols.len();
    let firsts: Vec<i32> = cols.builder.widths[..n.saturating_sub(1)]
        .iter()
        .map(|w| (w * 2.0).round() as i32)
        .collect();
    let memory = ui.scope_id().with(("routeworker_first_widths", id));
    let changed = ui.data(|d| d.get_temp::<Vec<i32>>(memory)).as_ref() != Some(&firsts);
    ui.data_mut(|d| d.insert_temp(memory, firsts));
    let mut table = TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .cell_layout(egui::Layout::left_to_right(Align::Center))
        .min_scrolled_height(0.0);
    for (i, w) in cols.builder.widths.iter().enumerate() {
        table = table.column(if i + 1 == n {
            BuilderColumn::remainder().at_least(*w)
        } else {
            BuilderColumn::initial(*w).at_least(w.min(16.0)).clip(true)
        });
    }
    if changed {
        table.reset();
    }
    table
}

/// 선택한 행의 칸 하나를 칠한다 (`worker_ui::table::RowSelection`, COL-2 U-1): 옅은 강조 바탕을 칸 사이 틈까지
/// 칠하고, 첫 칸은 행 왼쪽의 강조 막대도 그린다. egui_extras 는 줄무늬를 칸마다 먼저 칠하므로 칸마다 칠한다.
/// `painter` 는 표 본문의 것이다 (잘린 칸의 painter 는 칸 밖을 칠하지 못한다). 글자색은 바꾸지 않는다
/// (`TableRow::set_selected` 를 쓰지 않음).
fn paint_cell_selection(
    painter: &egui::Painter,
    ui: &egui::Ui,
    first: bool,
    selection: RowSelection,
) {
    use egui::emath::GuiRounding as _;
    let cell = ui.max_rect();
    let gapless = cell.expand2(0.5 * ui.spacing().item_spacing).round_ui();
    if first {
        let row = Rect::from_min_max(egui::pos2(cell.left(), gapless.top()), gapless.max);
        selection.paint(painter, row);
    } else {
        painter.rect_filled(gapless, 0.0, selection.background);
    }
}

/// 영구 표의 삭제 버튼. 막혔으면 까닭(`locked`, 없으면 `hint`)을 툴팁으로 보인다 (BTN-4). 눌렸는지 돌려준다.
fn delete_button(ui: &mut egui::Ui, can_edit: bool, locked: Option<&str>, hint: &str) -> bool {
    let job = icon_label(ui, Icon::Trash, ICON_SMALL, t("common.btn_delete"));
    // 버튼이 든 표의 행(32) 안에서 26: 이웃 행 버튼 사이가 6 떨어진다.
    ui.scope(|ui| {
        let line = ui.text_style_height(&TextStyle::Button);
        ui.spacing_mut().button_padding.y = ((ROW_BUTTON_HEIGHT - line) / 2.0).floor().max(0.0);
        ui.spacing_mut().interact_size.y = ROW_BUTTON_HEIGHT;
        ui.add_enabled(can_edit && locked.is_none(), egui::Button::new(job))
            .on_disabled_hover_text(locked.unwrap_or(hint))
            .clicked()
    })
    .inner
}

/// 삭제 버튼의 폭 (영구 표 마지막 열의 처음 폭).
fn delete_button_width(ui: &egui::Ui) -> f32 {
    let job = icon_label(ui, Icon::Trash, ICON_SMALL, t("common.btn_delete"));
    job_width(ui, job) + 2.0 * ui.spacing().button_padding.x
}

/// 글자 한 덩어리의 한 줄 폭.
fn job_width(ui: &egui::Ui, job: egui::text::LayoutJob) -> f32 {
    egui::WidgetText::from(job)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            TextStyle::Body,
        )
        .size()
        .x
}

/// 메트릭 열의 가장 큰 값: u32 의 최댓값과 "기본값" 가운데 넓은 것 (U-27).
fn metric_width(ui: &egui::Ui) -> f32 {
    value_width(ui, &u32::MAX.to_string(), TextStyle::Body).max(value_width(
        ui,
        t("persistent.metric_default"),
        TextStyle::Body,
    ))
}

/// 현재 상태 열: "활성"·"비활성" 가운데 넓은 것 (U-27).
fn states_width(ui: &egui::Ui) -> f32 {
    [true, false]
        .map(|a| value_width(ui, state_text(a), TextStyle::Body))
        .into_iter()
        .fold(0.0, f32::max)
}

/// Windows 유형 열: 라우트 출처 이름 가운데 가장 넓은 것 (U-27). "기타(n)" 은 다섯 자리 번호로 잰다.
fn kinds_width(ui: &egui::Ui) -> f32 {
    [
        RouteKind::RouterAdvert,
        RouteKind::Dhcp,
        RouteKind::System,
        RouteKind::Static,
        RouteKind::Manual,
        RouteKind::Icmp,
        RouteKind::Other(99_999),
    ]
    .map(|k| value_width(ui, &k.text(), TextStyle::Body))
    .into_iter()
    .fold(0.0, f32::max)
}

/// 영구 항목의 현재 상태 문구. 상태색을 쓰지 않는 값이다 (COL-1·COL-3: 값을 흐리게 하지 않음).
fn state_text(active: bool) -> &'static str {
    t(if active {
        "persistent.state_active"
    } else {
        "persistent.state_inactive"
    })
}

/// NM 항목의 "테이블·속성" 칸.
fn entry_attrs(e: &PersistentEntry) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(table) = e.table {
        parts.push(tf("table.table_name", &[("table", &table.to_string())]));
    }
    parts.extend(e.attrs.iter().map(|(k, v)| format!("{k}={v}")));
    parts.join(text::SEP)
}

#[cfg(all(test, target_os = "linux"))]
mod container_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// 정보 창 로고는 테마마다 정해진 파일을 고르고(어두운 테마는 어두운 배경용), 두 파일의 크기가 같다.
    #[test]
    fn the_company_logo_follows_the_theme() {
        assert_eq!(company_logo_png(false), COMPANY_LOGO_PNG);
        assert_eq!(company_logo_png(true), COMPANY_LOGO_ON_DARK_PNG);
        assert_ne!(COMPANY_LOGO_PNG, COMPANY_LOGO_ON_DARK_PNG);
        // PNG IHDR: 가로·세로는 16~24 바이트.
        assert_eq!(COMPANY_LOGO_PNG[16..24], COMPANY_LOGO_ON_DARK_PNG[16..24]);
    }

    fn route(dest: &str, prefix: u8, kind: RouteKind) -> Route {
        let dest: IpAddr = dest.parse().unwrap();
        Route {
            dest,
            prefix_len: prefix,
            next_hop: if dest.is_ipv4() {
                IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)
            } else {
                IpAddr::V6(Ipv6Addr::UNSPECIFIED)
            },
            if_index: 1,
            metric: 0,
            kind,
            raw: Default::default(),
        }
    }

    #[test]
    fn comeback_notes_by_origin() {
        let routes = [
            route("10.0.0.0", 24, RouteKind::System),
            route("10.0.1.0", 24, RouteKind::System),
            route("0.0.0.0", 0, RouteKind::Dhcp),
            route("2001:db8::", 64, RouteKind::RouterAdvert),
            route("10.9.0.0", 16, RouteKind::Static),
            route("10.8.0.0", 16, RouteKind::Manual),
            route("10.7.0.0", 16, RouteKind::Other(186)),
        ];
        let refs: Vec<&Route> = routes.iter().collect();
        let notes = linux_comeback_notes(&refs);
        assert_eq!(notes.len(), 4);
        assert!(notes[0].0.contains("proto kernel") && notes[0].0.contains("2개") && notes[0].1);
        assert!(notes[1].0.contains("DHCP·RA") && notes[1].0.contains("2개") && notes[1].1);
        assert!(notes[2].0.contains("그 밖의") && notes[2].0.contains("1개") && notes[2].1);
        assert!(notes[3].0.contains("정적·수동") && notes[3].0.contains("2개") && notes[3].1);
        // Windows 의 "다시 생길 수 있음" 문구는 쓰지 않는다.
        assert!(notes.iter().all(|(t, _)| !t.contains("시스템이 자동으로")));
        assert!(
            linux_comeback_notes(&refs[4..5])[0]
                .0
                .contains("다시 생기지 않습니다")
        );
        assert!(linux_comeback_notes(&[]).is_empty());
    }

    fn failed(m: &str) -> Error {
        Error::failed(m)
    }

    #[test]
    fn delete_summary_texts() {
        assert_eq!(
            delete_summary(1, vec![], "라우트 x 삭제됨".into()),
            Ok("라우트 x 삭제됨".into())
        );
        assert_eq!(
            delete_summary(3, vec![], String::new()),
            Ok("라우트 3개 삭제됨".into())
        );
        assert_eq!(
            delete_summary(0, vec![failed("a · e")], String::new()),
            Err(failed("a · e"))
        );
        // 상태 표시줄 항목은 " · " 로 잇는다 (em dash·쌍점 없음, STS-1).
        assert_eq!(
            delete_summary(2, vec![failed("a · e"), failed("b · f")], String::new()),
            Err(failed("2개 삭제, 2개 실패 · a · e"))
        );
    }

    /// 인증 취소: 한 개든 여러 개든 같은 안내, 일부가 이미 지워졌으면 그 사실도 알린다. 다른 실패는 그대로.
    /// 안내인지는 문구가 아니라 종류로 가린다.
    #[test]
    fn delete_summary_auth_canceled() {
        let c = || Error::canceled(t("error.auth_canceled"));
        assert_eq!(delete_summary(0, vec![c()], String::new()), Err(c()));
        assert_eq!(
            delete_summary(0, vec![c(), c(), c()], String::new()),
            Err(c())
        );
        assert_eq!(
            delete_summary(2, vec![c(), c()], String::new()),
            Err(Error::canceled(
                "라우트 2개를 삭제했습니다 · 인증을 취소해 나머지 2개는 바꾸지 않았습니다"
            ))
        );
        assert_eq!(
            delete_summary(1, vec![failed("a · e"), c()], String::new()),
            Err(failed(
                "1개 삭제, 1개 실패 · a · e (인증 취소로 1개는 바꾸지 않음)"
            ))
        );
        for e in [
            delete_summary(0, vec![c()], String::new()).unwrap_err(),
            delete_summary(2, vec![c()], String::new()).unwrap_err(),
        ] {
            assert!(e.is_auth_canceled(), "{e}");
        }
        // 실패 문구는 안내로 보이지 않는다.
        let error = delete_summary(1, vec![failed("a · e"), c()], String::new()).unwrap_err();
        assert!(!error.is_auth_canceled(), "{error}");
        // 영어 화면에서도 종류가 같다.
        let _en = i18n::test_lang(Lang::En);
        let c = || Error::canceled(t("error.auth_canceled"));
        let e = delete_summary(2, vec![c()], String::new()).unwrap_err();
        assert_eq!(
            e,
            "2 deleted · 1 not changed because authentication was canceled"
        );
        assert!(e.is_auth_canceled());
    }

    #[test]
    fn failure_lines_keep_the_kind() {
        let r = route("10.0.0.0", 8, RouteKind::Static);
        assert_eq!(
            failure_line(&r, failed("라우트 삭제 실패 · x")),
            failed("10.0.0.0/8 · 라우트 삭제 실패 · x")
        );
        let c = Error::canceled(t("error.auth_canceled"));
        assert_eq!(failure_line(&r, c.clone()), c);
    }

    #[test]
    fn partial_failure_texts() {
        assert_eq!(
            after_partial(
                "error.persistent_removed_but",
                failed("x 실패"),
                "error.persistent_removed_canceled"
            ),
            failed("영구 라우트를 삭제했습니다 · x 실패")
        );
        let canceled = after_partial(
            "error.persistent_removed_but",
            Error::canceled(t("error.auth_canceled")),
            "error.persistent_removed_canceled",
        );
        assert!(canceled.is_auth_canceled());
        assert_eq!(
            canceled,
            "영구 라우트를 삭제했습니다 · 인증을 취소해 지금 쓸 라우트는 추가하지 않았습니다"
        );
        // 원문(툴팁)은 앞에 한 일을 붙여도 남는다.
        let with_detail = failed("x").with_detail("raw");
        assert_eq!(
            after("error.active_changed_but", with_detail).detail(),
            Some("raw")
        );
    }

    /// 편집에서 영구 라우트로 저장한 뒤 옛 라우트를 지우다 실패: 작업 이름은 "기존 라우트 삭제"
    /// (`platform::delete_route_as(.., "op.delete_old_route")` 가 만드는 실패 문구).
    #[test]
    fn saved_then_old_route_delete_failed() {
        let saved_but = |e| {
            after_partial(
                "error.persistent_saved_delete_failed",
                e,
                "error.persistent_saved_canceled",
            )
        };
        assert_eq!(
            saved_but(op_failed("op.delete_old_route", "x")),
            failed("영구 라우트로 저장했습니다 · 기존 라우트 삭제 실패 · x")
        );
        let canceled = saved_but(Error::canceled(t("error.auth_canceled")));
        assert!(canceled.is_auth_canceled());
        assert_eq!(
            canceled,
            "영구 라우트로 저장했습니다 · 인증을 취소해 기존 라우트는 삭제하지 않았습니다"
        );
        let _en = i18n::test_lang(Lang::En);
        assert_eq!(
            saved_but(op_failed("op.delete_old_route", "x")),
            failed("Saved as a persistent route · Could not delete the old route · x")
        );
    }

    #[test]
    fn shortcut_tips_follow_the_language() {
        assert_eq!(
            shortcut_tip(t("toolbar.btn_refresh"), text::KEY_F5),
            "새로 고침 (F5)"
        );
        let _en = i18n::test_lang(Lang::En);
        assert_eq!(
            shortcut_tip(t("toolbar.btn_refresh"), text::KEY_F5),
            "Refresh (F5)"
        );
        assert_eq!(
            shortcut_tip(t("common.btn_delete"), text::KEY_DELETE),
            "Delete (Del)"
        );
        drop(_en);
        assert_eq!(
            shortcut_tip(t("common.btn_delete"), text::KEY_DELETE),
            "삭제 (Del)"
        );
    }

    /// 영구 보기의 상태 표시줄 개수는 영구 보기의 개수만이다: 활성 표의 "N개 중 K개 표시" 와 선택 수를 빼고 (두 OS 꼴,
    /// 한·영). 활성 보기에는 그대로 있다.
    #[test]
    fn the_status_counts_of_the_persistent_view_leave_out_the_active_table() {
        for linux in [false, true] {
            for lang in [Lang::Ko, Lang::En] {
                let _lang = i18n::test_lang(lang);
                let ctx = screen_ctx();
                let mode = if linux {
                    PersistentMode::Profiles
                } else {
                    PersistentMode::Registry
                };
                let mut app = test_app(&ctx, linux, mode);
                let keys: Vec<RouteKey> = app.routes.iter().map(Route::key).collect();
                app.selected.select_all(&keys);
                let shown = tf(
                    "status.shown",
                    &[
                        ("shown", &app.visible_routes().len().to_string()),
                        ("total", &app.routes.len().to_string()),
                    ],
                );
                let persistent = tf(
                    "status.persistent",
                    &[("count", &app.persistent_count().to_string())],
                );
                let at = format!("linux {linux} {lang:?}");
                app.tab = Tab::Active;
                assert!(app.status_counts().contains(&shown), "{at}");
                app.tab = Tab::Persistent;
                assert_eq!(app.status_counts(), persistent, "{at}");
            }
        }
    }

    /// 경고·안내·메트릭 설명·영구 보기 안내문은 흐린 글(weak)로 그리지 않는다. 확인 창의 안내(`Note`), 도구 줄의
    /// 영구 보기 안내문, 새 라우트 창의 모든 글을 본다.
    #[test]
    fn warnings_and_hints_are_not_drawn_in_the_weak_colour() {
        fn texts(out: &egui::FullOutput) -> Vec<(String, egui::Color32)> {
            let mut found = Vec::new();
            for clipped in &out.shapes {
                let mut stack = vec![&clipped.shape];
                while let Some(shape) = stack.pop() {
                    match shape {
                        egui::Shape::Vec(v) => stack.extend(v),
                        egui::Shape::Text(t) => {
                            for section in &t.galley.job.sections {
                                found.push((t.galley.text().to_owned(), section.format.color));
                            }
                        }
                        _ => {}
                    }
                }
            }
            found
        }
        for lang in [Lang::Ko, Lang::En] {
            let _lang = i18n::test_lang(lang);
            for linux in [false, true] {
                let mode = if linux {
                    PersistentMode::Profiles
                } else {
                    PersistentMode::Registry
                };
                let ctx = screen_ctx();
                let weak = ctx.global_style().visuals.weak_text_color();
                let mut app = test_app(&ctx, linux, mode);
                let at = format!("{lang:?} linux {linux}");
                // 안내·경고 문장 (확인 창과 폼이 쓰는 `Note`).
                let out = pass(&ctx, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        for note in [
                            Note::Hint("hint note".into()),
                            Note::Warning("warning note".into()),
                            Note::WarningRaw("raw warning note".into()),
                        ] {
                            note.show(ui);
                        }
                    });
                });
                for (text, color) in texts(&out) {
                    assert!(color != weak, "{at}: {text:?} is weak");
                }
                // 영구 보기의 안내문 (도구 줄의 필터 줄 자리).
                app.tab = Tab::Persistent;
                let mut out = None;
                for _ in 0..4 {
                    out = Some(pass(&ctx, |ui| {
                        egui::Panel::top("toolbar").show(ui, |ui| {
                            app.toolbar(ui);
                        });
                    }));
                }
                let intro = t(if linux {
                    "persistent.nm_intro"
                } else {
                    "persistent.registry_intro"
                });
                let found = texts(&out.unwrap());
                assert!(
                    found
                        .iter()
                        .any(|(text, color)| text.contains(intro) && *color != weak),
                    "{at}: the intro is missing or weak"
                );
                // 새 라우트 창 전체 (메트릭 설명과 미리 보기 포함).
                app.tab = Tab::Active;
                app.form = Some(RouteForm::new());
                let mut out = None;
                for _ in 0..4 {
                    out = Some(pass(&ctx, |ui| {
                        app.form_dialog(ui.ctx());
                    }));
                }
                // 입력 칸의 자리표시 글(예: "예: 10.0.0.0")은 입력 칸의 모양이라 흐린 글이다.
                let placeholders = [
                    t("form.destination_hint"),
                    t("form.netmask_hint"),
                    t("form.gateway_hint"),
                ];
                for (text, color) in texts(&out.unwrap()) {
                    if placeholders.iter().any(|p| text.contains(p)) {
                        continue;
                    }
                    assert!(color != weak, "{at}: form text {text:?} is weak");
                }
            }
        }
    }

    /// 지울 라우트에 기본 경로가 있으면 확인 창의 처음 초점은 [취소]다 (Enter 로 바로 삭제되지 않게). 없으면 초점을
    /// 두지 않는다. 강조 채움 기본 버튼은 그대로 하나다 (BTN-2).
    #[test]
    fn deleting_a_default_route_focuses_cancel_first() {
        for default in [true, false] {
            let ctx = screen_ctx();
            let mut app = test_app(&ctx, false, PersistentMode::Registry);
            let routes: Vec<Route> = app
                .routes
                .iter()
                .filter(|r| r.is_default() == default)
                .take(2)
                .cloned()
                .collect();
            assert!(!routes.is_empty(), "default {default}");
            app.confirm = Some(Confirm::DeleteRoutes(routes));
            let mut drawn = None;
            for _ in 0..6 {
                pass(&ctx, |ui| drawn = app.confirm_dialog(ui.ctx()));
            }
            let drawn = drawn.expect("the confirmation is open");
            let focused = ctx.memory(|m| m.focused());
            if default {
                let id = focused.expect("cancel has the focus");
                let rect = ctx.viewport(|v| v.this_pass.widgets.get(id).map(|w| w.rect));
                assert_eq!(rect, Some(drawn.cancel), "the focus is on [Cancel]");
            } else {
                let on_buttons = focused.is_some_and(|id| {
                    ctx.viewport(|v| v.this_pass.widgets.get(id).map(|w| w.rect))
                        .is_some_and(|r| r == drawn.cancel || r == drawn.primary)
                });
                assert!(!on_buttons, "no first focus without a default route");
            }
            // 그 뒤 창을 닫고 다시 열면 다시 처음 초점을 둔다.
            app.confirm = None;
            pass(&ctx, |ui| {
                app.confirm_dialog(ui.ctx());
            });
            assert!(!app.confirm_focus_done);
        }
    }

    #[test]
    fn language_settings_map_to_languages() {
        assert_eq!(lang_of(LangSetting::Ko), Lang::Ko);
        assert_eq!(lang_of(LangSetting::En), Lang::En);
        assert_eq!(lang_of(LangSetting::System), i18n::os_lang());
        // 언어 이름은 어느 화면에서나 그 언어 자신의 글자다.
        let _en = i18n::test_lang(Lang::En);
        assert_eq!(lang_setting_name(LangSetting::System), "System");
        assert_eq!(lang_setting_name(LangSetting::Ko), text::LANG_NAME_KO);
        assert_eq!(lang_setting_name(LangSetting::En), "English");
    }

    #[test]
    fn persistent_form_rule_depends_on_mode() {
        let iface = Interface {
            index: 3,
            alias: "rwp1".into(),
            connected: true,
            addrs: vec![("10.123.1.1".parse().unwrap(), 24)],
            ..Default::default()
        };
        let mut form = RouteForm::new();
        form.dest = "fd00:9::/64".into();
        form.if_index = Some(3);
        form.persistent = true;
        let interfaces = std::slice::from_ref(&iface);
        // 레지스트리(Windows): IPv4 + 게이트웨이만.
        assert!(
            form.build(interfaces, PersistentMode::Registry)
                .unwrap_err()
                .contains("IPv4")
        );
        // NM 프로필(Linux): IPv6·on-link 도 된다.
        let spec = form.build(interfaces, PersistentMode::Profiles).unwrap();
        assert_eq!(
            (spec.prefix_len, spec.gateway, spec.if_index),
            (64, None, 3)
        );
        form.dest = "10.50.0.0/16".into();
        assert!(form.build(interfaces, PersistentMode::Profiles).is_ok());
        assert!(form.build(interfaces, PersistentMode::Registry).is_err());
        form.gateway = "10.123.1.254".into();
        assert!(form.build(interfaces, PersistentMode::Registry).is_ok());
    }

    /// 고지 파일은 실행 파일 옆을 먼저 보고, Linux 만 `bin/..` 아래 doc 폴더를 더 본다.
    #[test]
    fn notices_are_looked_up_next_to_the_program() {
        let dir = Path::new("prog");
        let c = notices_candidates(dir);
        assert_eq!(c[0], dir.join("THIRD-PARTY-NOTICES.txt"));
        assert_eq!(c.len(), if cfg!(target_os = "linux") { 2 } else { 1 });
    }

    /// Linux doc 폴더 후보가 .deb 에 고지를 넣는 곳(Cargo.toml `[package.metadata.deb]`)과 같다.
    #[test]
    fn notices_name_matches_the_deb_assets() {
        let manifest = include_str!("../Cargo.toml");
        assert!(manifest.contains(&format!(
            "[\"{NOTICES_FILE}\", \"usr/share/doc/routeworker/\""
        )));
    }

    /// 정보 창 소개 문구에 기능 이름이 모두 있다: 라우트와 영구 라우트 (RULES WRD-4).
    #[test]
    fn the_description_names_every_feature() {
        for lang in [Lang::Ko, Lang::En] {
            let _lang = i18n::test_lang(lang);
            let description = tf("about.description", &[("os", "OS")]).to_lowercase();
            let persistent = t("form.persistent").to_lowercase();
            assert!(description.contains(&persistent), "{description}");
        }
    }

    // ---- 화면 시험 (worker-ui `test_support`: 창 없이 egui 를 한 번씩 돌린다) ----

    use worker_ui::test_support::{DrawnColumn, assert_table_columns, contrast_ratio};

    /// OS 글꼴·아이콘과 RouteWorker 테마를 넣은 egui, 밝은 테마.
    fn screen_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        icons::install_fonts(&ctx);
        theme::apply(&ctx);
        ctx.set_theme(egui::ThemePreference::Light);
        // 창이 나타나는 애니메이션 없이 (시험에서는 시간이 흐르지 않는다).
        ctx.all_styles_mut(|s| s.animation_time = 0.0);
        ctx
    }

    /// 1080×640 (앱의 처음 창 크기)에서 한 번 그린다.
    fn pass(ctx: &egui::Context, f: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
        pass_at(ctx, egui::vec2(1080.0, 640.0), f)
    }

    /// 앱 창 `size` 에서 한 번 그린다.
    fn pass_at(
        ctx: &egui::Context,
        size: egui::Vec2,
        f: impl FnMut(&mut egui::Ui),
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, f);
        out.textures_delta.clear();
        out
    }

    /// 그린 도형 (겹친 목록은 펼친다).
    fn shapes(out: &egui::FullOutput) -> Vec<egui::Shape> {
        fn flat(s: &egui::Shape, into: &mut Vec<egui::Shape>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| flat(s, into)),
                s => into.push(s.clone()),
            }
        }
        let mut all = Vec::new();
        for c in &out.shapes {
            flat(&c.shape, &mut all);
        }
        all
    }

    /// 시험의 OS 몫: `linux` 면 Linux 꼴(도우미, 테이블 필터, 끝이 없는 유형 열), 아니면 Windows 꼴.
    fn test_caps(linux: bool, mode: PersistentMode) -> PlatformCaps {
        PlatformCaps {
            os_name: "OS",
            interface_metric: !linux,
            persistent: true,
            edit_mode: if linux {
                EditMode::Helper
            } else {
                EditMode::RelaunchElevated
            },
            command_style: if linux {
                CommandStyle::IpRoute
            } else {
                CommandStyle::Windows
            },
            max_metric: if linux { u32::MAX } else { 9999 },
            route_filters: linux,
            persistent_mode: mode,
            background_writes: linux,
        }
    }

    fn gw_route(
        dest: &str,
        prefix: u8,
        gateway: Option<&str>,
        if_index: u32,
        metric: u32,
        kind: RouteKind,
    ) -> Route {
        let dest: IpAddr = dest.parse().unwrap();
        let next_hop = match (gateway, dest) {
            (Some(g), _) => g.parse().unwrap(),
            (None, IpAddr::V4(_)) => IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED),
            (None, IpAddr::V6(_)) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        };
        Route {
            dest,
            prefix_len: prefix,
            next_hop,
            if_index,
            metric,
            kind,
            raw: Default::default(),
        }
    }

    /// 꾸민 목록: IPv4·IPv6, on-link, 영구 항목 하나, 위 끝을 넘는 IPv6 목적지와 인터페이스 이름 (문서용 주소만).
    fn test_app(ctx: &egui::Context, linux: bool, mode: PersistentMode) -> App {
        let mut app = App::with(
            ctx.clone(),
            test_caps(linux, mode),
            true,
            Settings::default(),
        );
        app.auto_refresh = false;
        app.family = FamilyFilter::All;
        app.interfaces = vec![
            Interface {
                index: 1,
                alias: "Ethernet".into(),
                connected: true,
                metric_v4: Some(25),
                metric_v6: Some(25),
                addrs: vec![("192.0.2.10".parse().unwrap(), 24)],
            },
            Interface {
                index: 2,
                alias: "vEthernet (an adapter name longer than the column's upper end)".into(),
                connected: true,
                metric_v4: Some(5000),
                metric_v6: Some(5000),
                addrs: vec![],
            },
        ];
        app.routes = vec![
            gw_route("0.0.0.0", 0, Some("192.0.2.1"), 1, 0, RouteKind::Dhcp),
            gw_route(
                "198.51.100.0",
                24,
                Some("192.0.2.254"),
                1,
                10,
                RouteKind::Static,
            ),
            gw_route("192.0.2.0", 24, None, 1, 256, RouteKind::System),
            gw_route(
                "2001:db8:1234:5678:9abc:def0:1234:5678",
                128,
                Some("fe80::1"),
                2,
                256,
                RouteKind::RouterAdvert,
            ),
            gw_route("2001:db8::", 64, None, 2, 256, RouteKind::Other(18)),
        ];
        app.notes = vec![RouteNotes::default(); app.routes.len()];
        app.persistent = vec![PersistentRoute {
            dest: "198.51.100.0".parse().unwrap(),
            mask: "255.255.255.0".parse().unwrap(),
            gateway: "192.0.2.254".parse().unwrap(),
            metric: 10,
            value_name: "198.51.100.0,255.255.255.0,192.0.2.254,10".into(),
        }];
        app
    }

    fn drawn_columns(t: &DrawnTable) -> Vec<DrawnColumn> {
        t.headings
            .iter()
            .enumerate()
            .map(|(i, heading)| DrawnColumn {
                heading: *heading,
                values: t.values[i].clone(),
                align: Align::Min,
                fixed_width: t.fixed[i],
            })
            .collect()
    }

    /// 그린 표: 몇 번 그려 표가 처음 폭을 잡은 뒤의 것.
    fn draw_table(
        ctx: &egui::Context,
        app: &mut App,
        f: fn(&mut App, &mut egui::Ui) -> DrawnTable,
    ) -> (DrawnTable, egui::FullOutput) {
        let mut drawn = DrawnTable::default();
        let mut out = pass(ctx, |_| {});
        for _ in 0..3 {
            out = pass(ctx, |ui| {
                egui::CentralPanel::default().show(ui, |ui| drawn = f(app, ui));
            });
        }
        (drawn, out)
    }

    /// 활성 표 (Windows 꼴·Linux 꼴): 머리는 값과 같은 쪽에서 시작하고 (LOG-1), 글자 사이는 14 다 (LOG-2 U-3).
    /// 위 끝을 넘는 목적지·인터페이스는 위 끝에서 줄이고 (U-31), 값 범위가 정해진 열은 가장 큰 값의 폭이다 (U-27).
    #[test]
    fn the_active_table_keeps_its_columns_14_apart() {
        for linux in [false, true] {
            let ctx = screen_ctx();
            let mode = if linux {
                PersistentMode::Profiles
            } else {
                PersistentMode::Registry
            };
            let mut app = test_app(&ctx, linux, mode);
            if linux {
                // 커널 종류·테이블이 붙어 유형 열의 위 끝을 넘는 행 (모든 테이블 보기).
                app.all_tables = true;
                app.notes[4].type_text = Some(t("type.unreachable").to_owned());
                app.notes[4].other_table = Some("a-table-name-long-enough-to-be-cut".into());
            }
            let (drawn, _) = draw_table(&ctx, &mut app, App::active_table);
            let n = 7;
            assert_eq!(drawn.headings.len(), n, "linux {linux}");
            for (i, values) in drawn.values.iter().enumerate().take(6) {
                assert_eq!(values.len(), app.routes.len(), "linux {linux}: column {i}");
            }
            // 인터페이스는 위 끝에서 줄였다. 목적지·게이트웨이는 값 범위가 정해진 열이라 위 끝(IPv6 최대 43자·39자)
            // 안에서 보이는 값의 폭이고 줄이지 않는다. 넷마스크·메트릭은 가장 큰 값의 폭이다.
            assert!(drawn.fixed[3].is_some(), "{:?}", drawn.fixed);
            assert!(
                drawn.fixed[0].is_none() && drawn.fixed[2].is_none(),
                "{:?}",
                drawn.fixed
            );
            let mut upper = (0.0, 0.0);
            pass(&ctx, |ui| {
                let mono = TextStyle::Monospace;
                upper = (
                    value_width(ui, &"0".repeat(DEST_MAX_CHARS), mono.clone()),
                    value_width(ui, &"0".repeat(GATEWAY_MAX_CHARS), mono),
                );
            });
            for r in &drawn.values[0] {
                assert!(
                    r.width() <= upper.0 + 0.5,
                    "destination {r:?} over {}",
                    upper.0
                );
            }
            for r in &drawn.values[2] {
                assert!(r.width() <= upper.1 + 0.5, "gateway {r:?} over {}", upper.1);
            }
            assert!(
                drawn.fixed[1].is_some() && drawn.fixed[4].is_some(),
                "{:?}",
                drawn.fixed
            );
            if linux {
                assert_eq!(
                    drawn.fixed[5],
                    Some(LINUX_TYPE_UPPER),
                    "the type column is cut"
                );
            } else {
                assert_eq!(drawn.values[6].len(), 1, "one persistent route");
            }
            assert_table_columns(&drawn_columns(&drawn));
        }
    }

    /// 최소 폭 760 에서 열 폭의 합이 창보다 넓으면 표가 가로로 스크롤한다: 머리는 값과 함께 움직이고 (LOG-1·2), 끝까지
    /// 밀면 끝 열의 머리가 창 안에 다 보인다. IPv4·IPv6 보기, 한·영, 두 OS 꼴 (U-27).
    #[test]
    fn the_active_table_scrolls_sideways_when_its_columns_are_wider_than_the_window() {
        let size = egui::vec2(760.0, 420.0);
        let mut scrolled_cases = 0;
        for linux in [false, true] {
            for lang in [Lang::Ko, Lang::En] {
                let _lang = i18n::test_lang(lang);
                for family in [FamilyFilter::V4, FamilyFilter::V6] {
                    let ctx = screen_ctx();
                    let mode = if linux {
                        PersistentMode::Profiles
                    } else {
                        PersistentMode::Registry
                    };
                    let mut app = test_app(&ctx, linux, mode);
                    app.family = family;
                    let case = format!("linux {linux} {lang:?} {family:?}");
                    let mut drawn = DrawnTable::default();
                    for _ in 0..4 {
                        pass_at(&ctx, size, |ui| {
                            egui::CentralPanel::default()
                                .show(ui, |ui| drawn = app.active_table(ui));
                        });
                    }
                    assert_table_columns(&drawn_columns(&drawn));
                    let first = drawn.headings[0];
                    let last = *drawn.headings.last().unwrap();
                    assert!(first.left() >= 0.0, "{case}: {first:?}");
                    if last.right() <= size.x {
                        continue; // 창에 다 들어간다: 스크롤이 없다.
                    }
                    scrolled_cases += 1;
                    // 표 위에서 오른쪽으로 끝까지 민다.
                    let at = first.center();
                    for _ in 0..3 {
                        let input = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                            events: vec![
                                egui::Event::PointerMoved(at),
                                egui::Event::MouseWheel {
                                    unit: egui::MouseWheelUnit::Point,
                                    delta: egui::vec2(-4000.0, 0.0),
                                    source: egui::MouseWheelSource::Wheel,
                                    phase: egui::TouchPhase::Move,
                                    modifiers: egui::Modifiers::NONE,
                                },
                            ],
                            ..Default::default()
                        };
                        let _ = ctx.run_ui(input, |ui| {
                            egui::CentralPanel::default()
                                .show(ui, |ui| drawn = app.active_table(ui));
                        });
                    }
                    let (moved, end) = (drawn.headings[0], *drawn.headings.last().unwrap());
                    assert!(
                        moved.left() < first.left(),
                        "{case}: the table did not move"
                    );
                    assert!(
                        end.right() <= size.x + 0.5,
                        "{case}: the last heading {end:?} is cut by the window after scrolling"
                    );
                    assert_table_columns(&drawn_columns(&drawn));
                }
            }
        }
        assert!(scrolled_cases > 0, "no case is wider than the window");
    }

    /// 영구 보기: 필터 줄 자리의 안내문은 위쪽에 맞춰 서고, 자리의 높이는 "필터 줄 높이와 안내문 글 높이 중 큰 값"을
    /// 넘지 않으며, 표(또는 프로필 목록)가 그 바로 아래에서 이어진다 (칠하지 않은 빈 영역이 없다). U-30.
    /// 760·1080 폭, 한·영, 두 OS 꼴.
    #[test]
    fn the_persistent_intro_sits_in_the_filter_slot_and_the_list_follows() {
        for linux in [false, true] {
            for lang in [Lang::Ko, Lang::En] {
                let _lang = i18n::test_lang(lang);
                for width in [760.0, 1080.0] {
                    let size = egui::vec2(width, 640.0);
                    let ctx = screen_ctx();
                    let mode = if linux {
                        PersistentMode::Profiles
                    } else {
                        PersistentMode::Registry
                    };
                    let mut app = test_app(&ctx, linux, mode);
                    let run = |app: &mut App| {
                        let mut bar = ToolbarDrawn::default();
                        let mut table = DrawnTable::default();
                        for _ in 0..4 {
                            pass_at(&ctx, size, |ui| {
                                egui::Panel::top("toolbar").show(ui, |ui| bar = app.toolbar(ui));
                                egui::CentralPanel::default().show(ui, |ui| {
                                    table = match app.tab {
                                        Tab::Active => app.active_table(ui),
                                        Tab::Persistent => app.persistent_table(ui),
                                    }
                                });
                            });
                        }
                        (bar, table)
                    };
                    let (active, _) = run(&mut app);
                    let slot = active.filter_bottom - active.filter_top;
                    app.tab = Tab::Persistent;
                    let (bar, table) = run(&mut app);
                    let at = format!("linux {linux} {lang:?} {width}");
                    let intro = bar.intro.unwrap_or_else(|| panic!("{at}: no intro"));
                    let height = bar.filter_bottom - bar.filter_top;
                    assert!(
                        height <= slot.max(intro.height()) + 0.5,
                        "{at}: the slot is {height} high, the filter row {slot}, the text {}",
                        intro.height()
                    );
                    assert!(
                        (intro.top() - bar.filter_top).abs() < 6.0,
                        "{at}: the text {intro:?} is not at the top of the slot {}",
                        bar.filter_top
                    );
                    if let Some(head) = table.headings.first() {
                        let gap = head.top() - bar.filter_bottom;
                        // 프로필 목록은 머리 위에 이름과 이름표·값 줄이 먼저 온다.
                        // (표 머리가 26 에서 28 로 커져 머리 글이 1 아래로 선다.)
                        let most = if linux { 142.0 } else { 26.0 };
                        assert!(
                            (0.0..=most).contains(&gap),
                            "{at}: the list starts {gap} below the slot"
                        );
                    }
                }
            }
        }
    }

    /// 영구 표 둘(Windows 레지스트리, Linux NM 프로필)도 LOG-1·LOG-2 를 지킨다.
    #[test]
    fn the_persistent_tables_keep_their_columns_14_apart() {
        let ctx = screen_ctx();
        let mut app = test_app(&ctx, false, PersistentMode::Registry);
        app.persistent.push(PersistentRoute {
            dest: "203.0.113.0".parse().unwrap(),
            mask: "255.255.255.128".parse().unwrap(),
            gateway: "192.0.2.1".parse().unwrap(),
            metric: -1,
            value_name: "203.0.113.0,255.255.255.128,192.0.2.1,-1".into(),
        });
        app.tab = Tab::Persistent;
        let (drawn, _) = draw_table(&ctx, &mut app, App::persistent_table);
        assert_eq!(drawn.headings.len(), 6);
        assert_eq!(drawn.values[0].len(), 2);
        assert_table_columns(&drawn_columns(&drawn));

        let ctx = screen_ctx();
        let mut app = test_app(&ctx, true, PersistentMode::Profiles);
        let entry =
            |dest: &str, prefix, gateway: Option<&str>, metric, table, attrs: &[(&str, &str)]| {
                PersistentEntry {
                    dest: dest.parse().unwrap(),
                    prefix_len: prefix,
                    gateway: gateway.map(|g| g.parse().unwrap()),
                    metric,
                    table,
                    attrs: attrs
                        .iter()
                        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                        .collect(),
                    group: "Office LAN".into(),
                    group_id: "uuid-1".into(),
                    id: format!("nm|uuid-1|{dest}"),
                    if_indexes: vec![1],
                }
            };
        app.groups = vec![PersistentGroup {
            name: "Office LAN".into(),
            storage: "/etc/NetworkManager/system-connections/Office LAN.nmconnection".into(),
            devices: vec!["eth0".into()],
            note: None,
            locked: None,
            entries: vec![
                entry(
                    "198.51.100.0",
                    24,
                    Some("192.0.2.254"),
                    Some(100),
                    None,
                    &[],
                ),
                entry(
                    "2001:db8:5::",
                    64,
                    None,
                    None,
                    Some(100),
                    &[("onlink", "true")],
                ),
                entry(
                    "2001:db8:1234:5678:9abc:def0:1234:5678",
                    128,
                    Some("2001:db8:1234:5678:9abc:def0:1234:1"),
                    Some(4_000_000_000),
                    None,
                    &[
                        ("lock-mtu", "true"),
                        ("initcwnd", "10"),
                        ("src", "2001:db8::10"),
                    ],
                ),
            ],
        }];
        app.pstate_loaded = true;
        app.tab = Tab::Persistent;
        let (drawn, _) = draw_table(&ctx, &mut app, App::persistent_table);
        assert_eq!(drawn.headings.len(), 6);
        assert_eq!(drawn.values[0].len(), 3);
        // 테이블·속성은 위 끝에서 줄였다. 목적지·게이트웨이는 값 범위가 정해진 열이라 줄이지 않는다 (U-27).
        assert!(drawn.fixed[3].is_some());
        assert!(drawn.fixed[0].is_none() && drawn.fixed[1].is_none());
        assert_table_columns(&drawn_columns(&drawn));
    }

    /// 고른 행은 옅은 강조 바탕과 왼쪽 막대(강조 글자색, 2 px)로 보이고, egui 의 진한 선택 채움은 쓰지 않는다
    /// (COL-2 U-1). 막대는 바탕과 3:1 이상이다.
    #[test]
    fn a_selected_row_has_a_faint_background_and_a_bar() {
        let ctx = screen_ctx();
        let mut app = test_app(&ctx, false, PersistentMode::Registry);
        let key = app.routes[1].key();
        app.selected.select_only(key);
        let (_, out) = draw_table(&ctx, &mut app, App::active_table);
        let pal = worker_ui::theme::palette(
            &ctx.style_of(egui::Theme::Light).visuals,
            theme::ROUTE_ACCENT,
        );
        let rects: Vec<egui::epaint::RectShape> = shapes(&out)
            .into_iter()
            .filter_map(|s| match s {
                egui::Shape::Rect(r) => Some(r),
                _ => None,
            })
            .collect();
        let bars: Vec<_> = rects
            .iter()
            .filter(|r| r.fill == pal.accent_text && (r.rect.width() - 2.0).abs() < 0.01)
            .collect();
        assert_eq!(bars.len(), 1, "one bar");
        assert!(
            (bars[0].rect.height() - ROW_HEIGHT).abs() < 4.0,
            "{:?}",
            bars[0].rect
        );
        assert!(
            rects.iter().any(|r| r.fill == pal.accent_soft),
            "faint background"
        );
        assert!(
            !rects.iter().any(|r| r.fill == pal.accent_fill),
            "no strong selection fill"
        );
        assert!(contrast_ratio(pal.accent_text, pal.accent_soft) >= 3.0);
    }

    /// 도구 줄: 아이콘·글자 버튼, 글자 버튼, 토글 버튼의 높이가 같고, 보기를 바꿔도 도구 줄의 높이(줄 수)가 같다
    /// (TBR-1 U-30·U-38). 두 OS 꼴 모두.
    #[test]
    fn toolbar_buttons_are_one_height_and_the_bar_keeps_its_rows() {
        for linux in [false, true] {
            let mode = if linux {
                PersistentMode::Profiles
            } else {
                PersistentMode::Registry
            };
            let mut bottoms = Vec::new();
            // 같은 창에서 보기를 바꾼다 (영구 보기는 필터 줄 자리에 안내문을 둔다).
            let ctx = screen_ctx();
            let mut app = test_app(&ctx, linux, mode);
            for tab in [Tab::Active, Tab::Persistent] {
                app.tab = tab;
                let mut drawn = ToolbarDrawn::default();
                let mut bottom = 0.0;
                // 도구 줄은 지난 프레임의 묶음 크기로 자리를 잡는다.
                for _ in 0..4 {
                    pass(&ctx, |ui| {
                        egui::Panel::top("toolbar").show(ui, |ui| {
                            drawn = app.toolbar(ui);
                            bottom = ui.min_rect().bottom();
                        });
                    });
                }
                // 새로 고침, 새 라우트, 편집, 삭제, 자동 새로 고침, 설정, 정보. 활성 보기는 필터 토글이 더 있다.
                let filters = if linux { 2 } else { 1 };
                let want = 7 + if tab == Tab::Active { filters } else { 0 };
                assert_eq!(drawn.buttons.len(), want, "linux {linux}");
                let h = drawn.buttons[0].height();
                for (i, b) in drawn.buttons.iter().enumerate() {
                    assert!(
                        (b.height() - h).abs() < 0.01,
                        "linux {linux}: button {i} is {}, not {h}",
                        b.height()
                    );
                }
                bottoms.push(bottom);
            }
            assert!(bottoms[1] >= bottoms[0] - 0.5, "linux {linux}: {bottoms:?}");
        }
    }

    /// 대화 창 (새 라우트, 라우트 삭제 확인): 버튼 줄은 [취소][기본] 이 오른쪽 끝에 있고 (BTN-3), 기본 버튼은
    /// 강조색 채움이다 (BTN-1·2).
    #[test]
    fn dialogs_put_cancel_before_the_accent_filled_primary_button() {
        let ctx = screen_ctx();
        let pal = worker_ui::theme::palette(
            &ctx.style_of(egui::Theme::Light).visuals,
            theme::ROUTE_ACCENT,
        );
        let mut app = test_app(&ctx, false, PersistentMode::Registry);
        type Open = fn(&mut App);
        let cases: [(&str, Open); 3] = [
            ("new route", |app| app.form = Some(RouteForm::new())),
            ("delete one", |app| {
                app.confirm = Some(Confirm::DeleteRoutes(vec![app.routes[1].clone()]))
            }),
            ("delete many", |app| {
                app.confirm = Some(Confirm::DeleteRoutes(app.routes.clone()))
            }),
        ];
        for (case, open) in cases {
            open(&mut app);
            let mut drawn = None;
            let mut out = pass(&ctx, |_| {});
            for _ in 0..3 {
                out = pass(&ctx, |ui| {
                    drawn = app
                        .form_dialog(ui.ctx())
                        .or_else(|| app.confirm_dialog(ui.ctx()));
                });
            }
            let d = drawn.unwrap_or_else(|| panic!("{case}: the dialog is open"));
            assert!(
                d.cancel.right() <= d.primary.left(),
                "{case}: cancel {:?} is not left of primary {:?}",
                d.cancel,
                d.primary
            );
            assert!(
                (d.cancel.center().y - d.primary.center().y).abs() < 0.5,
                "{case}: one row"
            );
            assert!(
                d.primary.right() <= d.window.right()
                    && d.window.right() - d.primary.right()
                        < worker_ui::card::CARD_PADDING as f32 + 4.0,
                "{case}: primary {:?} at the right of {:?}",
                d.primary,
                d.window
            );
            let filled = shapes(&out).into_iter().any(|s| match s {
                egui::Shape::Rect(r) => {
                    r.fill == pal.primary_fill && r.rect.contains(d.primary.center())
                }
                _ => false,
            });
            assert!(filled, "{case}: the primary button has the accent fill");
            app.form = None;
            app.confirm = None;
        }
    }

    /// 최소 폭 760 과 처음 폭 1080, 한·영, 두 OS 꼴에서 도구 줄과 필터 줄은 묶음 단위로 줄을 바꿔 (TBR-1) 버튼·
    /// 세그먼트·검색 칸이 서로 겹치지 않고 창 밖으로 잘리지 않는다 (SPC-1). 같은 창 폭이면 활성·영구 보기의 줄 수와
    /// 도구 줄 높이가 같다 (U-30, U-38). 영구 라우트 수는 두 자리로 둔다.
    #[test]
    fn the_toolbar_wraps_by_groups_and_keeps_its_rows_across_views() {
        for linux in [false, true] {
            for lang in [Lang::Ko, Lang::En] {
                let _lang = i18n::test_lang(lang);
                for width in [760.0, 1080.0] {
                    let size = egui::vec2(width, 420.0);
                    let mut per_view = Vec::new();
                    // 같은 창에서 보기를 바꾼다 (필터 줄 자리의 높이를 활성 보기에서 기억한다).
                    let ctx = screen_ctx();
                    let mode = if linux {
                        PersistentMode::Profiles
                    } else {
                        PersistentMode::Registry
                    };
                    let mut app = test_app(&ctx, linux, mode);
                    let p = app.persistent[0].clone();
                    app.persistent = vec![p; 18];
                    for tab in [Tab::Active, Tab::Persistent] {
                        app.tab = tab;
                        let mut drawn = ToolbarDrawn::default();
                        let mut bottom = 0.0;
                        for _ in 0..4 {
                            pass_at(&ctx, size, |ui| {
                                egui::Panel::top("toolbar").show(ui, |ui| {
                                    drawn = app.toolbar(ui);
                                    bottom = ui.min_rect().bottom();
                                });
                            });
                        }
                        let case =
                            format!("linux {linux} {lang:?} {width} view {}", tab == Tab::Active);
                        let all: Vec<Rect> =
                            drawn.buttons.iter().chain(&drawn.items).copied().collect();
                        for (i, a) in all.iter().enumerate() {
                            assert!(
                                a.left() >= 0.0 && a.right() <= width,
                                "{case}: item {i} {a:?} is cut by the window"
                            );
                            for (j, b) in all.iter().enumerate().skip(i + 1) {
                                assert!(
                                    a.intersect(*b).area() < 0.5,
                                    "{case}: items {i} {a:?} and {j} {b:?} overlap"
                                );
                            }
                        }
                        per_view.push((
                            drawn.bar_rows,
                            drawn.filter_rows,
                            drawn.filter_top,
                            bottom,
                            case,
                        ));
                    }
                    // 영구 보기는 필터 줄 자리에 안내문을 둔다: 도구 줄 줄 수와 그 자리의 시작 y 가 같다. 안내문이
                    // 꺾여 더 높아지는 것은 괜찮으나 활성 보기보다 낮아지지는 않는다 (U-30, U-38).
                    let (a, b) = (&per_view[0], &per_view[1]);
                    assert_eq!((a.0, a.1), (b.0, b.1), "{} / {}: rows", a.4, b.4);
                    assert!(
                        (a.2 - b.2).abs() < 0.5,
                        "{} / {}: the filter slot starts at {} / {}",
                        a.4,
                        b.4,
                        a.2,
                        b.2
                    );
                    assert!(
                        b.3 >= a.3 - 0.5,
                        "{} / {}: the slot is shorter ({} / {})",
                        a.4,
                        b.4,
                        a.3,
                        b.3
                    );
                }
            }
        }
    }

    /// 검색 칸은 어느 폭·언어에서도 정한 폭으로 그려진다 (크레이트 toolbar 의 첫 프레임 폭 0 에 줄지 않는다).
    #[test]
    fn the_search_field_keeps_its_width() {
        for lang in [Lang::Ko, Lang::En] {
            let _lang = i18n::test_lang(lang);
            for width in [760.0, 1080.0] {
                let ctx = screen_ctx();
                let mut app = test_app(&ctx, true, PersistentMode::Profiles);
                let mut drawn = ToolbarDrawn::default();
                for _ in 0..4 {
                    pass_at(&ctx, egui::vec2(width, 420.0), |ui| {
                        egui::Panel::top("toolbar").show(ui, |ui| {
                            drawn = app.toolbar(ui);
                        });
                    });
                }
                assert!(
                    drawn.items.iter().any(|r| r.width() >= SEARCH_W - 0.5),
                    "{lang:?} {width}: no item as wide as the search field"
                );
                assert!(
                    drawn.items.iter().all(|r| r.width() > 30.0),
                    "{lang:?} {width}: an item is squeezed {:?}",
                    drawn.items
                );
            }
        }
    }

    /// 되돌릴 수 없거나 다른 라우트에 미치는 결과의 안내는 경고 글자색으로 그려진다 (활성 라우트도 삭제됨, 다시 생기지
    /// 않음, 영구 라우트도 함께 삭제됨). 활성 라우트가 바뀌지 않는다는 사실 안내는 경고가 아니다. 한·영.
    #[test]
    fn irreversible_or_spreading_results_are_drawn_as_warnings() {
        /// 확인 창을 그리고 `text` 가 든 글의 색들을 돌려준다 (경고 색은 따로 돌려준다).
        fn colours_of(
            ctx: &egui::Context,
            app: &mut App,
            confirm: Confirm,
            text: &str,
        ) -> (Vec<egui::Color32>, egui::Color32) {
            app.confirm = Some(confirm);
            let mut warn = egui::Color32::PLACEHOLDER;
            let mut out = None;
            for _ in 0..6 {
                out = Some(pass(ctx, |ui| {
                    warn = palette_of(ui).warn_text;
                    app.confirm_dialog(ui.ctx());
                }));
            }
            let mut found = Vec::new();
            for clipped in &out.unwrap().shapes {
                let mut stack = vec![&clipped.shape];
                while let Some(shape) = stack.pop() {
                    match shape {
                        egui::Shape::Vec(v) => stack.extend(v),
                        egui::Shape::Text(t) if t.galley.text().contains(text) => {
                            found.extend(t.galley.job.sections.iter().map(|s| s.format.color));
                        }
                        _ => {}
                    }
                }
            }
            app.confirm = None;
            pass(ctx, |ui| {
                app.confirm_dialog(ui.ctx());
            });
            (found, warn)
        }
        let entry = |if_indexes: Vec<u32>| PersistentEntry {
            dest: "203.0.113.0".parse().unwrap(),
            prefix_len: 24,
            gateway: None,
            metric: None,
            table: None,
            attrs: Vec::new(),
            group: "Office LAN".into(),
            group_id: "uuid-1".into(),
            id: "nm|uuid-1|203.0.113.0".into(),
            if_indexes,
        };
        for lang in [Lang::Ko, Lang::En] {
            let _lang = i18n::test_lang(lang);
            // 그 라우트가 다시 생기지 않는다 (Linux, 정적·수동).
            let ctx = screen_ctx();
            let mut app = test_app(&ctx, true, PersistentMode::Profiles);
            let manual = route("10.9.0.0", 16, RouteKind::Static);
            let text = tn("confirm.comeback_manual", 1, &[]);
            let (found, warn) =
                colours_of(&ctx, &mut app, Confirm::DeleteRoutes(vec![manual]), &text);
            assert!(
                !found.is_empty() && found.iter().all(|c| *c == warn),
                "{lang:?} comeback_manual"
            );
            // 활성 라우트도 삭제된다 / 활성 라우트는 바뀌지 않는다.
            let active = t("confirm.profile_delete_active");
            let (found, warn) = colours_of(
                &ctx,
                &mut app,
                Confirm::ProfileEntry(entry(vec![1])),
                active,
            );
            assert!(
                !found.is_empty() && found.iter().all(|c| *c == warn),
                "{lang:?} profile_delete_active"
            );
            let inactive = t("confirm.profile_delete_inactive");
            let (found, warn) = colours_of(
                &ctx,
                &mut app,
                Confirm::ProfileEntry(entry(Vec::new())),
                inactive,
            );
            assert!(
                !found.is_empty() && found.iter().all(|c| *c != warn),
                "{lang:?} profile_delete_inactive"
            );
            // 영구 라우트도 함께 삭제된다 (Windows).
            let ctx = screen_ctx();
            let mut app = test_app(&ctx, false, PersistentMode::Registry);
            let persistent: Vec<Route> = app
                .routes
                .iter()
                .filter(|r| app.is_persistent(r))
                .cloned()
                .collect();
            assert!(!persistent.is_empty());
            let text = tn("confirm.also_registry", persistent.len(), &[]);
            let (found, warn) =
                colours_of(&ctx, &mut app, Confirm::DeleteRoutes(persistent), &text);
            assert!(
                !found.is_empty() && found.iter().all(|c| *c == warn),
                "{lang:?} also_registry"
            );
        }
    }

    /// 원문 표기(proto kernel) 경고는 문구가 아니라 사전 키로 가른다: 번역이 바뀌어도 같다.
    #[test]
    fn raw_comeback_warning_is_chosen_by_key() {
        let text = String::from("anything");
        assert!(matches!(
            comeback_note("confirm.comeback_kernel", text.clone(), true),
            Note::WarningRaw(_)
        ));
        assert!(matches!(
            comeback_note("confirm.comeback_leased", "proto kernel".into(), true),
            Note::Warning(_)
        ));
        assert!(matches!(
            comeback_note("confirm.comeback_manual", text, false),
            Note::Hint(_)
        ));
        let routes = [route("10.0.0.0", 24, RouteKind::System)];
        let refs: Vec<&Route> = routes.iter().collect();
        assert_eq!(comeback_entries(&refs)[0].0, "confirm.comeback_kernel");
    }

    /// "삭제 (N)" 은 선택이 여럿인 활성 보기에서만 넓어지지만 자리는 늘 가장 넓은 꼴로 잡혀, 줄이 꺾이는 경계
    /// 폭에서도 두 보기의 도구 줄 줄 수가 같다 (U-30, U-38).
    #[test]
    fn the_delete_button_keeps_its_room_at_every_width() {
        for linux in [false, true] {
            for lang in [Lang::Ko, Lang::En] {
                let _lang = i18n::test_lang(lang);
                let mode = if linux {
                    PersistentMode::Profiles
                } else {
                    PersistentMode::Registry
                };
                let mut width = 760.0;
                while width <= 1200.0 {
                    let size = egui::vec2(width, 420.0);
                    let mut rows = Vec::new();
                    for tab in [Tab::Active, Tab::Persistent] {
                        let ctx = screen_ctx();
                        let mut app = test_app(&ctx, linux, mode);
                        app.tab = tab;
                        if tab == Tab::Active {
                            let keys: Vec<RouteKey> = app.routes.iter().map(Route::key).collect();
                            app.selected.select_all(&keys);
                        }
                        let mut drawn = ToolbarDrawn::default();
                        for _ in 0..4 {
                            pass_at(&ctx, size, |ui| {
                                egui::Panel::top("toolbar").show(ui, |ui| {
                                    drawn = app.toolbar(ui);
                                });
                            });
                        }
                        rows.push(drawn.bar_rows);
                    }
                    assert_eq!(
                        rows[0], rows[1],
                        "linux {linux} {lang:?} width {width}: rows differ between views"
                    );
                    width += 10.0;
                }
            }
        }
    }

    /// NetworkManager 가 없으면(영구 라우트 없음) 보기 세그먼트는 숨지 않고 두 칸 그대로 그려진다 (U-15).
    #[test]
    fn the_view_segment_stays_when_persistent_routes_are_unavailable() {
        let _lang = i18n::test_lang(Lang::En);
        let mut drawn = Vec::new();
        for persistent in [true, false] {
            let ctx = screen_ctx();
            let mut app = test_app(&ctx, true, PersistentMode::Profiles);
            app.caps.persistent = persistent;
            let mut out = ToolbarDrawn::default();
            for _ in 0..4 {
                pass_at(&ctx, egui::vec2(1080.0, 420.0), |ui| {
                    egui::Panel::top("toolbar").show(ui, |ui| {
                        out = app.toolbar(ui);
                    });
                });
            }
            drawn.push(out.items.len());
        }
        assert_eq!(drawn[0], drawn[1], "the view segment is drawn either way");
    }

    /// 높이 420 의 앱 창(최소 크기)에서 대화 창은 앱 창 안에 들고 가장자리와 16 떨어진다. 넘치는 내용은 본문이
    /// 스크롤하고, 스크롤하지 않으면 내용이 본문 안에 다 든다. 내용은 창 폭을 넘지 않고, [취소][기본] 은 창 안에서
    /// 본문 아래에 있어 가려지지 않는다 (WIN-1, SPC-2 U-5, 크레이트 `Dialog`). 글꼴 높이가 다른 OS 를 생각해 글자
    /// 크기를 1.0·1.3 배로 본다. 정보 창, 설정 창, 새 라우트 창(두 OS 꼴), 여러 라우트 삭제 확인 창.
    #[test]
    fn dialogs_fit_a_small_app_window() {
        type Open = fn(&mut App);
        let cases: [(&str, bool, Open); 5] = [
            ("about", false, |app| app.about_open = true),
            ("settings", false, |app| app.settings_open = true),
            ("new route", false, |app| app.form = Some(RouteForm::new())),
            ("new route linux", true, |app| {
                let mut form = RouteForm::new();
                form.persistent = true;
                app.form = Some(form);
            }),
            ("delete many", false, |app| {
                let mut routes = app.routes.clone();
                routes.extend(app.routes.clone());
                routes.extend(app.routes.clone());
                routes.extend(app.routes.clone());
                app.confirm = Some(Confirm::DeleteRoutes(routes));
            }),
        ];
        for lang in [Lang::Ko, Lang::En] {
            let _lang = i18n::test_lang(lang);
            for size in [egui::vec2(760.0, 420.0), egui::vec2(1080.0, 420.0)] {
                for scale in [1.0_f32, 1.3] {
                    for (case, linux, open) in cases {
                        let ctx = screen_ctx();
                        ctx.all_styles_mut(|s| {
                            for font in s.text_styles.values_mut() {
                                font.size *= scale;
                            }
                        });
                        let mode = if linux {
                            PersistentMode::Profiles
                        } else {
                            PersistentMode::Registry
                        };
                        let mut app = test_app(&ctx, linux, mode);
                        open(&mut app);
                        let mut drawn = None;
                        let mut out = None;
                        for _ in 0..6 {
                            out = Some(pass_at(&ctx, size, |ui| {
                                let c = ui.ctx().clone();
                                drawn = app
                                    .about_dialog(&c)
                                    .or_else(|| app.settings_dialog(&c))
                                    .or_else(|| app.form_dialog(&c))
                                    .or_else(|| app.confirm_dialog(&c));
                            }));
                        }
                        let d = drawn.unwrap_or_else(|| panic!("{case}: open"));
                        let w = d.window;
                        let at = format!("{lang:?} {size:?} x{scale} {case}");
                        let margin = worker_ui::dialog::DIALOG_SCREEN_MARGIN;
                        let tol = 0.5;
                        // 실제로 그려진 글자 도형은 (자른 영역과 겹친 보이는 부분이) 앱 창 가장자리에서 16 안쪽이다.
                        // 창의 rect 만 재면 내용이 창 밖에 그려지는 것을 놓친다.
                        let inside = Rect::from_min_max(
                            egui::pos2(margin - tol, margin - tol),
                            egui::pos2(size.x - margin + tol, size.y - margin + tol),
                        );
                        let mut texts = 0;
                        for clipped in &out.expect("a pass").shapes {
                            let mut flat = Vec::new();
                            let mut stack = vec![&clipped.shape];
                            while let Some(shape) = stack.pop() {
                                match shape {
                                    egui::Shape::Vec(v) => stack.extend(v),
                                    other => flat.push(other),
                                }
                            }
                            for shape in flat {
                                if let egui::Shape::Text(text) = shape {
                                    let seen =
                                        text.visual_bounding_rect().intersect(clipped.clip_rect);
                                    if seen.is_positive() {
                                        texts += 1;
                                        assert!(
                                            inside.contains_rect(seen),
                                            "{at}: text {:?} is drawn at {seen:?} outside the app window with {margin} around",
                                            text.galley.text()
                                        );
                                    }
                                }
                            }
                        }
                        assert!(texts > 0, "{at}: no text was drawn");
                        assert!(
                            w.top() >= margin - tol
                                && w.bottom() <= size.y - margin + tol
                                && w.left() >= margin - tol
                                && w.right() <= size.x - margin + tol,
                            "{at}: {w:?} is not inside the app window with {margin} around"
                        );
                        // 테두리에서 글자까지의 안쪽 왼쪽 여백은 U-5 값(7) 이상이다 (크레이트 `Dialog` 의 여백).
                        assert!(
                            d.content.left() - w.left() >= 7.0 - tol,
                            "{at}: the left margin is {}",
                            d.content.left() - w.left()
                        );
                        if d.scrolls {
                            assert!(
                                d.body.height() < d.content.height(),
                                "{at}: scrolls but the content fits"
                            );
                        } else {
                            assert!(
                                d.content.bottom() <= d.body.bottom() + tol,
                                "{at}: the content {:?} runs out of the body {:?} without scrolling",
                                d.content,
                                d.body
                            );
                        }
                        assert!(
                            d.content.right() <= d.body.right() + tol,
                            "{at}: the content {:?} is wider than the body {:?}",
                            d.content,
                            d.body
                        );
                        assert!(
                            d.body.bottom() <= w.bottom() + tol,
                            "{at}: the body {:?} is below the window {w:?}",
                            d.body
                        );
                        if d.primary.is_positive() {
                            for (name, b) in [("primary", d.primary), ("cancel", d.cancel)] {
                                assert!(
                                    w.contains_rect(b) && b.top() >= d.body.bottom() - tol,
                                    "{at}: {name} {b:?} is covered or outside {w:?} (body {:?})",
                                    d.body
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- RULES 6 (종이 느낌) 시험 ----

    /// 글자 도형의 (글, 실제 글자색, 글꼴 종류): 구역에 색을 따로 정하지 않았으면 도형의 기본색이다.
    fn text_runs(out: &egui::FullOutput) -> Vec<(String, egui::Color32, egui::FontFamily)> {
        let mut found = Vec::new();
        for s in shapes(out) {
            if let egui::Shape::Text(t) = s {
                for section in &t.galley.job.sections {
                    let color = if section.format.color == egui::Color32::PLACEHOLDER {
                        t.override_text_color.unwrap_or(t.fallback_color)
                    } else {
                        section.format.color
                    };
                    found.push((
                        t.galley.job.text[section.byte_range.start.0..section.byte_range.end.0]
                            .to_owned(),
                        color,
                        section.format.font_id.family.clone(),
                    ));
                }
            }
        }
        found
    }

    /// 창이 열려 있는 동안 가림막이 뒤를 어둡게 하는 유일한 것이다: 큰 사각형 가운데 가림막 색은 하나이고 나머지(판 바탕)는
    /// 모두 불투명이다. 뿌리 `Ui` 를 끄면 판 바탕이 반투명이 되어 이 시험이 깨진다. 밝은·어두운 테마.
    #[test]
    fn the_scrim_is_the_only_shade_behind_an_open_card() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            for settings in [false, true] {
                let ctx = screen_ctx();
                ctx.set_theme(theme);
                let mut app = test_app(&ctx, false, PersistentMode::Registry);
                if settings {
                    app.settings_open = true;
                } else {
                    app.about_open = true;
                }
                let mut out = None;
                // 가림막이 다 나타날 만큼 여러 번.
                for _ in 0..60 {
                    out = Some(pass_at(&ctx, egui::vec2(1200.0, 760.0), |ui| app.show(ui)));
                }
                let large: Vec<egui::Color32> = shapes(&out.unwrap())
                    .into_iter()
                    .filter_map(|s| match s {
                        egui::Shape::Rect(r)
                            if r.rect.width() >= 1000.0 && r.rect.height() >= 30.0 =>
                        {
                            Some(r.fill)
                        }
                        _ => None,
                    })
                    .collect();
                let scrim = worker_ui::card::scrim_color(&ctx);
                let at = format!("{theme:?} settings {settings}: {large:?}");
                assert_eq!(large.iter().filter(|c| **c == scrim).count(), 1, "{at}");
                let panels: Vec<_> = large.iter().filter(|c| **c != scrim).collect();
                assert!(panels.len() >= 3, "toolbar, status bar, table area: {at}");
                // 완전히 투명한 칠(표 영역의 덮개)은 어둡게 하지 않는다. 나머지 판 바탕은 모두 불투명이다.
                let panels: Vec<_> = panels.into_iter().filter(|c| c.a() != 0).collect();
                assert!(panels.len() >= 3, "toolbar, status bar, table area: {at}");
                assert!(panels.iter().all(|c| c.a() == 255), "opaque panels: {at}");
            }
        }
    }

    /// 표의 값은 강한 글자색이고 이름표(머리)·본문은 아니다. 연결이 끊긴 인터페이스의 행은 흐린 글 그대로다.
    /// 버튼 글은 굵은(Semibold) 글꼴이고 표 값은 보통 굵기다.
    #[test]
    fn table_values_are_strong_and_button_labels_semibold() {
        let semibold = egui::FontFamily::Name(worker_ui::fonts::SEMIBOLD_FAMILY.into());
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = screen_ctx();
            ctx.set_theme(theme);
            let strong = ctx.style_of(theme).visuals.strong_text_color();
            let weak = ctx.style_of(theme).visuals.weak_text_color();
            let mut app = test_app(&ctx, false, PersistentMode::Registry);
            // 두 번째 인터페이스의 라우트(메트릭 열의 값)는 연결이 끊긴 행으로 보이게 한다.
            app.interfaces[1].connected = false;
            app.show_disconnected = true;
            let mut out = None;
            for _ in 0..6 {
                out = Some(pass(&ctx, |ui| app.show(ui)));
            }
            let runs = text_runs(&out.unwrap());
            let find = |text: &str| {
                runs.iter()
                    .find(|(t, ..)| t.contains(text))
                    .unwrap_or_else(|| panic!("{theme:?}: no text {text:?}"))
            };
            // 연결된 행의 값.
            assert_eq!(find("198.51.100.0").1, strong, "{theme:?}: value");
            assert_ne!(find("198.51.100.0").2, semibold, "{theme:?}: value weight");
            // 끊긴 인터페이스의 행.
            assert_eq!(find("2001:db8::").1, weak, "{theme:?}: disconnected value");
            // 버튼 글: 굵은 글꼴.
            for key in [
                "toolbar.btn_refresh",
                "toolbar.btn_new_route",
                "toolbar.btn_settings",
                "toolbar.btn_about",
            ] {
                assert_eq!(find(t(key)).2, semibold, "{theme:?}: {key}");
            }
        }
    }

    /// 연결이 끊긴 인터페이스의 행 글(흐린 글)은 표의 바탕(판 바탕, 줄무늬 행)과 4.5:1 이상이다 (1.4.3). 두 테마.
    /// 선택한 끊긴 행은 보통 글자색이라 선택 바탕 위에서도 4.5:1 이상이다. 정보 창 링크 색도 카드 위에서 4.5:1 이상.
    #[test]
    fn disconnected_rows_keep_their_contrast() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = screen_ctx();
            let v = ctx.style_of(theme).visuals.clone();
            let pal = worker_ui::theme::palette(&v, theme::ROUTE_ACCENT);
            let stripe = pal.surface.blend(v.faint_bg_color);
            for (name, bg) in [("surface", pal.surface), ("stripe", stripe)] {
                let ratio = contrast_ratio(v.weak_text_color(), bg);
                assert!(ratio >= 4.5, "{theme:?} {name}: {ratio:.2}");
            }
            let selected = pal.accent_soft;
            let ratio = contrast_ratio(pal.text_normal, selected);
            println!("{theme:?} selected disconnected {ratio:.2}");
            assert!(ratio >= 4.5, "{theme:?} selected: {ratio:.2}");
            let link = contrast_ratio(v.hyperlink_color, pal.surface);
            println!("{theme:?} link on card {link:.2}");
            assert!(link >= 4.5, "{theme:?} link: {link:.2}");
        }
    }

    /// 도구 줄·상태 줄 띠의 높이: 상태 줄은 한 줄 글 + 위아래 여백(STATUS_HEIGHT), 도구 줄은 두 줄(버튼 줄과 필터 줄)이고
    /// 그 높이는 필터 줄의 검색 칸(34)을 포함한다.
    #[test]
    fn the_bands_keep_their_heights() {
        let ctx = screen_ctx();
        let mut app = test_app(&ctx, false, PersistentMode::Registry);
        let size = egui::vec2(1080.0, 640.0);
        let mut out = None;
        for _ in 0..4 {
            out = Some(pass_at(&ctx, size, |ui| app.show(ui)));
        }
        let (mut toolbar, mut status) = (0.0_f32, 0.0_f32);
        for s in shapes(&out.unwrap()) {
            if let egui::Shape::Rect(r) = s
                && r.rect.width() >= size.x - 1.0
            {
                if r.rect.min.y < 1.0 && r.rect.height() < 300.0 {
                    toolbar = r.rect.height();
                } else if r.rect.min.y > size.y * 0.7 {
                    status = r.rect.height();
                }
            }
        }
        assert!(
            (status - worker_ui::theme::STATUS_HEIGHT).abs() <= 1.0,
            "status band {status}"
        );
        // 두 줄: 띠 여백 2×8 + 버튼 줄 30 + 필터 줄 34 + 줄 사이. 줄 사이는 글꼴의 줄 높이를 따르므로 OS 마다 다르다:
        // Windows(Segoe UI·맑은 고딕) 89, Linux(Noto Sans CJK) 90.5 (크대리 Linux 시험).
        let expected = if cfg!(windows) { 89.0 } else { 90.5 };
        assert!((toolbar - expected).abs() <= 0.6, "toolbar band {toolbar}");
    }

    /// 표 행: 쌓는 간격은 정확히 24 (행 사이 틈 없음, LOG-6), 같은 행의 고정폭·보통 글꼴 칸은 세로 가운데가 같다.
    /// 세 표(활성, 영구 레지스트리, 영구 프로필).
    #[test]
    fn table_rows_are_24_apart_and_cells_share_a_centre() {
        for linux in [false, true] {
            let ctx = screen_ctx();
            let mode = if linux {
                PersistentMode::Profiles
            } else {
                PersistentMode::Registry
            };
            let mut app = test_app(&ctx, linux, mode);
            for i in 0..10u32 {
                app.routes.push(gw_route(
                    &format!("10.0.{i}.0"),
                    24,
                    Some("192.0.2.254"),
                    1,
                    10 + i,
                    RouteKind::Static,
                ));
                app.persistent.push(PersistentRoute {
                    dest: format!("10.1.{i}.0").parse().unwrap(),
                    mask: "255.255.255.0".parse().unwrap(),
                    gateway: "192.0.2.254".parse().unwrap(),
                    metric: 10,
                    value_name: format!("v{i}"),
                });
            }
            app.notes = vec![RouteNotes::default(); app.routes.len()];
            let mut tables = Vec::new();
            let (d, out) = draw_table(&ctx, &mut app, App::active_table);
            tables.push(("active", d, out));
            if !linux {
                let (d, out) = draw_table(&ctx, &mut app, App::persistent_table);
                tables.push(("registry", d, out));
            }
            for (name, d, out) in tables {
                let mono = 0;
                let rows = d.values[mono].len();
                assert!(rows >= 5, "{name}: {rows} rows");
                // 활성 표는 24, 행마다 [삭제] 버튼이 있는 영구 표는 32 (버튼 26, 이웃 버튼 사이 6).
                let want = if name == "active" {
                    ROW_HEIGHT
                } else {
                    BUTTON_ROW_HEIGHT
                };
                for r in 1..rows {
                    let pitch = d.values[mono][r].center().y - d.values[mono][r - 1].center().y;
                    assert!(
                        (pitch - want).abs() < 0.6,
                        "{name} linux {linux}: pitch {pitch}"
                    );
                }
                if name != "active" {
                    let mut buttons: Vec<Rect> = shapes(&out)
                        .into_iter()
                        .filter_map(|s| match s {
                            egui::Shape::Rect(r)
                                if (r.rect.height() - ROW_BUTTON_HEIGHT).abs() < 1.0
                                    && r.rect.width() > 30.0 =>
                            {
                                Some(r.rect)
                            }
                            _ => None,
                        })
                        .collect();
                    buttons.sort_by(|a, b| a.top().total_cmp(&b.top()));
                    assert!(buttons.len() >= 5, "{name}: {} buttons", buttons.len());
                    for w in buttons.windows(2) {
                        let gap = w[1].top() - w[0].bottom();
                        assert!(gap >= 6.0 - 0.01, "{name}: buttons {gap} apart");
                    }
                }
                // 같은 행의 두 글꼴의 글자 모양(잉크) 가운데 (표 머리 아래의 숫자와 점만으로 된 글: 넷마스크, 메트릭).
                // "/"·":" 는 줄 아래로 내려가 잉크 가운데를 끌어내리므로 뺀다 (Linux Noto 에서 1.5 로 잘못 잼).
                let body_top = d.headings[0].bottom();
                let mut inks = Vec::new();
                for s in shapes(&out) {
                    if let egui::Shape::Text(t) = s {
                        let fam = t.galley.job.sections[0].format.font_id.family.clone();
                        let row = t.galley.rect.translate(t.pos.to_vec2());
                        let text = t.galley.text();
                        let digits = !text.is_empty()
                            && text.chars().all(|c| c.is_ascii_digit() || c == '.');
                        if row.center().y > body_top + 3.0 && digits {
                            let mono = fam == egui::FontFamily::Monospace;
                            inks.push((mono, row.center().y, t.visual_bounding_rect().center().y));
                        }
                    }
                }
                let mut compared = 0;
                for &(_, row_y, ink) in inks.iter().filter(|i| i.0) {
                    let plain = inks
                        .iter()
                        .filter(|i| !i.0 && (i.1 - row_y).abs() < 12.0)
                        .min_by(|a, b| (a.1 - row_y).abs().total_cmp(&(b.1 - row_y).abs()));
                    if let Some(&(_, _, plain_ink)) = plain {
                        compared += 1;
                        assert!(
                            (ink - plain_ink).abs() <= 1.0,
                            "{name} linux {linux}: mono ink {ink} vs plain {plain_ink}"
                        );
                    }
                }
                assert!(compared >= 5, "{name} linux {linux}: {compared}");
            }
        }
    }
}
