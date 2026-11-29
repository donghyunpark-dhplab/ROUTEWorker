//! 화면과 OS 라우팅 사이의 경계. 화면(`app.rs`)은 OS 에 이 모듈로만 닿는다.
//!
//! 컴파일하는 OS 의 백엔드 하나(`windows` 또는 `linux`)를 고르고, 함수 모양은 여기서 고정한다.
//! 오류는 화면에 그대로 보일 한국어 문구다.

use std::net::IpAddr;

use crate::model::{Interface, PersistentRoute, Route, RouteSpec};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as imp;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use self::linux as imp;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("RouteWorker 는 Windows 와 Linux 만 지원합니다.");

/// [`crate::model::RouteKey`] 의 OS 별 부분. Windows: 비어 있음, Linux: 메트릭과 테이블.
pub use imp::KeyPart;
/// OS 별 원본 라우트 (수정/삭제 때 백엔드가 그대로 쓴다). Windows: `MIB_IPFORWARD_ROW2`.
pub use imp::RawRoute;

/// 화면이 OS 에 따라 숨기거나 바꿀 것 (docs/LINUX.md 3·8절).
#[derive(Clone, Copy, Debug)]
pub struct PlatformCaps {
    /// 정보 창 등에 보이는 OS 이름.
    pub os_name: &'static str,
    /// 인터페이스 메트릭이 있는지 (Windows 만). 합산 메트릭 열과 폼 안내가 이 값을 따른다.
    pub interface_metric: bool,
    /// 영구 라우트를 쓸 수 있는지 (탭, 폼 체크박스, 열, 상태 줄).
    pub persistent: bool,
    pub edit_mode: EditMode,
    pub command_style: CommandStyle,
    /// 메트릭 입력 칸의 최댓값 (Windows: 9999, Linux: `u32` 전체).
    pub max_metric: u32,
    /// 라우팅 테이블(main/모든 테이블)·`fe80::/64` 필터를 보이는지 (Linux).
    pub route_filters: bool,
}

/// 화면이 행마다 OS 에 따라 덧붙이거나 막을 것. Windows 는 모두 비어 있다(`Default`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RouteNotes {
    /// 기본(main)이 아닌 테이블이면 그 이름 (Linux). 기본 필터에서 숨긴다.
    pub other_table: Option<String>,
    /// 링크가 내려갔는지 (Linux: 라우트의 `linkdown` 플래그). `None` 이면 인터페이스 연결 상태로 본다 (Windows).
    pub link_down: Option<bool>,
    /// unicast 가 아닌 종류 (blackhole 등). "유형" 열에 덧붙인다.
    pub type_text: Option<String>,
    /// 다중 경로 라우트의 nexthop (둘 이상일 때만).
    pub hops: Vec<RouteHop>,
    /// nexthop 객체 id (Linux `nhid`).
    pub nhid: Option<u32>,
    /// 편집할 수 없는 이유 (버튼을 끄고 툴팁으로 보인다).
    pub no_edit: Option<String>,
    /// 삭제할 수 없는 이유.
    pub no_delete: Option<String>,
}

/// 다중 경로 라우트의 nexthop 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteHop {
    pub gateway: Option<IpAddr>,
    pub if_index: u32,
    /// dead 또는 linkdown.
    pub down: bool,
    pub weight: u16,
}

/// 라우트를 바꿀 권한을 얻는 방식.
// OS 마다 이 중 일부만 만든다.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditMode {
    /// Windows: 관리자 권한으로 실행 중이어야 하고, 아니면 UAC 로 다시 시작한다.
    RelaunchElevated,
    /// Linux(.deb): 편집할 때마다 도우미가 pkexec 인증을 받는다.
    Helper,
    /// Linux(AppImage, 도우미 없음): 보기만 한다.
    ReadOnly,
}

/// "명령으로 복사"의 명령 모양.
// OS 마다 하나만 만든다.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandStyle {
    /// `route ADD ... MASK ...` / `netsh interface ipv6 add route ...`
    Windows,
    /// `ip route add ... via ... dev ... metric ... proto static`
    IpRoute,
}

pub fn caps() -> PlatformCaps {
    imp::caps()
}

pub fn route_key_part(route: &Route) -> KeyPart {
    imp::route_key_part(route)
}

pub fn spec_key_part(spec: &RouteSpec) -> KeyPart {
    imp::spec_key_part(spec)
}

