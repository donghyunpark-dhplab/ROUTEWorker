//! 화면과 OS 라우팅 사이의 경계. 화면(`app.rs`)은 OS 에 이 모듈로만 닿는다.
//!
//! 컴파일하는 OS 의 백엔드 하나(`windows` 또는 `linux`)를 고르고, 함수 모양은 여기서 고정한다.
//! 오류는 화면에 그대로 보일 한국어 문구다.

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

/// 기존 라우트의 메트릭만 바꾼다 (키가 같을 때만 부른다).
pub fn set_metric(route: &Route, metric: u32) -> Result<(), String> {
    imp::set_metric(route, metric)
}

/// 활성 라우팅 테이블에서 라우트를 삭제한다.
pub fn delete_route(route: &Route) -> Result<(), String> {
    imp::delete_route(route)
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
