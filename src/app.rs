//! egui 기반 UI.

use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::icons::{self, Icon};
use crate::model::{self, Interface, PersistentRoute, Route, RouteKey, RouteKind, RouteSpec};
use crate::platform::{
    self, CommandStyle, EditMode, PersistentEntry, PersistentGroup, PersistentMode,
    PersistentState, PlatformCaps, RouteNotes,
};
use crate::selection::Selection;

pub const APP_TITLE: &str = "RouteWorker";
/// 창 아이콘과 "정보" 대화 상자에 쓰는 앱 아이콘 (256px).
pub const APP_ICON_PNG: &[u8] = include_bytes!("../assets/routeworker-icon-256.png");
/// "정보" 대화 상자의 회사 로고 (밝은 배경용 가로형). 색·비율을 바꾸지 말 것 (브랜드 규칙).
const COMPANY_LOGO_PNG: &[u8] = include_bytes!("../assets/dhplab-logo-horizontal-640.png");
const PUBLISHER: &str = "DHPLab Consulting";
const COPYRIGHT: &str = "Copyright (c) 2026 DHPLab Consulting";
const WEBSITE_URL: &str = "https://dhplab.com";
/// UI가 한국어이므로 한국어 제품 페이지로 연결한다 (영어: https://dhplab.com/routeworker/).
const PRODUCT_URL: &str = "https://dhplab.com/ko/routeworker/";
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
    error: Option<String>,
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
                format!(
                    "게이트웨이 {gw}와 같은 서브넷에 있는 인터페이스를 찾지 못했습니다. \
                     인터페이스를 직접 선택하세요."
                )
            })?,
            (None, None) => {
                return Err(
                    "게이트웨이가 없는(on-link) 라우트는 인터페이스를 선택해야 합니다.".to_owned(),
                );
            }
        };
        // 레지스트리 저장소(Windows)는 IPv4 + 게이트웨이만 담는다. NM 프로필(Linux)은 IPv6·on-link 도 담는다.
        if mode == PersistentMode::Registry
            && self.persistent
            && !(dest.is_ipv4() && gateway.is_some())
        {
            return Err("영구 라우트는 게이트웨이가 있는 IPv4 라우트만 지원합니다.".to_owned());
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
type Job = Box<dyn FnOnce() -> Result<String, String> + Send + 'static>;

/// 작업 스레드에서 도는 변경 (Linux, `caps.background_writes`).
struct Busy {
    started: Instant,
    rx: mpsc::Receiver<Result<String, String>>,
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
    pstate_rx: Option<mpsc::Receiver<Result<PersistentState, String>>>,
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
    /// (성공 여부, 메시지)
    status: Option<(bool, String)>,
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

/// 여러 라우트 삭제 결과를 한 문구로 ("N개 삭제, M개 실패").
/// 인증 취소(Linux)로 못 지운 것은 실패가 아니라 "바꾸지 않았다"고 따로 알린다 (실패 문구는 `failures` 에서 뺀다).
fn delete_summary(
    deleted: usize,
    failures: Vec<String>,
    last_ok: String,
) -> Result<String, String> {
    let (canceled, mut failures): (Vec<String>, Vec<String>) = failures
        .into_iter()
        .partition(|f| platform::is_auth_canceled(f));
    match (deleted, failures.len(), canceled.len()) {
        (1, 0, 0) => Ok(last_ok),
        (n, 0, 0) => Ok(format!("라우트 {n}개 삭제됨")),
        (0, 1, 0) => Err(failures.remove(0)),
        // 전부 취소: 취소 문구 그대로 (한 개든 여러 개든 같은 뜻).
        (0, 0, _) => Err(canceled[0].clone()),
        (n, 0, c) => Err(format!(
            "라우트 {n}개는 삭제했습니다. 인증을 취소해 나머지 {c}개는 바꾸지 않았습니다."
        )),
        (n, f, 0) => Err(format!("{n}개 삭제, {f}개 실패 — {}", failures[0])),
        (n, f, c) => Err(format!(
            "{n}개 삭제, {f}개 실패 — {} (인증 취소로 {c}개는 바꾸지 않음)",
            failures[0]
        )),
    }
}

/// 삭제 실패 한 줄: "{대상}: {이유}". 인증 취소는 대상 접두어 없이 취소 문구 그대로 둔다
/// (모아서 [`delete_summary`] 가 한 문구로 만든다).
fn failure_line(route: &Route, error: String) -> String {
    if platform::is_auth_canceled(&error) {
        error
    } else {
        format!("{}: {error}", route.dest_text())
    }
}

/// 일부를 이미 적용한 뒤의 실패 문구: `"{done} {error}"`. 실패가 인증 취소면 오류 대신
/// `"{done_cancel}"` (적용한 것과 바꾸지 않은 것을 함께 알리는 문장)을 쓴다.
fn after_partial(done: &str, error: &str, done_cancel: &str) -> String {
    if platform::is_auth_canceled(error) {
        done_cancel.to_owned()
    } else {
        format!("{done} {error}")
    }
}

/// 레지스트리 방식(Windows)의 추가/편집. v0.2.1 의 `App::apply_form` 과 같은 순서·문구.
fn registry_apply(
    editing: Option<Route>,
    old_entry: Option<PersistentRoute>,
    spec: &RouteSpec,
    persistent: bool,
) -> Result<String, String> {
    let message = match &editing {
        None => {
            platform::add_route(spec)?;
            format!("라우트 {}/{} 추가됨", spec.dest, spec.prefix_len)
        }
        Some(old) => {
            // Windows: 키가 같으면 메트릭만, 다르면 "추가 → 기존 삭제" (v0.2.1 그대로).
            platform::edit_route(old, spec)?;
            if let Some(entry) = old_entry {
                platform::persistent_delete(&entry)
                    .map_err(|e| format!("활성 라우트는 변경했지만 {e}"))?;
            }
            format!("라우트 {}/{} 변경됨", spec.dest, spec.prefix_len)
        }
    };

    if persistent
        && matches!(
            (spec.dest, spec.gateway),
            (IpAddr::V4(_), Some(IpAddr::V4(_)))
        )
    {
        platform::persistent_add(spec).map_err(|e| format!("활성 라우트는 적용했지만 {e}"))?;
        return Ok(format!("{message} (영구 저장)"));
    }
    Ok(message)
}

/// 레지스트리 방식(Windows)의 삭제: 라우트를 차례로 지우고, 영구 항목이 있으면 그것도 지운다.
/// 일부가 실패해도 나머지는 계속한다. `persistent` 는 지금의 영구 목록이고, 지운 항목은 빼 가며
/// 다음 라우트의 항목을 찾는다 (v0.2.1 의 `self.persistent.retain` 과 같음).
fn registry_delete(
    routes: &[Route],
    mut persistent: Vec<PersistentRoute>,
) -> Result<String, String> {
    let mut deleted = 0usize;
    let mut failures = Vec::new();
    let mut last_ok = String::new();
    for r in routes {
        let entry = registry_entry(&persistent, r).cloned();
        let result = platform::delete_route(r).and_then(|()| {
            if let Some(entry) = &entry {
                platform::persistent_delete(entry)
                    .map_err(|e| format!("활성 라우트는 삭제했지만 {e}"))?;
                // 같은 영구 항목을 공유하는 다른 라우트가 다시 지우려 하지 않게 한다.
                persistent.retain(|p| p.value_name != entry.value_name);
            }
            Ok(format!("라우트 {} 삭제됨", r.dest_text()))
        });
        match result {
            Ok(msg) => {
                deleted += 1;
                last_ok = msg;
            }
            Err(e) => failures.push(format!("{}: {e}", r.dest_text())),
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
) -> Result<String, String> {
    let target = format!("{}/{}", spec.dest, spec.prefix_len);
    let suffix = if persistent { " (영구 저장)" } else { "" };
    let Some(old) = editing else {
        if persistent {
            platform::persistent_add(spec)?;
        } else {
            platform::add_route(spec)?;
        }
        return Ok(format!("라우트 {target} 추가됨{suffix}"));
    };
    match (old_entry, persistent) {
        (Some(entry), true) => platform::persistent_replace(&entry, spec)?,
        (Some(entry), false) => {
            // 프로필에서 지우면 NM 이 옛 라우트를 지운다. 그 뒤에 "지금만" 라우트를 넣는다.
            platform::persistent_remove(std::slice::from_ref(&entry))?;
            platform::add_route(spec).map_err(|e| {
                after_partial(
                    "영구 항목은 지웠지만",
                    &e,
                    "영구 항목은 지웠지만, 인증을 취소해 지금 쓸 라우트는 추가하지 않았습니다.",
                )
            })?;
        }
        (None, true) => {
            platform::persistent_add(spec)?;
            // 같은 장치의 옛 라우트는 Reapply 가 이미 지웠을 수 있다. 남아 있으면 정확히 지운다.
            if old.key() != spec.key() && still_present(&old) {
                platform::delete_route(&old).map_err(|e| {
                    if platform::is_auth_canceled(&e) {
                        "영구 라우트는 저장했지만, 인증을 취소해 기존 라우트는 지우지 않았습니다."
                            .to_owned()
                    } else {
                        format!("영구 라우트는 저장했지만 기존 라우트를 지우지 못했습니다: {e}")
                    }
                })?;
            }
        }
        (None, false) => platform::edit_route(&old, spec)?,
    }
    Ok(format!("라우트 {target} 변경됨{suffix}"))
}

/// 프로필 방식(Linux NM)의 삭제. 프로필에 없는 라우트는 도우미 한 번(인증 한 번)으로 먼저 지우고,
/// 프로필 항목은 프로필마다 한 번 저장 + Reapply 한다 (Reapply 가 활성 라우트도 지운다).
fn profiles_delete(items: &[(Route, Option<PersistentEntry>)]) -> Result<String, String> {
    let mut deleted = 0usize;
    let mut failures = Vec::new();
    let mut last_ok = String::new();
    platform::batch(|| {
        for (r, _) in items.iter().filter(|(_, e)| e.is_none()) {
            match platform::delete_route(r) {
                Ok(()) => {
                    deleted += 1;
                    last_ok = format!("라우트 {} 삭제됨", r.dest_text());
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
                last_ok = format!("라우트 {} 삭제됨", routes[0].dest_text());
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
    let mut notes = Vec::new();
    if kernel > 0 {
        notes.push((
            format!(
                "주소에서 생긴 라우트(proto kernel) {kernel}개는 그 주소나 인터페이스를 다시 설정하면 다시 생깁니다."
            ),
            true,
        ));
    }
    if leased > 0 {
        notes.push((
            format!(
                "DHCP·RA 라우트 {leased}개는 임대 갱신이나 라우터 광고 때 다시 생길 수 있습니다."
            ),
            true,
        ));
    }
    if other > 0 {
        notes.push((
            format!("그 밖의 라우트 {other}개는 그것을 만든 프로그램이 다시 만들 수 있습니다."),
            true,
        ));
    }
    if manual > 0 {
        notes.push((
            format!(
                "정적·수동 라우트 {manual}개는 NetworkManager 프로필에 없으므로 다시 생기지 않습니다 \
                 (프로필의 라우트는 영구 라우트 탭에서 봅니다)."
            ),
            false,
        ));
    }
    notes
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
    format!("{NOTICES_FILE} 파일이 실행 파일 옆에 없습니다.")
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
    let icon = eframe::icon_data::from_png_bytes(png).expect("내장 PNG가 올바르지 않음");
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.rgba,
    );
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        icons::install(&cc.egui_ctx);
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
            status: None,
        };
        app.refresh();
        app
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
            self.status = Some((false, errors.join(" / ")));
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
            Err(e) => self.pstate_error = Some(format!("NetworkManager 조회 실패: {e}")),
        }
    }

    /// 작업 스레드의 결과를 받는다 (매 프레임).
    fn poll_background(&mut self) {
        if let Some(rx) = &self.pstate_rx {
            let received = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "NetworkManager 조회 실패: 조회 스레드가 비정상 종료했습니다.".to_owned(),
                )),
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
                    Err(e) => self.pstate_error = Some(e),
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
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "작업 스레드가 비정상 종료했습니다. 새로 고친 뒤 상태를 확인하세요.".to_owned(),
                )),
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
            Err(e) => self.job_done(form, Err(format!("작업 스레드를 만들지 못했습니다: {e}"))),
        }
    }

    /// 변경 결과. 폼에서 시작했고 폼이 아직 열려 있으면 오류는 폼에 보이고 폼을 남긴다.
    fn job_done(&mut self, form: bool, result: Result<String, String>) {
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
            "적용 중…".to_owned()
        } else {
            format!(
                "인증 대기 중… ({}초) — 인증 창이 떠 있으면 암호를 입력하세요",
                elapsed.as_secs()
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

    /// 이 라우트들 가운데 지울 수 없는 것이 있으면 그 이유 (Windows: 언제나 `None`).
    fn delete_block(&self, routes: &[Route]) -> Option<String> {
        routes.iter().find_map(|r| {
            platform::route_notes(r, &self.routes)
                .no_delete
                .map(|e| format!("{}: {e}", r.dest_text()))
        })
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
            return "다른 변경을 적용하는 중입니다";
        }
        match self.caps.edit_mode {
            EditMode::RelaunchElevated => "관리자 권한이 필요합니다",
            EditMode::Helper | EditMode::ReadOnly => "보기 전용 모드입니다",
            EditMode::AppImage => "AppImage 판은 보기 전용입니다",
        }
    }

    /// 편집할 수 없을 때 도구 모음 아래에 보이는 안내.
    fn read_only_banner(&self) -> &'static str {
        match self.caps.edit_mode {
            EditMode::RelaunchElevated => {
                "읽기 전용 모드 — 라우트를 추가/편집/삭제하려면 관리자 권한이 필요합니다."
            }
            EditMode::Helper => "보기 전용 모드 — 편집 도우미를 실행할 수 없습니다.",
            EditMode::ReadOnly => {
                "보기 전용 모드 — 편집 도우미가 설치되어 있지 않아 라우트를 추가/편집/삭제할 수 없습니다 \
                 (.deb 패키지로 설치하면 편집할 수 있습니다)."
            }
            EditMode::AppImage => {
                "보기 전용(AppImage) — AppImage 판은 라우트를 바꾸지 않습니다. 편집하려면 .deb 패키지를 설치하세요."
            }
        }
    }

    /// 상태 표시줄 오른쪽 끝의 권한 표시.
    fn edit_mode_text(&self) -> &'static str {
        match (self.caps.edit_mode, self.elevated) {
            (EditMode::RelaunchElevated, true) => "관리자",
            (EditMode::RelaunchElevated, false) => "일반 사용자",
            (EditMode::Helper, true) => "편집 가능(인증 필요)",
            (EditMode::Helper | EditMode::ReadOnly, _) => "보기 전용",
            (EditMode::AppImage, _) => "보기 전용(AppImage)",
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
        if let Some(reason) = self.delete_block(&routes) {
            self.status = Some((false, reason));
        } else if !routes.is_empty() {
            self.confirm = Some(Confirm::DeleteRoutes(routes));
        }
    }

    fn open_edit(&mut self, r: &Route) {
        let persistent = self.is_persistent(r);
        self.form = Some(RouteForm::from_route(r, persistent));
    }

    /// 다중 경로 nexthop 목록 (툴팁).
    fn hops_text(&self, hops: &[platform::RouteHop]) -> String {
        hops.iter()
            .map(|h| {
                let via = h
                    .gateway
                    .map_or_else(|| "On-link".to_owned(), |g| format!("via {g}"));
                let mut line = format!("{via} · {}", self.interface_name(h.if_index));
                if h.weight > 1 {
                    line.push_str(&format!(" · 가중치 {}", h.weight));
                }
                if h.down {
                    line.push_str(" · 링크 내려감");
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 확인 대화 상자에 쓰는 한 줄 요약.
    fn route_summary(&self, r: &Route) -> String {
        format!(
            "{}  →  {}  ·  {}",
            r.dest_text(),
            if r.is_on_link() {
                "On-link".to_owned()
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
                    form.error = Some(e);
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

    fn finish(&mut self, result: Result<String, String>) {
        self.status = Some(match result {
            Ok(msg) => (true, msg),
            Err(msg) => (false, msg),
        });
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
            if ui
                .button((icons::rich(Icon::RefreshCw), "새로 고침"))
                .on_hover_text("F5")
                .clicked()
            {
                self.refresh();
                self.status = Some((true, "새로 고침 완료".to_owned()));
            }
            ui.separator();

            let hint = self.no_edit_hint();
            let can_edit = self.can_edit();
            if ui
                .add_enabled(
                    can_edit,
                    egui::Button::new((icons::rich(Icon::Plus), "추가")),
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
                    egui::Button::new((icons::rich(Icon::Pencil), "편집")),
                )
                .on_disabled_hover_text(match (can_edit, &edit_block) {
                    (false, _) => hint.to_owned(),
                    (true, Some(reason)) => reason.clone(),
                    (true, None) => "라우트를 하나만 선택하세요".to_owned(),
                })
                .clicked()
                && let Some(r) = selected.first()
            {
                self.open_edit(r);
            }
            let delete_label = if selected.len() > 1 {
                format!("삭제 ({})", selected.len())
            } else {
                "삭제".to_owned()
            };
            let delete_block = self.delete_block(&selected);
            if ui
                .add_enabled(
                    can_edit && !selected.is_empty() && delete_block.is_none(),
                    egui::Button::new((icons::rich(Icon::Trash), delete_label)),
                )
                .on_hover_text("Delete")
                .on_disabled_hover_text(match (can_edit, &delete_block) {
                    (false, _) => hint.to_owned(),
                    (true, Some(reason)) => reason.clone(),
                    (true, None) => "라우트를 선택하세요 (Ctrl/Shift+클릭으로 여러 개)".to_owned(),
                })
                .clicked()
            {
                self.confirm = Some(Confirm::DeleteRoutes(selected));
            }

            ui.separator();
            ui.selectable_value(&mut self.tab, Tab::Active, "활성 라우트");
            if self.caps.persistent {
                let count = self.persistent_count();
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Persistent,
                    format!("영구 라우트 ({count})"),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("정보")
                    .on_hover_text("RouteWorker 정보")
                    .clicked()
                {
                    self.about_open = true;
                }
                ui.separator();
                ui.checkbox(&mut self.auto_refresh, "자동 새로 고침");
            });
        });
        ui.add_space(4.0);

        if self.tab == Tab::Active {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.family, FamilyFilter::V4, "IPv4");
                ui.selectable_value(&mut self.family, FamilyFilter::V6, "IPv6");
                ui.selectable_value(&mut self.family, FamilyFilter::All, "전체");
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text((icons::rich(Icon::Search), "검색 (주소, 인터페이스)"))
                        .desired_width(220.0),
                );
                ui.separator();
                ui.checkbox(&mut self.show_disconnected, "연결 끊긴 인터페이스 포함")
                    .on_hover_text(match self.caps.command_style {
                        CommandStyle::Windows => {
                            "route print 는 연결이 끊긴 인터페이스의 라우트를 보여 주지 않습니다"
                        }
                        CommandStyle::IpRoute => {
                            "케이블이 빠지는 등 링크가 내려간(linkdown) 인터페이스의 라우트는 기본으로 숨깁니다"
                        }
                    });
                if self.caps.route_filters {
                    ui.separator();
                    ui.selectable_value(&mut self.all_tables, false, "main 테이블")
                        .on_hover_text("main 라우팅 테이블만 봅니다 (ip route 와 같음)");
                    ui.selectable_value(&mut self.all_tables, true, "모든 테이블")
                        .on_hover_text("local·default 등 다른 테이블의 라우트도 봅니다 (보기 전용)");
                    ui.separator();
                    ui.checkbox(&mut self.hide_link_local, "fe80::/64 숨김")
                        .on_hover_text("커널이 인터페이스마다 만드는 IPv6 링크 로컬 라우트를 숨깁니다");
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
                        .button((icons::rich(Icon::Shield), "관리자 권한으로 다시 시작"))
                        .clicked()
                {
                    match platform::relaunch_elevated() {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.status = Some((false, e)),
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
                    ui.label(self.busy_text().unwrap_or_default())
                }
                Some((true, msg)) => icons::label(ui, Icon::CircleCheck, COLOR_OK, msg),
                // 인증 취소는 사용자가 한 일이므로 오류가 아닌 안내(경고색)로 보인다.
                Some((false, msg)) if platform::is_auth_canceled(msg) => {
                    icons::label(ui, Icon::TriangleAlert, COLOR_WARN, msg)
                }
                Some((false, msg)) => icons::label(ui, Icon::CircleX, COLOR_ERR, msg),
                None => ui.weak("준비"),
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let selected = self.selected_routes().len();
                ui.weak(format!(
                    "{}표시 {}개 / 전체 {}개 · {}{}",
                    if selected > 0 {
                        format!("선택 {selected}개 · ")
                    } else {
                        String::new()
                    },
                    self.visible_routes().len(),
                    self.routes.len(),
                    if self.caps.persistent {
                        format!("영구 {}개 · ", self.persistent_count())
                    } else {
                        String::new()
                    },
                    self.edit_mode_text(),
                ));
            });
        });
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
                header.col(|ui| self.header_cell(ui, "대상 네트워크", SortColumn::Dest));
                header.col(|ui| {
                    ui.strong("넷마스크");
                });
                header.col(|ui| self.header_cell(ui, "게이트웨이", SortColumn::Gateway));
                header.col(|ui| self.header_cell(ui, "인터페이스", SortColumn::Interface));
                header.col(|ui| self.header_cell(ui, "메트릭", SortColumn::Metric));
                header.col(|ui| self.header_cell(ui, "유형", SortColumn::Kind));
                if show_persistent {
                    header.col(|ui| self.header_cell(ui, "영구", SortColumn::Persistent));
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
                    let text = |text: String, monospace: bool| {
                        let mut text = egui::RichText::new(text);
                        if monospace {
                            text = text.monospace();
                        }
                        if !connected {
                            text = text.weak();
                        }
                        text
                    };

                    row.col(|ui| {
                        ui.label(text(r.dest_text(), true));
                    });
                    row.col(|ui| {
                        ui.label(text(r.mask_text(), true));
                    });
                    row.col(|ui| {
                        if !notes.hops.is_empty() {
                            // 다중 경로 (Linux): nexthop 은 툴팁으로.
                            ui.label(text(format!("다중 경로 ({})", notes.hops.len()), false))
                                .on_hover_text(self.hops_text(&notes.hops));
                        } else if let (Some(id), true) = (notes.nhid, r.is_on_link()) {
                            ui.label(text(format!("nhid {id}"), true));
                        } else if notes.type_text.is_some() && r.is_on_link() {
                            // blackhole 등 (Linux): 게이트웨이가 없다.
                            ui.weak("—");
                        } else if r.is_on_link() {
                            // 게이트웨이를 거치지 않는 라우트. 링크 연결 상태와는 무관하다.
                            ui.weak("On-link").on_hover_text(
                                "게이트웨이 없이 인터페이스에서 직접 도달하는 대상입니다",
                            );
                        } else {
                            ui.label(text(r.next_hop.to_string(), true));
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
                            // 장치가 없는 라우트 (Linux blackhole 등).
                            "—".to_owned()
                        } else {
                            self.interface_name(r.if_index)
                        };
                        if connected {
                            ui.label(name);
                        } else {
                            ui.weak(format!("{name} (연결 끊김)"));
                        }
                    });
                    row.col(|ui| {
                        if interface_metric {
                            ui.label(text(self.effective_metric(r).to_string(), false))
                                .on_hover_text(format!(
                                    "라우트 메트릭 {} + 인터페이스 메트릭 {}",
                                    r.metric,
                                    self.effective_metric(r) - r.metric
                                ));
                        } else {
                            ui.label(text(r.metric.to_string(), false));
                        }
                    });
                    row.col(|ui| {
                        let mut kind = r.kind_text();
                        if let Some(t) = &notes.type_text {
                            kind = format!("{kind} · {t}");
                        }
                        if let Some(t) = &notes.other_table {
                            kind = format!("{kind} · 테이블 {t}");
                        }
                        ui.label(text(kind, false));
                    });
                    if show_persistent {
                        row.col(|ui| {
                            if self.is_persistent(r) {
                                icons::label(ui, Icon::Check, COLOR_OK, "영구");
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
                            egui::Button::new((icons::rich(Icon::Pencil), "편집")),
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
                            format!("선택한 {count}개 삭제")
                        } else {
                            "삭제".to_owned()
                        };
                        let mut delete = ui.add_enabled(
                            elevated && delete_block.is_none(),
                            egui::Button::new((icons::rich(Icon::Trash), delete_label)),
                        );
                        if let Some(reason) = delete_block {
                            delete = delete.on_disabled_hover_text(reason);
                        }
                        if delete.clicked() {
                            action = Some(RowAction::DeleteSelected);
                            ui.close();
                        }
                        ui.separator();
                        let copy_label = if count > 1 {
                            format!("선택한 {count}개를 명령으로 복사")
                        } else {
                            "명령으로 복사".to_owned()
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
                    self.status = Some((
                        true,
                        format!("명령 {}개를 클립보드에 복사했습니다", commands.len()),
                    ));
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
        ui.weak(
            "재부팅 후에도 유지되는 IPv4 라우트입니다 (route -p 와 같은 레지스트리 저장소). \
             여기서 삭제해도 현재 활성 라우트는 그대로 남습니다.",
        );
        ui.add_space(6.0);
        if self.persistent.is_empty() {
            ui.label("저장된 영구 라우트가 없습니다.");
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
                    "대상 네트워크",
                    "넷마스크",
                    "게이트웨이",
                    "메트릭",
                    "현재 상태",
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
                            "기본값".to_owned()
                        } else {
                            p.metric.to_string()
                        });
                    });
                    row.col(|ui| {
                        if active {
                            ui.colored_label(COLOR_OK, "활성");
                        } else {
                            ui.weak("비활성");
                        }
                    });
                    row.col(|ui| {
                        if ui
                            .add_enabled(
                                elevated,
                                egui::Button::new((icons::rich(Icon::Trash), "삭제")),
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

    /// 프로필 방식(Linux NM)의 영구 탭: NM 연결 프로필별로 묶어 저장 위치·활성 장치와 함께 보인다.
    fn profiles_table(&mut self, ui: &mut egui::Ui) {
        ui.weak(
            "NetworkManager 연결 프로필에 저장된 라우트입니다 (재부팅 후에도 유지). \
             저장·삭제하면 NetworkManager 가 그 장치에 바로 다시 적용하므로, 여기서 삭제하면 활성 라우트도 함께 지워집니다.",
        );
        if let Some(error) = &self.pstate_error {
            icons::label(ui, Icon::CircleX, COLOR_ERR, error);
        }
        ui.add_space(6.0);
        if self.groups.is_empty() {
            ui.label(if self.pstate_loaded {
                "NetworkManager 프로필에 저장된 라우트가 없습니다."
            } else {
                "NetworkManager 정보를 읽는 중…"
            });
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
                            ui.weak("활성 장치 없음 (연결되면 적용)");
                        } else {
                            ui.label(format!("장치 {}", group.devices.join(", ")));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.weak("저장 위치");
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
                                    "대상 네트워크",
                                    "게이트웨이",
                                    "메트릭",
                                    "테이블·속성",
                                    "현재 상태",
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
                                            ui.weak("On-link").on_hover_text(
                                                "게이트웨이 없이 인터페이스에서 직접 도달하는 대상입니다",
                                            );
                                        }
                                    });
                                    row.col(|ui| match e.metric {
                                        Some(m) => {
                                            ui.label(m.to_string());
                                        }
                                        None => {
                                            ui.label("기본값").on_hover_text(
                                                "연결의 기본 메트릭(route-metric)을 따릅니다",
                                            );
                                        }
                                    });
                                    row.col(|ui| {
                                        let mut parts: Vec<String> = Vec::new();
                                        if let Some(t) = e.table {
                                            parts.push(format!("테이블 {t}"));
                                        }
                                        parts.extend(e.attrs.iter().map(|(k, v)| format!("{k}={v}")));
                                        if parts.is_empty() {
                                            ui.weak("—");
                                        } else {
                                            ui.label(parts.join(" · "));
                                        }
                                    });
                                    row.col(|ui| {
                                        if active {
                                            ui.colored_label(COLOR_OK, "활성");
                                        } else {
                                            ui.weak("비활성");
                                        }
                                    });
                                    row.col(|ui| {
                                        let mut button = ui.add_enabled(
                                            can_edit && group.locked.is_none(),
                                            egui::Button::new((icons::rich(Icon::Trash), "삭제")),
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
            ui.heading(if form.editing.is_some() {
                "라우트 편집"
            } else {
                "라우트 추가"
            });
            ui.add_space(8.0);

            egui::Grid::new("route_form_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("대상 네트워크");
                    ui.add(
                        egui::TextEdit::singleline(&mut form.dest)
                            .hint_text("예: 10.0.0.0 또는 10.0.0.0/8")
                            .desired_width(300.0),
                    );
                    ui.end_row();

                    ui.label("넷마스크 / 프리픽스");
                    ui.add(
                        egui::TextEdit::singleline(&mut form.mask)
                            .hint_text("예: 255.0.0.0 또는 8 (비우면 호스트 라우트)")
                            .desired_width(300.0),
                    );
                    ui.end_row();

                    ui.label("게이트웨이");
                    ui.add(
                        egui::TextEdit::singleline(&mut form.gateway)
                            .hint_text("예: 192.168.0.1 (비우면 on-link)")
                            .desired_width(300.0),
                    );
                    ui.end_row();

                    ui.label("인터페이스");
                    let selected_text = match form.if_index {
                        None => "자동 (게이트웨이 기준)".to_owned(),
                        Some(index) => self
                            .interface(index)
                            .map_or_else(|| format!("#{index}"), Interface::label),
                    };
                    egui::ComboBox::from_id_salt("route_form_iface")
                        .selected_text(selected_text)
                        .width(308.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut form.if_index, None, "자동 (게이트웨이 기준)");
                            for iface in &self.interfaces {
                                ui.selectable_value(
                                    &mut form.if_index,
                                    Some(iface.index),
                                    iface.label(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("메트릭");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut form.metric).range(0..=self.caps.max_metric),
                        );
                        if self.caps.interface_metric {
                            ui.weak("실제 값 = 이 값 + 인터페이스 메트릭");
                        }
                    });
                    ui.end_row();

                    if self.caps.persistent {
                        ui.label("영구 라우트");
                        ui.checkbox(
                            &mut form.persistent,
                            match self.caps.persistent_mode {
                                PersistentMode::Registry => {
                                    "재부팅 후에도 유지 (IPv4, 게이트웨이 필수)"
                                }
                                PersistentMode::Profiles => {
                                    "재부팅 후에도 유지 (NetworkManager 프로필에 저장)"
                                }
                            },
                        );
                        ui.end_row();
                    }
                });

            ui.add_space(8.0);
            // 입력이 어떻게 해석되는지 미리 보여 준다.
            let mut blocked = false;
            match form.build(&self.interfaces, self.caps.persistent_mode) {
                Ok(spec) => {
                    ui.weak(format!(
                        "적용 내용: {}/{} → {} · {}",
                        spec.dest,
                        spec.prefix_len,
                        spec.gateway
                            .map_or_else(|| "on-link".to_owned(), |g| g.to_string()),
                        self.interface_name(spec.if_index),
                    ));
                    if !self.caps.interface_metric && spec.dest.is_ipv6() && spec.metric == 0 {
                        ui.weak("IPv6 메트릭 0 은 커널이 1024 로 저장합니다.");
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
                        // "지금만" 추가·편집 (Linux: NM 이 관리하는 장치면 NM 이 지울 수 있다).
                        icons::label(ui, Icon::TriangleAlert, COLOR_WARN, warning);
                    }
                }
                Err(e) if !form.dest.trim().is_empty() => {
                    ui.colored_label(COLOR_WARN, e);
                }
                Err(_) => {}
            }
            if let Some(error) = &form.error {
                if platform::is_auth_canceled(error) {
                    icons::label(ui, Icon::TriangleAlert, COLOR_WARN, error);
                } else {
                    icons::label(ui, Icon::CircleX, COLOR_ERR, error);
                }
            }

            ui.add_space(10.0);
            let busy = self.busy_text();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("취소").clicked() {
                    cancel = true;
                }
                let label = if form.editing.is_some() {
                    "변경 적용"
                } else {
                    "추가"
                };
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
                        ui.heading("라우트 삭제");
                        ui.add_space(8.0);
                        ui.label("다음 라우트를 삭제할까요?");
                        ui.monospace(self.route_summary(r));
                    } else {
                        ui.heading(format!("라우트 {}개 삭제", routes.len()));
                        ui.add_space(8.0);
                        ui.label(format!("선택한 라우트 {}개를 삭제할까요?", routes.len()));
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
                        ui.label(match self.caps.persistent_mode {
                            PersistentMode::Registry => {
                                format!("영구 라우트 항목 {persistent}개도 함께 삭제됩니다.")
                            }
                            PersistentMode::Profiles => format!(
                                "NetworkManager 프로필에 저장된 라우트 {persistent}개는 프로필에서도 지웁니다 \
                                 (그 장치에 다시 적용합니다)."
                            ),
                        });
                    }
                    if routes.iter().any(Route::is_default) {
                        ui.add_space(6.0);
                        icons::label(
                            ui,
                            Icon::TriangleAlert,
                            COLOR_WARN,
                            "기본 경로가 포함되어 있습니다. 삭제하면 외부 네트워크 연결이 끊길 수 있습니다.",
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
                                    format!(
                                        "시스템이 자동으로 만든 라우트 {automatic}개가 포함되어 있습니다. \
                                         삭제해도 다시 생길 수 있습니다."
                                    ),
                                );
                            }
                        }
                        PersistentMode::Profiles => {
                            // Linux: 다시 생기는지는 라우트를 만든 곳(proto)에 따라 다르다.
                            let pending: Vec<&Route> =
                                routes.iter().filter(|r| !self.is_persistent(r)).collect();
                            for (text, warn) in linux_comeback_notes(&pending) {
                                ui.add_space(6.0);
                                if warn {
                                    icons::label(ui, Icon::TriangleAlert, COLOR_WARN, text);
                                } else {
                                    ui.weak(text);
                                }
                            }
                        }
                    }
                }
                Confirm::DeletePersistent(p) => {
                    ui.heading("영구 라우트 삭제");
                    ui.add_space(8.0);
                    ui.label("다음 영구 라우트 항목을 삭제할까요?");
                    ui.monospace(format!("{} mask {}  →  {}", p.dest, p.mask, p.gateway));
                    ui.weak("현재 활성 라우트는 유지되며, 다음 부팅부터 적용되지 않습니다.");
                }
                Confirm::ProfileEntry(e) => {
                    ui.heading("영구 라우트 삭제");
                    ui.add_space(8.0);
                    ui.label(format!(
                        "NetworkManager 프로필 '{}' 에서 다음 항목을 삭제할까요?",
                        e.group
                    ));
                    ui.monospace(e.summary());
                    // Windows 와 달리 활성 라우트도 지워진다 (Reapply, docs/LINUX.md 6절).
                    ui.weak(if e.if_indexes.is_empty() {
                        "이 프로필이 활성인 장치가 없어 지금의 활성 라우트는 바뀌지 않습니다. 다음 연결부터 적용되지 않습니다."
                    } else {
                        "프로필을 저장한 뒤 그 장치에 바로 다시 적용하므로, 이 라우트는 활성 라우트에서도 지워집니다."
                    });
                }
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("취소").clicked() {
                    no = true;
                }
                // 변경 중(Linux 작업 스레드)에는 끈다. Windows 는 언제나 켜져 있다.
                if ui
                    .add_enabled(self.busy.is_none(), egui::Button::new("삭제"))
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
                    platform::persistent_delete(&p)
                        .map(|()| format!("영구 라우트 {} 삭제됨", p.dest))
                }),
                Confirm::ProfileEntry(e) => Box::new(move || {
                    platform::persistent_remove(std::slice::from_ref(&e))
                        .map(|()| format!("영구 라우트 {} 삭제됨", e.dest_text()))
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
                ui.label(format!("버전 {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label(format!(
                    "{} 라우팅 테이블을 조회하고 추가·편집·삭제하는 도구",
                    self.caps.os_name
                ));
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
                ui.label(PUBLISHER);
                ui.weak(COPYRIGHT);
                ui.weak("MIT 라이선스");
                // 서드파티 라이선스 고지 (용어: GLOSSARY G-33). 파일이 없으면 흐리게 두고 그렇다고 적는다.
                let notices = notices_path();
                let resp = ui
                    .add_enabled(notices.is_some(), egui::Link::new("서드파티 라이선스"))
                    .on_hover_text(NOTICES_FILE)
                    .on_disabled_hover_text(notices_missing_text());
                if notices.is_none() {
                    ui.weak(notices_missing_text());
                }
                if resp.clicked()
                    && let Some(p) = notices
                    && let Err(e) = open_file(p)
                {
                    self.status = Some((false, format!("{NOTICES_FILE}을 열지 못했습니다: {e}")));
                }
                ui.add_space(6.0);
                ui.hyperlink_to("RouteWorker 제품 페이지", PRODUCT_URL);
                ui.hyperlink_to("dhplab.com", WEBSITE_URL);
                ui.hyperlink_to("GitHub 저장소", REPO_URL);
            });
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("닫기").clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.about_open = false;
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
        let dialog_open = self.form.is_some() || self.confirm.is_some() || self.about_open;

        if !dialog_open && ui.input(|i| i.key_pressed(egui::Key::F5)) {
            self.refresh();
            self.status = Some((true, "새로 고침 완료".to_owned()));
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
            delete_summary(0, vec!["a: e".into()], String::new()),
            Err("a: e".into())
        );
        assert_eq!(
            delete_summary(2, vec!["a: e".into(), "b: f".into()], String::new()),
            Err("2개 삭제, 2개 실패 — a: e".into())
        );
    }

    /// 인증 취소: 한 개든 여러 개든 같은 안내, 일부가 이미 지워졌으면 그 사실도 알린다. 다른 실패는 그대로.
    #[test]
    fn delete_summary_auth_canceled() {
        let c = || "인증을 취소해 라우트를 바꾸지 않았습니다.".to_owned();
        assert_eq!(delete_summary(0, vec![c()], String::new()), Err(c()));
        assert_eq!(
            delete_summary(0, vec![c(), c(), c()], String::new()),
            Err(c())
        );
        assert_eq!(
            delete_summary(2, vec![c(), c()], String::new()),
            Err("라우트 2개는 삭제했습니다. 인증을 취소해 나머지 2개는 바꾸지 않았습니다.".into())
        );
        assert_eq!(
            delete_summary(1, vec!["a: e".into(), c()], String::new()),
            Err("1개 삭제, 1개 실패 — a: e (인증 취소로 1개는 바꾸지 않음)".into())
        );
        for msg in [
            delete_summary(0, vec![c()], String::new()).unwrap_err(),
            delete_summary(2, vec![c()], String::new()).unwrap_err(),
        ] {
            assert!(platform::is_auth_canceled(&msg), "{msg}");
        }
        // 실패 문구는 안내로 보이지 않는다.
        let failed = delete_summary(1, vec!["a: e".into(), c()], String::new()).unwrap_err();
        assert!(!failed.contains("인증을 취소해"), "{failed}");
        assert!(!platform::is_auth_canceled(&failed));
    }

    #[test]
    fn partial_failure_texts() {
        assert_eq!(
            after_partial("영구 항목은 지웠지만", "x 실패", "취소 안내"),
            "영구 항목은 지웠지만 x 실패"
        );
        assert_eq!(
            after_partial(
                "영구 항목은 지웠지만",
                "인증을 취소해 라우트를 바꾸지 않았습니다.",
                "취소 안내"
            ),
            "취소 안내"
        );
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