// ---------------------------------------------------------------------------
// 조회
// ---------------------------------------------------------------------------

/// 활성 라우팅 테이블 전체(IPv4 + IPv6).
pub fn list_routes() -> Result<Vec<Route>, String> {
    imp::list_routes()
}

/// 인터페이스 목록 (별칭, 메트릭, 주소 포함).
pub fn list_interfaces() -> Result<Vec<Interface>, String> {
    imp::list_interfaces()
}

// ---------------------------------------------------------------------------
// 활성 테이블 변경
// ---------------------------------------------------------------------------

/// 활성 라우팅 테이블에 라우트를 추가한다 (재부팅 시 사라짐).
pub fn add_route(spec: &RouteSpec) -> Result<(), String> {
    imp::add_route(spec)
}

/// 기존 라우트를 폼의 사양으로 바꾼다 (활성 테이블만. 영구 항목은 화면이 따로 다룬다).
///
/// - Windows (v0.2.1 과 같은 순서): 키(대상/게이트웨이/인터페이스)가 같으면 메트릭만 바꾸고,
///   키가 바뀌면 새 라우트를 추가한 뒤 성공했을 때만 기존 라우트를 지운다.
/// - Linux (docs/LINUX.md 4절): 게이트웨이·장치만 바뀌면 `NLM_F_REPLACE`, 대상·메트릭이 바뀌면
///   "추가(EXCL) → 옛 라우트 정확히 삭제", 같은 대상·메트릭 라우트가 여럿이면 막는다.
pub fn edit_route(old: &Route, spec: &RouteSpec) -> Result<(), String> {
    imp::edit_route(old, spec)
}

/// 활성 라우팅 테이블에서 라우트를 삭제한다.
pub fn delete_route(route: &Route) -> Result<(), String> {
    imp::delete_route(route)
}

/// `f` 안의 변경을 한 묶음으로 보낸다. Linux: 도우미를 한 번만 띄운다(인증 한 번). Windows: 그냥 `f()`.
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    imp::batch(f)
}

// ---------------------------------------------------------------------------
// 화면에 보일 것
// ---------------------------------------------------------------------------

/// 행마다 덧붙이거나 막을 것. `all` 은 지금의 라우트 목록 (같은 키 라우트 수를 셀 때 쓴다).
pub fn route_notes(route: &Route, all: &[Route]) -> RouteNotes {
    imp::route_notes(route, all)
}

/// OS 고유의 "명령으로 복사" 문구. `None` 이면 화면의 Windows 문구(`route ADD`/`netsh`)를 쓴다.
pub fn route_command(route: &Route, name: &dyn Fn(u32) -> String) -> Option<String> {
    imp::route_command(route, name)
}

/// "지금만" 추가할 때 폼에 보일 경고 (Linux 3단계: NetworkManager 가 관리하는 장치).
pub fn add_route_warning(spec: &RouteSpec) -> Option<String> {
    imp::add_route_warning(spec)
}

// ---------------------------------------------------------------------------
// 영구 라우트 (`caps().persistent` 가 false 면 목록은 비어 있다)
// ---------------------------------------------------------------------------

pub fn persistent_list() -> Result<Vec<PersistentRoute>, String> {
    imp::persistent_list()
}

/// 영구 라우트를 저장한다. 같은 대상/마스크/게이트웨이 항목이 있으면 교체한다.
pub fn persistent_add(spec: &RouteSpec) -> Result<(), String> {
    imp::persistent_add(spec)
}

/// 영구 라우트 항목을 지운다 (활성 테이블은 건드리지 않음).
pub fn persistent_delete(entry: &PersistentRoute) -> Result<(), String> {
    imp::persistent_delete(entry)
}

// ---------------------------------------------------------------------------
// 권한
// ---------------------------------------------------------------------------

/// 지금 라우트를 바꿀 수 있는지 (Windows: 관리자 권한으로 실행 중).
pub fn is_elevated() -> bool {
    imp::is_elevated()
}

/// 관리자 권한으로 자기 자신을 다시 실행한다 (`EditMode::RelaunchElevated` 일 때만 부른다).
/// 성공하면 호출자가 현재 프로세스를 종료해야 한다.
pub fn relaunch_elevated() -> Result<(), String> {
    imp::relaunch_elevated()
}
