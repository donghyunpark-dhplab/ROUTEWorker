//! egui 기반 UI.

use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_extras::{Column, TableBuilder};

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

pub const APP_TITLE: &str = text::APP_NAME;
/// 창 아이콘과 "정보" 대화 상자에 쓰는 앱 아이콘 (256px).
pub const APP_ICON_PNG: &[u8] = include_bytes!("../assets/routeworker-icon-256.png");
/// "정보" 대화 상자의 회사 로고 (밝은 배경용 가로형). 색·비율을 바꾸지 말 것 (브랜드 규칙).
const COMPANY_LOGO_PNG: &[u8] = include_bytes!("../assets/dhplab-logo-horizontal-640.png");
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
const ROW_HEIGHT: f32 = 24.0;
const COLOR_OK: egui::Color32 = egui::Color32::from_rgb(0x2e, 0x9e, 0x5b);
const COLOR_ERR: egui::Color32 = egui::Color32::from_rgb(0xd6, 0x45, 0x45);
const COLOR_WARN: egui::Color32 = egui::Color32::from_rgb(0xd9, 0x8a, 0x1f);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Active,
    Persistent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
    about_open: bool,
    /// "정보" 대화 상자를 처음 열 때 만든다: (앱 아이콘, 회사 로고).
    about_textures: Option<(egui::TextureHandle, egui::TextureHandle)>,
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

/// 실패 문구: 인증 취소는 안내(경고색), 그 밖에는 오류(빨강). 종류로 가린다(문구의 글자로 가리지 않는다).
/// 원문(도우미의 영어 문구 등)이 있으면 툴팁에만 보인다.
fn error_label(ui: &mut egui::Ui, e: &Error) {
    let response = if e.is_auth_canceled() {
        icons::label(ui, Icon::TriangleAlert, COLOR_WARN, e.message())
    } else {
        icons::label(ui, Icon::CircleX, COLOR_ERR, e.message())
    };
    if let Some(detail) = e.detail() {
        response.on_hover_text(detail);
    }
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
fn linux_comeback_notes(routes: &[&Route]) -> Vec<(String, bool)> {
    let count = |f: &dyn Fn(RouteKind) -> bool| routes.iter().filter(|r| f(r.kind)).count();
    let kernel = count(&|k| k == RouteKind::System);
    let leased = count(&|k| matches!(k, RouteKind::Dhcp | RouteKind::RouterAdvert));
    let manual = count(&|k| matches!(k, RouteKind::Static | RouteKind::Manual));
    let other = routes.len() - kernel - leased - manual;
    [
        (kernel, "confirm.comeback_kernel", true),
        (leased, "confirm.comeback_leased", true),
        (other, "confirm.comeback_other", true),
        (manual, "confirm.comeback_manual", false),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, key, warn)| (tn(key, n, &[]), warn))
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
        icons::install(&cc.egui_ctx);
        // 화면 언어는 처음 문구를 만들기 전에 정한다 (설정, 없으면 OS 언어).
        let settings = settings::load();
        i18n::set_lang(lang_of(settings.lang));
        let mut app = Self {
            caps: platform::caps(),
            elevated: platform::is_elevated(),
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
            ctx: cc.egui_ctx.clone(),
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
            about_open: false,
            about_textures: None,
            settings_open: false,
            settings,
            status: None,
        };
        app.refresh();
        app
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

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let refresh = t("toolbar.btn_refresh");
            if ui
                .button((icons::rich(Icon::RefreshCw), refresh))
                .on_hover_text(shortcut_tip(refresh, text::KEY_F5))
                .clicked()
            {
                self.refresh();
                self.status = Some(Ok(t("status.refreshed").to_owned()));
            }
            ui.separator();

            let hint = self.no_edit_hint();
            let can_edit = self.can_edit();
            if ui
                .add_enabled(
                    can_edit,
                    egui::Button::new((icons::rich(Icon::Plus), t("toolbar.btn_new_route"))),
                )
                .on_disabled_hover_text(hint)
                .clicked()
            {
                self.form = Some(RouteForm::new());
            }
            let selected = self.selected_routes();
            let edit_block = match selected.as_slice() {
                [r] => self.edit_block(r),
                _ => None,
            };
            if ui
                .add_enabled(
                    can_edit && selected.len() == 1 && edit_block.is_none(),
                    egui::Button::new((icons::rich(Icon::Pencil), t("common.btn_edit"))),
                )
                .on_disabled_hover_text(match (can_edit, &edit_block) {
                    (false, _) => hint.to_owned(),
                    (true, Some(reason)) => reason.clone(),
                    (true, None) => t("toolbar.no_single_selection").to_owned(),
                })
                .clicked()
                && let Some(r) = selected.first()
            {
                self.open_edit(r);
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
            if ui
                .add_enabled(
                    can_edit && !selected.is_empty() && delete_block.is_none(),
                    egui::Button::new((icons::rich(Icon::Trash), delete_label)),
                )
                .on_hover_text(shortcut_tip(t("common.btn_delete"), text::KEY_DELETE))
                .on_disabled_hover_text(match (can_edit, &delete_block) {
                    (false, _) => hint.to_owned(),
                    (true, Some(block)) => Self::delete_block_tip(block),
                    (true, None) => t("toolbar.no_selection").to_owned(),
                })
                .clicked()
            {
                self.confirm = Some(Confirm::DeleteRoutes(selected));
            }

            ui.separator();
            ui.selectable_value(&mut self.tab, Tab::Active, t("toolbar.view_active"));
            if self.caps.persistent {
                let count = self.persistent_count();
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Persistent,
                    tf("toolbar.view_persistent", &[("count", &count.to_string())]),
                );
            }

            // 오른쪽 끝: [설정][정보] (SockWorker 와 같은 자리, 정보가 맨 끝).
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(t("toolbar.btn_about"))
                    .on_hover_text(tf("toolbar.about_tip", &[("app", text::APP_NAME)]))
                    .clicked()
                {
                    self.about_open = true;
                }
                if ui
                    .button(t("toolbar.btn_settings"))
                    .on_hover_text(tf("toolbar.settings_tip", &[("app", text::APP_NAME)]))
                    .clicked()
                {
                    self.settings_open = true;
                }
                ui.separator();
                ui.checkbox(&mut self.auto_refresh, t("toolbar.btn_auto_refresh"));
            });
        });
        ui.add_space(4.0);

        if self.tab == Tab::Active {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.family, FamilyFilter::V4, text::IPV4);
                ui.selectable_value(&mut self.family, FamilyFilter::V6, text::IPV6);
                ui.selectable_value(&mut self.family, FamilyFilter::All, t("filter.family_all"));
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text((icons::rich(Icon::Search), t("filter.search_hint")))
                        .desired_width(220.0),
                );
                ui.separator();
                ui.checkbox(
                    &mut self.show_disconnected,
                    t("filter.btn_show_disconnected"),
                )
                .on_hover_text(t(match self.caps.command_style {
                    CommandStyle::Windows => "filter.show_disconnected_tip_windows",
                    CommandStyle::IpRoute => "filter.show_disconnected_tip_linux",
                }));
                if self.caps.route_filters {
                    ui.separator();
                    ui.selectable_value(&mut self.all_tables, false, t("filter.table_main"))
                        .on_hover_text(t("filter.table_main_tip"));
                    ui.selectable_value(&mut self.all_tables, true, t("filter.table_all"))
                        .on_hover_text(t("filter.table_all_tip"));
                    ui.separator();
                    ui.checkbox(&mut self.hide_link_local, t("filter.btn_hide_link_local"))
                        .on_hover_text(t("filter.hide_link_local_tip"));
                }
            });
            ui.add_space(4.0);
        }

        if !self.elevated {
            let banner = self.read_only_banner();
            let relaunch = self.caps.edit_mode == EditMode::RelaunchElevated;
            ui.horizontal(|ui| {
                icons::label(ui, Icon::TriangleAlert, COLOR_WARN, banner);
                if relaunch
                    && ui
                        .button((icons::rich(Icon::Shield), t("banner.btn_restart_admin")))
                        .clicked()
                {
                    match platform::relaunch_elevated() {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.status = Some(Err(e)),
                    }
                }
            });
            ui.add_space(4.0);
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            match &self.status {
                // 작업 스레드에서 변경 중 (Linux). Windows 는 화면 스레드에서 바로 끝나므로 보이지 않는다.
                _ if self.busy.is_some() => {
                    ui.spinner();
                    ui.label(self.busy_text().unwrap_or_default());
                }
                Some(Ok(msg)) => {
                    icons::label(ui, Icon::CircleCheck, COLOR_OK, msg);
                }
                Some(Err(e)) => error_label(ui, e),
                None => {
                    ui.weak(t("status.ready"));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(self.status_counts());
            });
        });
    }

    /// 상태 표시줄 오른쪽: "[선택 N개 · ]M개 중 K개 표시 · [영구 N개 · ]권한" (항목 구분 " · ", STS-1).
    fn status_counts(&self) -> String {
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
        items.push(self.edit_mode_text().to_owned());
        items.join(text::SEP)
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

    fn header_cell(&mut self, ui: &mut egui::Ui, label: &str, column: SortColumn) {
        // 정렬 방향: 위/아래 화살표. 정렬 중인 열에만 붙는다.
        let text = egui::RichText::new(label).strong();
        let button = if self.sort == column {
            let arrow = if self.sort_ascending {
                Icon::ArrowUp
            } else {
                Icon::ArrowDown
            };
            egui::Button::new((text, icons::rich(arrow).strong()))
        } else {
            egui::Button::new(text)
        };
        if ui.add(button.frame(false)).clicked() {
            if self.sort == column {
                self.sort_ascending = !self.sort_ascending;
            } else {
                self.sort = column;
                self.sort_ascending = true;
            }
        }
    }

    fn active_table(&mut self, ui: &mut egui::Ui) {
        let visible = self.visible_routes();
        let keys: Vec<RouteKey> = visible.iter().map(|&i| self.routes[i].key()).collect();
        // 사라졌거나 필터에 가려진 라우트는 선택에서 뺀다.
        self.selected.retain(|k| keys.contains(k));

        let mut action: Option<RowAction> = None;
        let elevated = self.can_edit();
        let modifiers = ui.input(|i| i.modifiers);
        let interface_metric = self.caps.interface_metric;
        let show_persistent = self.caps.persistent;

        // 행 클릭이 라벨의 텍스트 선택에 가로채이지 않게 한다.
        ui.style_mut().interaction.selectable_labels = false;

        let mut table = TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::initial(230.0).at_least(120.0).clip(true))
            .column(Column::initial(130.0).at_least(80.0).clip(true))
            .column(Column::initial(200.0).at_least(100.0).clip(true))
            .column(Column::initial(200.0).at_least(100.0).clip(true))
            .column(Column::initial(70.0).at_least(50.0));
        // 마지막 열(영구, 없으면 유형)이 남은 폭을 차지한다.
        table = if show_persistent {
            table
                .column(Column::initial(70.0).at_least(50.0))
                .column(Column::remainder().at_least(50.0))
        } else {
            table.column(Column::remainder().at_least(50.0))
        };
        table
            .min_scrolled_height(0.0)
            .header(ROW_HEIGHT + 2.0, |mut header| {
                header.col(|ui| {
                    self.header_cell(ui, t("table.col_destination"), SortColumn::Dest);
                });
                header.col(|ui| {
                    ui.strong(t("table.col_netmask"));
                });
                header.col(|ui| self.header_cell(ui, t("table.col_gateway"), SortColumn::Gateway));
                header.col(|ui| {
                    self.header_cell(ui, t("table.col_interface"), SortColumn::Interface);
                });
                header.col(|ui| self.header_cell(ui, t("table.col_metric"), SortColumn::Metric));
                header.col(|ui| self.header_cell(ui, t("table.col_type"), SortColumn::Kind));
                if show_persistent {
                    header.col(|ui| {
                        self.header_cell(ui, t("table.col_persistent"), SortColumn::Persistent);
                    });
                }
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, visible.len(), |mut row| {
                    let index = visible[row.index()];
                    let r = &self.routes[index];
                    let notes = &self.notes[index];
                    let key = &keys[row.index()];
                    let connected = self.route_connected(index);
                    row.set_selected(self.selected.contains(key));

                    // 연결이 끊긴 인터페이스의 라우트는 행 전체를 흐리게 표시한다.
                    let cell = |value: String, monospace: bool| {
                        let mut value = egui::RichText::new(value);
                        if monospace {
                            value = value.monospace();
                        }
                        if !connected {
                            value = value.weak();
                        }
                        value
                    };

                    row.col(|ui| {
                        ui.label(cell(r.dest_text(), true));
                    });
                    row.col(|ui| {
                        ui.label(cell(r.mask_text(), true));
                    });
                    row.col(|ui| {
                        if !notes.hops.is_empty() {
                            // 다중 경로 (Linux): nexthop 은 툴팁으로.
                            let multipath = tf(
                                "table.multipath",
                                &[("count", &notes.hops.len().to_string())],
                            );
                            ui.label(cell(multipath, false))
                                .on_hover_text(self.hops_text(&notes.hops));
                        } else if let (Some(id), true) = (notes.nhid, r.is_on_link()) {
                            ui.label(cell(format!("{} {id}", text::NHID), true));
                        } else if notes.type_text.is_some() && r.is_on_link() {
                            // blackhole 등 (Linux): 게이트웨이가 없다.
                            ui.weak(text::EMPTY);
                        } else if r.is_on_link() {
                            // 게이트웨이를 거치지 않는 라우트. 링크 연결 상태와는 무관하다.
                            ui.weak(text::ON_LINK).on_hover_text(t("table.on_link_tip"));
                        } else {
                            ui.label(cell(r.next_hop.to_string(), true));
                        }
                    });
                    row.col(|ui| {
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
                        if connected {
                            ui.label(name);
                        } else {
                            ui.weak(tf("table.disconnected", &[("name", &name)]));
                        }
                    });
                    row.col(|ui| {
                        if interface_metric {
                            let effective = self.effective_metric(r);
                            ui.label(cell(effective.to_string(), false))
                                .on_hover_text(tf(
                                    "table.metric_tip",
                                    &[
                                        ("route", &r.metric.to_string()),
                                        ("interface", &(effective - r.metric).to_string()),
                                    ],
                                ));
                        } else {
                            ui.label(cell(r.metric.to_string(), false));
                        }
                    });
                    row.col(|ui| {
                        let mut parts = vec![r.kind_text()];
                        if let Some(kind) = &notes.type_text {
                            parts.push(kind.clone());
                        }
                        if let Some(table) = &notes.other_table {
                            parts.push(tf("table.table_name", &[("table", table)]));
                        }
                        ui.label(cell(parts.join(text::SEP), false));
                    });
                    if show_persistent {
                        row.col(|ui| {
                            if self.is_persistent(r) {
                                icons::label(ui, Icon::Check, COLOR_OK, t("table.persistent_yes"));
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
                        // 선택되지 않은 행에서 메뉴를 열면 그 행 하나만 대상이 된다.
                        let count = if self.selected.contains(key) {
                            self.selected.len()
                        } else {
                            1
                        };
                        // 메뉴의 대상: 선택된 행이면 선택 전체, 아니면 이 행 하나.
                        let delete_block = if self.selected.contains(key) {
                            self.delete_block(&self.selected_routes())
                        } else {
                            self.delete_block(std::slice::from_ref(r))
                        };
                        let mut edit = ui.add_enabled(
                            elevated && count == 1 && notes.no_edit.is_none(),
                            egui::Button::new((icons::rich(Icon::Pencil), t("common.btn_edit"))),
                        );
                        // 막힌 이유는 Linux 에만 있다 (Windows 는 툴팁 없음, 그대로).
                        if let Some(reason) = &notes.no_edit {
                            edit = edit.on_disabled_hover_text(reason);
                        }
                        if edit.clicked() {
                            action = Some(RowAction::Edit(r.clone()));
                            ui.close();
                        }
                        let delete_label = if count > 1 {
                            tf("menu.btn_delete_selected", &[("count", &count.to_string())])
                        } else {
                            t("common.btn_delete").to_owned()
                        };
                        let mut delete = ui.add_enabled(
                            elevated && delete_block.is_none(),
                            egui::Button::new((icons::rich(Icon::Trash), delete_label)),
                        );
                        if let Some(block) = &delete_block {
                            delete = delete.on_disabled_hover_text(Self::delete_block_tip(block));
                        }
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
                        if ui.button((icons::rich(Icon::Copy), copy_label)).clicked() {
                            action = Some(RowAction::CopySelected);
                            ui.close();
                        }
                    });
                });
            });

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
    }

    fn persistent_table(&mut self, ui: &mut egui::Ui) {
        if self.caps.persistent_mode == PersistentMode::Profiles {
            self.profiles_table(ui);
            return;
        }
        ui.weak(t("persistent.registry_intro"));
        ui.add_space(6.0);
        if self.persistent.is_empty() {
            ui.label(t("persistent.registry_empty"));
            return;
        }

        let mut delete: Option<PersistentRoute> = None;
        let elevated = self.can_edit();
        let hint = self.no_edit_hint();
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::initial(180.0).at_least(100.0))
            .column(Column::initial(160.0).at_least(100.0))
            .column(Column::initial(180.0).at_least(100.0))
            .column(Column::initial(80.0).at_least(50.0))
            .column(Column::initial(90.0).at_least(60.0))
            .column(Column::remainder().at_least(60.0))
            .min_scrolled_height(0.0)
            .header(ROW_HEIGHT + 2.0, |mut header| {
                for title in [
                    t("table.col_destination"),
                    t("table.col_netmask"),
                    t("table.col_gateway"),
                    t("table.col_metric"),
                    t("persistent.col_status"),
                    "",
                ] {
                    header.col(|ui| {
                        ui.strong(title);
                    });
                }
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, self.persistent.len(), |mut row| {
                    let p = &self.persistent[row.index()];
                    let active = self.routes.iter().any(|r| {
                        r.dest == IpAddr::V4(p.dest)
                            && model::prefix_to_mask_v4(r.prefix_len) == p.mask
                            && r.next_hop == IpAddr::V4(p.gateway)
                    });
                    row.col(|ui| {
                        ui.monospace(p.dest.to_string());
                    });
                    row.col(|ui| {
                        ui.monospace(p.mask.to_string());
                    });
                    row.col(|ui| {
                        ui.monospace(p.gateway.to_string());
                    });
                    row.col(|ui| {
                        ui.label(if p.metric < 0 {
                            t("persistent.metric_default").to_owned()
                        } else {
                            p.metric.to_string()
                        });
                    });
                    row.col(|ui| {
                        if active {
                            ui.colored_label(COLOR_OK, t("persistent.state_active"));
                        } else {
                            ui.weak(t("persistent.state_inactive"));
                        }
                    });
                    row.col(|ui| {
                        if ui
                            .add_enabled(
                                elevated,
                                egui::Button::new((
                                    icons::rich(Icon::Trash),
                                    t("common.btn_delete"),
                                )),
                            )
                            .on_disabled_hover_text(hint)
                            .clicked()
                        {
                            delete = Some(p.clone());
                        }
                    });
                });
            });

        if let Some(p) = delete {
            self.confirm = Some(Confirm::DeletePersistent(p));
        }
    }

    /// 프로필 방식(Linux NM)의 영구 탭: NM 연결 프로필별로 묶어 저장 위치·활성 인터페이스와 함께 보인다.
    fn profiles_table(&mut self, ui: &mut egui::Ui) {
        ui.weak(t("persistent.nm_intro"));
        if let Some(error) = &self.pstate_error {
            icons::label(ui, Icon::CircleX, COLOR_ERR, error);
        }
        ui.add_space(6.0);
        if self.groups.is_empty() {
            ui.label(t(if self.pstate_loaded {
                "persistent.nm_empty"
            } else {
                "persistent.nm_loading"
            }));
            return;
        }

        let mut delete: Option<PersistentEntry> = None;
        let can_edit = self.can_edit();
        let hint = self.no_edit_hint();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (gi, group) in self.groups.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.strong(&group.name);
                        ui.weak("·");
                        if group.devices.is_empty() {
                            ui.weak(t("persistent.group_no_interface"));
                        } else {
                            ui.label(tn(
                                "persistent.group_interfaces",
                                group.devices.len(),
                                &[("interfaces", &group.devices.join(", "))],
                            ));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.weak(t("persistent.storage"));
                        // 파일 경로는 고정폭, "메모리 전용" 같은 문구는 보통 글꼴.
                        if group.storage.starts_with('/') {
                            ui.monospace(&group.storage);
                        } else {
                            ui.label(&group.storage);
                        }
                    });
                    for note in group.note.iter().chain(&group.locked) {
                        icons::label(ui, Icon::TriangleAlert, COLOR_WARN, note);
                    }
                    ui.add_space(2.0);
                    ui.push_id(("nm_profile", gi), |ui| {
                        TableBuilder::new(ui)
                            .striped(true)
                            .resizable(true)
                            .vscroll(false)
                            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                            .column(Column::initial(230.0).at_least(120.0).clip(true))
                            .column(Column::initial(200.0).at_least(100.0).clip(true))
                            .column(Column::initial(80.0).at_least(50.0))
                            .column(Column::initial(160.0).at_least(80.0).clip(true))
                            .column(Column::initial(90.0).at_least(60.0))
                            .column(Column::remainder().at_least(60.0))
                            .header(ROW_HEIGHT + 2.0, |mut header| {
                                for title in [
                                    t("table.col_destination"),
                                    t("table.col_gateway"),
                                    t("table.col_metric"),
                                    t("persistent.col_table_attrs"),
                                    t("persistent.col_status"),
                                    "",
                                ] {
                                    header.col(|ui| {
                                        ui.strong(title);
                                    });
                                }
                            })
                            .body(|body| {
                                body.rows(ROW_HEIGHT, group.entries.len(), |mut row| {
                                    let e = &group.entries[row.index()];
                                    let active =
                                        self.routes.iter().any(|r| platform::entry_matches(e, r));
                                    row.col(|ui| {
                                        ui.monospace(e.dest_text());
                                    });
                                    row.col(|ui| match e.gateway {
                                        Some(gw) => {
                                            ui.monospace(gw.to_string());
                                        }
                                        None => {
                                            ui.weak(text::ON_LINK)
                                                .on_hover_text(t("table.on_link_tip"));
                                        }
                                    });
                                    row.col(|ui| match e.metric {
                                        Some(m) => {
                                            ui.label(m.to_string());
                                        }
                                        None => {
                                            ui.label(t("persistent.metric_default"))
                                                .on_hover_text(t("persistent.metric_default_tip"));
                                        }
                                    });
                                    row.col(|ui| {
                                        let mut parts: Vec<String> = Vec::new();
                                        if let Some(table) = e.table {
                                            parts.push(tf(
                                                "table.table_name",
                                                &[("table", &table.to_string())],
                                            ));
                                        }
                                        parts.extend(
                                            e.attrs.iter().map(|(k, v)| format!("{k}={v}")),
                                        );
                                        if parts.is_empty() {
                                            ui.weak(text::EMPTY);
                                        } else {
                                            ui.label(parts.join(text::SEP));
                                        }
                                    });
                                    row.col(|ui| {
                                        if active {
                                            ui.colored_label(
                                                COLOR_OK,
                                                t("persistent.state_active"),
                                            );
                                        } else {
                                            ui.weak(t("persistent.state_inactive"));
                                        }
                                    });
                                    row.col(|ui| {
                                        let mut button = ui.add_enabled(
                                            can_edit && group.locked.is_none(),
                                            egui::Button::new((
                                                icons::rich(Icon::Trash),
                                                t("common.btn_delete"),
                                            )),
                                        );
                                        button = match &group.locked {
                                            Some(reason) => button.on_disabled_hover_text(reason),
                                            None => button.on_disabled_hover_text(hint),
                                        };
                                        if button.clicked() {
                                            delete = Some(e.clone());
                                        }
                                    });
                                });
                            });
                    });
                    ui.add_space(12.0);
                }
            });

        if let Some(e) = delete {
            self.confirm = Some(Confirm::ProfileEntry(e));
        }
    }

    fn form_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;

        let modal = egui::Modal::new(egui::Id::unique("route_form")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(t(if form.editing.is_some() {
                "form.title_edit"
            } else {
                "form.title_new"
            }));
            ui.add_space(8.0);

            egui::Grid::new("route_form_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(t("form.destination"));
                    ui.add(
                        egui::TextEdit::singleline(&mut form.dest)
                            .hint_text(t("form.destination_hint"))
                            .desired_width(300.0),
                    );
                    ui.end_row();

                    ui.label(t("form.netmask"));
                    ui.add(
                        egui::TextEdit::singleline(&mut form.mask)
                            .hint_text(t("form.netmask_hint"))
                            .desired_width(300.0),
                    );
                    ui.end_row();

                    ui.label(t("form.gateway"));
                    ui.add(
                        egui::TextEdit::singleline(&mut form.gateway)
                            .hint_text(t("form.gateway_hint"))
                            .desired_width(300.0),
                    );
                    ui.end_row();

                    ui.label(t("form.interface"));
                    let selected_text = match form.if_index {
                        None => t("form.interface_auto").to_owned(),
                        Some(index) => self
                            .interface(index)
                            .map_or_else(|| format!("#{index}"), Interface::label),
                    };
                    egui::ComboBox::from_id_salt("route_form_iface")
                        .selected_text(selected_text)
                        .width(308.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut form.if_index, None, t("form.interface_auto"));
                            for iface in &self.interfaces {
                                ui.selectable_value(
                                    &mut form.if_index,
                                    Some(iface.index),
                                    iface.label(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(t("form.metric"));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut form.metric).range(0..=self.caps.max_metric),
                        );
                        if self.caps.interface_metric {
                            ui.weak(t("form.metric_effective_note"));
                        }
                    });
                    ui.end_row();

                    if self.caps.persistent {
                        ui.label(t("form.persistent"));
                        ui.checkbox(
                            &mut form.persistent,
                            t(match self.caps.persistent_mode {
                                PersistentMode::Registry => "form.persistent_check_registry",
                                PersistentMode::Profiles => "form.persistent_check_nm",
                            }),
                        );
                        ui.end_row();
                    }
                });

            ui.add_space(8.0);
            // 입력이 어떻게 해석되는지 미리 보여 준다.
            let mut blocked = false;
            match form.build(&self.interfaces, self.caps.persistent_mode) {
                Ok(spec) => {
                    let gateway = spec
                        .gateway
                        .map_or_else(|| text::ON_LINK_LOWER.to_owned(), |g| g.to_string());
                    ui.weak(tf(
                        "form.preview",
                        &[
                            ("target", &format!("{}/{}", spec.dest, spec.prefix_len)),
                            ("gateway", &gateway),
                            ("interface", &self.interface_name(spec.if_index)),
                        ],
                    ));
                    if !self.caps.interface_metric && spec.dest.is_ipv6() && spec.metric == 0 {
                        ui.weak(t("form.ipv6_metric_zero"));
                    }
                    if self.caps.persistent_mode == PersistentMode::Profiles && form.persistent {
                        // NM 프로필에 저장 (Linux): 어느 프로필에 들어가는지, 새 파일, Reapply 의 부작용.
                        let check = platform::persistent_add_check(&self.pstate, &spec);
                        if let Some(reason) = &check.blocked {
                            blocked = true;
                            icons::label(ui, Icon::CircleX, COLOR_ERR, reason);
                        }
                        if let Some(target) = &check.target {
                            ui.weak(target);
                        }
                        for warning in &check.warnings {
                            icons::label(ui, Icon::TriangleAlert, COLOR_WARN, warning);
                        }
                    } else if let Some(warning) = platform::add_route_warning(&self.pstate, &spec) {
                        // "지금만" 추가·편집 (Linux: NM 이 관리하는 인터페이스면 NM 이 지울 수 있다).
                        icons::label(ui, Icon::TriangleAlert, COLOR_WARN, warning);
                    }
                }
                Err(e) if !form.dest.trim().is_empty() => {
                    ui.colored_label(COLOR_WARN, e);
                }
                Err(_) => {}
            }
            if let Some(error) = &form.error {
                error_label(ui, error);
            }

            ui.add_space(10.0);
            let busy = self.busy_text();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("common.btn_cancel")).clicked() {
                    cancel = true;
                }
                let label = t(if form.editing.is_some() {
                    "form.btn_apply"
                } else {
                    "form.btn_add"
                });
                // 변경 중(Linux 작업 스레드)이거나 영구 저장을 할 수 없으면 끈다. Windows 는 언제나 켜져 있다.
                if ui
                    .add_enabled(busy.is_none() && !blocked, egui::Button::new(label))
                    .clicked()
                {
                    submit = true;
                }
                if let Some(text) = &busy {
                    ui.label(text);
                    ui.spinner();
                }
            });
        });

        // 닫아도 이미 시작한 변경은 끝까지 가고, 결과는 상태 표시줄에 보인다.
        if cancel || modal.should_close() {
            return;
        }
        self.form = Some(form);
        if submit {
            self.submit_form();
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        let mut yes = false;
        let mut no = false;

        let modal = egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.set_width(520.0);
            match &confirm {
                Confirm::DeleteRoutes(routes) => {
                    if let [r] = routes.as_slice() {
                        ui.heading(t("confirm.delete_title"));
                        ui.add_space(8.0);
                        ui.label(t("confirm.delete_question"));
                        ui.monospace(self.route_summary(r));
                    } else {
                        let count = routes.len().to_string();
                        ui.heading(tf("confirm.delete_many_title", &[("count", &count)]));
                        ui.add_space(8.0);
                        ui.label(tf("confirm.delete_many_question", &[("count", &count)]));
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for r in routes {
                                    ui.monospace(self.route_summary(r));
                                }
                            });
                    }

                    let persistent = routes.iter().filter(|r| self.is_persistent(r)).count();
                    if persistent > 0 {
                        ui.add_space(6.0);
                        ui.label(tn(
                            match self.caps.persistent_mode {
                                PersistentMode::Registry => "confirm.also_registry",
                                PersistentMode::Profiles => "confirm.also_profile",
                            },
                            persistent,
                            &[],
                        ));
                    }
                    if routes.iter().any(Route::is_default) {
                        ui.add_space(6.0);
                        icons::label(
                            ui,
                            Icon::TriangleAlert,
                            COLOR_WARN,
                            t("confirm.default_route_warning"),
                        );
                    }
                    match self.caps.persistent_mode {
                        PersistentMode::Registry => {
                            let automatic = routes.iter().filter(|r| !r.is_static()).count();
                            if automatic > 0 {
                                ui.add_space(6.0);
                                icons::label(
                                    ui,
                                    Icon::TriangleAlert,
                                    COLOR_WARN,
                                    tn("confirm.automatic_warning", automatic, &[]),
                                );
                            }
                        }
                        PersistentMode::Profiles => {
                            // Linux: 다시 생기는지는 라우트를 만든 곳(proto)에 따라 다르다.
                            let pending: Vec<&Route> =
                                routes.iter().filter(|r| !self.is_persistent(r)).collect();
                            for (note, warn) in linux_comeback_notes(&pending) {
                                ui.add_space(6.0);
                                if warn {
                                    icons::label(ui, Icon::TriangleAlert, COLOR_WARN, note);
                                } else {
                                    ui.weak(note);
                                }
                            }
                        }
                    }
                }
                Confirm::DeletePersistent(p) => {
                    ui.heading(t("confirm.persistent_delete_title"));
                    ui.add_space(8.0);
                    ui.label(t("confirm.registry_delete_question"));
                    ui.monospace(format!(
                        "{} {} {}  →  {}",
                        p.dest,
                        text::MASK,
                        p.mask,
                        p.gateway
                    ));
                    ui.weak(t("confirm.registry_delete_note"));
                }
                Confirm::ProfileEntry(e) => {
                    ui.heading(t("confirm.persistent_delete_title"));
                    ui.add_space(8.0);
                    ui.label(tf(
                        "confirm.profile_delete_question",
                        &[("profile", &e.group)],
                    ));
                    ui.monospace(e.summary());
                    // Windows 와 달리 활성 라우트도 지워진다 (Reapply, docs/LINUX.md 6절).
                    ui.weak(t(if e.if_indexes.is_empty() {
                        "confirm.profile_delete_inactive"
                    } else {
                        "confirm.profile_delete_active"
                    }));
                }
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("common.btn_cancel")).clicked() {
                    no = true;
                }
                // 변경 중(Linux 작업 스레드)에는 끈다. Windows 는 언제나 켜져 있다.
                if ui
                    .add_enabled(
                        self.busy.is_none(),
                        egui::Button::new(t("common.btn_delete")),
                    )
                    .clicked()
                {
                    yes = true;
                }
            });
        });

        if yes {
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
                    platform::persistent_remove(std::slice::from_ref(&e))
                        .map(|()| tf("result.persistent_deleted", &[("target", &e.dest_text())]))
                }),
            };
            self.start_job(false, job);
        } else if !(no || modal.should_close()) {
            self.confirm = Some(confirm);
        }
    }

    fn about_dialog(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let (icon, logo) = self
            .about_textures
            .get_or_insert_with(|| {
                (
                    load_png_texture(ctx, "app_icon", APP_ICON_PNG),
                    load_png_texture(ctx, "company_logo", COMPANY_LOGO_PNG),
                )
            })
            .clone();
        let mut close = false;

        let modal = egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.add(egui::Image::new((icon.id(), egui::vec2(72.0, 72.0))));
                ui.add_space(6.0);
                ui.heading(APP_TITLE);
                ui.label(tf(
                    "about.version",
                    &[("version", env!("CARGO_PKG_VERSION"))],
                ));
                ui.add_space(6.0);
                ui.label(tf("about.description", &[("os", self.caps.os_name)]));
                ui.add_space(14.0);
                ui.separator();
                // 로고 여백: 마크 높이의 1/4 이상 (브랜드 규칙). 최소 폭 140px.
                ui.add_space(14.0);
                let w = 180.0;
                let [lw, lh] = logo.size();
                ui.add(egui::Image::new((
                    logo.id(),
                    egui::vec2(w, w * lh as f32 / lw as f32),
                )));
                ui.add_space(14.0);
                ui.label(text::PUBLISHER);
                ui.weak(text::COPYRIGHT);
                ui.weak(t("about.license"));
                // 서드파티 라이선스 고지 (용어: GLOSSARY G-33). 파일이 없으면 흐리게 두고 그렇다고 적는다.
                let notices = notices_path();
                let resp = ui
                    .add_enabled(notices.is_some(), egui::Link::new(t("about.third_party")))
                    .on_hover_text(NOTICES_FILE)
                    .on_disabled_hover_text(notices_missing_text());
                if notices.is_none() {
                    ui.weak(notices_missing_text());
                }
                if resp.clicked()
                    && let Some(p) = notices
                    && let Err(e) = open_file(p)
                {
                    let op = tf("op.open_notices", &[("file", NOTICES_FILE)]);
                    self.status = Some(Err(Error::failed(tf(
                        "error.op_failed",
                        &[("op", &op), ("reason", &e.to_string())],
                    ))));
                }
                ui.add_space(6.0);
                ui.hyperlink_to(
                    tf("about.product_page", &[("app", text::APP_NAME)]),
                    t("about.product_url"),
                );
                ui.hyperlink_to(text::WEBSITE_LABEL, WEBSITE_URL);
                ui.hyperlink_to(t("about.repository"), REPO_URL);
            });
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("common.btn_close")).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.about_open = false;
        }
    }

    /// 설정 창 (SockWorker 설정 창과 같은 방식): 화면 언어. 고르면 바로 바뀌고 설정 파일에 남는다.
    fn settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let before = self.settings.lang;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("settings")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(t("settings.title"));
            ui.add_space(8.0);
            egui::Grid::new("settings_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(t("settings.lang"));
                    egui::ComboBox::from_id_salt("settings_lang")
                        .selected_text(lang_setting_name(self.settings.lang))
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for v in LangSetting::ALL {
                                ui.selectable_value(
                                    &mut self.settings.lang,
                                    v,
                                    lang_setting_name(v),
                                );
                            }
                        });
                    ui.end_row();
                });
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("common.btn_close")).clicked() {
                    close = true;
                }
            });
        });
        if self.settings.lang != before {
            self.language_changed();
        }
        if close || modal.should_close() {
            self.settings_open = false;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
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

        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(3.0);
            self.status_bar(ui);
            ui.add_space(3.0);
        });
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Active => self.active_table(ui),
            Tab::Persistent => self.persistent_table(ui),
        });

        self.form_dialog(&ctx);
        self.confirm_dialog(&ctx);
        self.about_dialog(&ctx);
        self.settings_dialog(&ctx);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod container_tests;

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(notes[3].0.contains("정적·수동") && notes[3].0.contains("2개") && !notes[3].1);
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
            failed("영구 항목을 지웠습니다 · x 실패")
        );
        let canceled = after_partial(
            "error.persistent_removed_but",
            Error::canceled(t("error.auth_canceled")),
            "error.persistent_removed_canceled",
        );
        assert!(canceled.is_auth_canceled());
        assert_eq!(
            canceled,
            "영구 항목을 지웠습니다 · 인증을 취소해 지금 쓸 라우트는 추가하지 않았습니다"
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
            "영구 라우트로 저장했습니다 · 인증을 취소해 기존 라우트는 지우지 않았습니다"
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
            "Delete (Delete)"
        );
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
}
