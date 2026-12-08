//! 화면과 OS 라우팅 사이의 경계. 화면(`app.rs`)은 OS 에 이 모듈로만 닿는다.
//!
//! 컴파일하는 OS 의 백엔드 하나(`windows` 또는 `linux`)를 고르고, 함수 모양은 여기서 고정한다.
//! 오류는 화면에 그대로 보일 문구와 그 종류다([`Error`]). 문구는 부를 때의 화면 언어(`crate::i18n`)로 만든다.

use std::fmt;
use std::net::IpAddr;
use std::ops::Deref;

use crate::i18n::{t, tf};
use crate::model::{Interface, PersistentRoute, Route, RouteSpec};
use crate::text;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as imp;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use self::linux as imp;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("RouteWorker supports Windows and Linux only.");

/// 실패의 종류. 화면은 종류로 색을 고른다 (문구의 글자로 가리지 않는다. 영어 화면에서도 같게).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// 실패 (빨강).
    Failed,
    /// 사용자가 인증 창을 닫았거나 인증이 거부되어 바꾸지 않았다 (Linux 의 pkexec 취소, NetworkManager 의
    /// 인증 거부). 사용자가 한 일이므로 오류가 아닌 안내(경고색)로 보인다. Windows 백엔드는 만들지 않는다.
    AuthCanceled,
}

/// 화면에 보일 실패: 문구, 종류, 그리고 툴팁에만 보일 원문(도우미가 보낸 영어 문구 등).
///
/// 문구로 쓰기 쉽게 `str` 처럼 읽힌다 (`Deref`, `Display`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    message: String,
    detail: Option<String>,
}

impl Error {
    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Failed,
            message: message.into(),
            detail: None,
        }
    }

    pub fn canceled(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::AuthCanceled,
            message: message.into(),
            detail: None,
        }
    }

    /// 툴팁에만 보일 원문을 단다 (빈 원문은 달지 않는다).
    // Windows 백엔드는 원문을 따로 두지 않는다 (OS 문구가 이미 OS 언어다).
    #[cfg_attr(windows, allow(dead_code))]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        self.detail = (!detail.is_empty()).then_some(detail);
        self
    }

    pub fn is_auth_canceled(&self) -> bool {
        self.kind == ErrorKind::AuthCanceled
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }

    /// 문구만 바꾸고 종류·원문은 그대로 둔다 (예: 앞에 한 일을 붙임).
    pub fn map(mut self, f: impl FnOnce(&str) -> String) -> Self {
        self.message = f(&self.message);
        self
    }
}

/// 백엔드 안쪽의 문구 오류(검증 이유 등)는 실패로 본다.
impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::failed(message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Deref for Error {
    type Target = str;

    fn deref(&self) -> &str {
        &self.message
    }
}

impl PartialEq<str> for Error {
    fn eq(&self, other: &str) -> bool {
        self.message == other
    }
}

impl PartialEq<&str> for Error {
    fn eq(&self, other: &&str) -> bool {
        self.message == *other
    }
}

/// [`crate::model::RouteKey`] 의 OS 별 부분. Windows: 비어 있음, Linux: 메트릭과 테이블.
pub use imp::KeyPart;
/// 영구 라우트 저장소를 한 번 읽은 상태 (Linux: NM 스냅숏, Windows: 비어 있음). 화면이 들고 있다가
/// 묶음 목록·폼 안내에 쓴다. [`load_persistent_state`] 는 오래 걸릴 수 있어 화면이 작업 스레드에서 부른다.
pub use imp::PersistentState;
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
    /// 영구 라우트를 어디에 어떻게 저장하는지. 화면의 영구 탭·폼·확인 창 문구와 순서가 이 값을 따른다.
    pub persistent_mode: PersistentMode,
    /// 라우트를 바꾸는 호출을 작업 스레드에서 부를지 (Linux: pkexec·polkit 인증을 기다리는 동안 화면이 굳지 않게).
    /// Windows 는 지금처럼 화면 스레드에서 바로 부른다.
    pub background_writes: bool,
}

/// 영구 라우트 저장 방식 (docs/LINUX.md 6절).
// OS 마다 하나만 만든다.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistentMode {
    /// Windows: 레지스트리(`route -p` 저장소). 활성 라우트와 따로 저장하고 IPv4 + 게이트웨이만 담는다.
    /// 항목을 지워도 활성 라우트는 남는다. 목록은 [`persistent_list`].
    Registry,
    /// Linux: NetworkManager 연결 프로필의 `route-data`. IPv4·IPv6·on-link 를 담는다.
    /// 저장하면 NM 이 그 장치에 다시 적용(Reapply)해 활성 라우트를 설치하고, 지우면 활성 라우트도 지운다.
    /// 목록은 프로필별 묶음 [`persistent_groups`].
    Profiles,
}

/// 영구 라우트 저장 단위 하나 (Linux: NM 연결 프로필). [`PersistentMode::Profiles`] 에서만 쓴다.
#[derive(Clone, Debug, Default)]
pub struct PersistentGroup {
    /// 프로필 이름.
    pub name: String,
    /// "저장 위치" 문구 (예: `/etc/netplan/90-NM-<uuid>.yaml (netplan)`).
    pub storage: String,
    /// 이 프로필이 지금 활성인 장치 이름.
    pub devices: Vec<String>,
    /// 묶음 머리에 보일 주의 (메모리 전용 등).
    pub note: Option<String>,
    /// 이 묶음을 바꿀 수 없는 이유 (외부 연결 등). 있으면 삭제 버튼을 끈다.
    pub locked: Option<String>,
    pub entries: Vec<PersistentEntry>,
}

/// 영구 라우트 항목 하나 (Linux: `ipv4.route-data` / `ipv6.route-data` 의 한 항목).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersistentEntry {
    pub dest: IpAddr,
    pub prefix_len: u8,
    /// `None` 이면 on-link.
    pub gateway: Option<IpAddr>,
    /// `None` 이면 연결의 기본 메트릭.
    pub metric: Option<u32>,
    /// `None` 이면 연결의 기본 테이블(보통 main).
    pub table: Option<u32>,
    /// 그 밖의 속성 `(이름, 값)` (보기 전용).
    pub attrs: Vec<(String, String)>,
    /// 묶음(프로필) 이름.
    pub group: String,
    /// 묶음의 식별자 (Linux: 프로필 uuid). 같은 묶음의 항목은 한 번에 지운다.
    pub group_id: String,
    /// 백엔드가 지울 때 쓰는 식별자 (Linux: `nm|<uuid>|<항목>`).
    pub id: String,
    /// 이 항목이 지금 적용되는 장치 번호 (프로필이 활성인 장치).
    pub if_indexes: Vec<u32>,
}

impl PersistentEntry {
    /// `10.0.0.0/8` 형식.
    pub fn dest_text(&self) -> String {
        format!("{}/{}", self.dest, self.prefix_len)
    }

    /// 확인 창 등에 쓰는 한 줄 요약.
    pub fn summary(&self) -> String {
        let gateway = self
            .gateway
            .map_or_else(|| text::ON_LINK.to_owned(), |g| g.to_string());
        let metric = self.metric.map_or_else(
            || t("persistent.metric_default_inline").to_owned(),
            |m| m.to_string(),
        );
        tf(
            "confirm.profile_summary",
            &[
                ("target", &self.dest_text()),
                ("gateway", &gateway),
                ("metric", &metric),
            ],
        )
    }
}

/// 영구 저장 전에 폼에 보일 것 ([`persistent_add_check`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersistentAddCheck {
    /// 저장할 수 없는 이유. 있으면 폼의 적용 버튼을 끈다.
    pub blocked: Option<String>,
    /// 어디에 저장되는지 (안내).
    pub target: Option<String>,
    /// 주의 (메모리 전용 프로필에 새 파일이 생김, Reapply 가 다른 라우트를 지움 등).
    pub warnings: Vec<String>,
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
    /// Linux(도우미나 pkexec 가 설치되어 있지 않음): 보기만 한다.
    ReadOnly,
    /// Linux(AppImage 로 실행): 도우미가 설치되어 있어도 보기만 한다 (docs/LINUX.md 1·9절).
    AppImage,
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
pub fn list_routes() -> Result<Vec<Route>, Error> {
    imp::list_routes()
}

/// 인터페이스 목록 (별칭, 메트릭, 주소 포함).
pub fn list_interfaces() -> Result<Vec<Interface>, Error> {
    imp::list_interfaces()
}

// ---------------------------------------------------------------------------
// 활성 테이블 변경
// ---------------------------------------------------------------------------

/// 활성 라우팅 테이블에 라우트를 추가한다 (재부팅 시 사라짐).
pub fn add_route(spec: &RouteSpec) -> Result<(), Error> {
    imp::add_route(spec)
}

/// 기존 라우트를 폼의 사양으로 바꾼다 (활성 테이블만. 영구 항목은 화면이 따로 다룬다).
///
/// - Windows (v0.2.1 과 같은 순서): 키(대상/게이트웨이/인터페이스)가 같으면 메트릭만 바꾸고,
///   키가 바뀌면 새 라우트를 추가한 뒤 성공했을 때만 기존 라우트를 지운다.
/// - Linux (docs/LINUX.md 4절): 게이트웨이·장치만 바뀌면 `NLM_F_REPLACE`, 대상·메트릭이 바뀌면
///   "추가(EXCL) → 옛 라우트 정확히 삭제", 같은 대상·메트릭 라우트가 여럿이면 막는다.
pub fn edit_route(old: &Route, spec: &RouteSpec) -> Result<(), Error> {
    imp::edit_route(old, spec)
}

/// 활성 라우팅 테이블에서 라우트를 삭제한다.
pub fn delete_route(route: &Route) -> Result<(), Error> {
    imp::delete_route(route)
}

/// [`delete_route`] 와 같고, 실패 문구의 작업 이름만 `op`(사전 키)로 바꾼다.
/// 예: 편집에서 영구 라우트로 저장한 뒤 옛 라우트를 지울 때 "기존 라우트 삭제 실패 · …".
pub fn delete_route_as(route: &Route, op: &str) -> Result<(), Error> {
    imp::delete_route_as(route, op)
}

/// 편집에서 새 라우트를 추가한 뒤 옛 라우트를 지우다 실패했을 때의 문구 (Windows·Linux 공통).
/// `error` 는 [`delete_route_as`] 에 `"op.delete_old_route"` 를 준 실패다. 그래서 저장 길(영구 라우트로 저장한 뒤
/// 옛 라우트 삭제, `app.rs`)과 같은 "기존 라우트 삭제 실패 · {이유}" 로 끝난다:
/// "새 라우트를 추가했습니다 · 기존 라우트 삭제 실패 · {이유}". 인증 취소면 그 안내 (종류도 취소).
// Windows 백엔드는 인증 취소를 만들지 않지만 같은 함수를 거친다.
fn new_added_but(error: Error) -> Error {
    if error.is_auth_canceled() {
        Error::canceled(t("error.new_added_canceled"))
    } else {
        error.map(|m| tf("error.new_added_delete_failed", &[("error", m)]))
    }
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

/// "지금만" 추가·편집할 때 폼에 보일 경고 (Linux: NetworkManager 가 관리하는 장치, `state` 로 판단).
pub fn add_route_warning(state: &PersistentState, spec: &RouteSpec) -> Option<String> {
    imp::add_route_warning(state, spec)
}

// ---------------------------------------------------------------------------
// 영구 라우트 (`caps().persistent` 가 false 면 목록은 비어 있다)
// ---------------------------------------------------------------------------

pub fn persistent_list() -> Result<Vec<PersistentRoute>, Error> {
    imp::persistent_list()
}

/// 영구 라우트를 저장한다. 같은 대상/마스크/게이트웨이 항목이 있으면 교체한다.
/// Windows: 레지스트리에만 쓴다 (활성 라우트는 화면이 먼저 넣는다).
/// Linux: 장치의 활성 NM 프로필에 저장하고 Reapply 한다. 활성 라우트는 NM 이 설치한다.
pub fn persistent_add(spec: &RouteSpec) -> Result<(), Error> {
    imp::persistent_add(spec)
}

/// 영구 라우트 항목을 지운다. Windows: 활성 테이블은 건드리지 않음.
/// Linux: 레지스트리 모양의 항목(시험용)을 NM 프로필에서 지우고 Reapply 한다 (활성 라우트도 지워진다).
pub fn persistent_delete(entry: &PersistentRoute) -> Result<(), Error> {
    imp::persistent_delete(entry)
}

// ---------------------------------------------------------------------------
// 영구 라우트: 프로필 방식 (`PersistentMode::Profiles`, Linux NetworkManager).
// Windows 에는 빈 구현만 있고 화면이 부르지 않는다.
// ---------------------------------------------------------------------------

/// 영구 라우트 저장소를 읽는다 (Linux: NM D-Bus 를 여러 번 부른다. 작업 스레드에서 부를 것).
pub fn load_persistent_state() -> Result<PersistentState, Error> {
    imp::load_persistent_state()
}

/// 저장 단위(프로필)별 영구 라우트.
pub fn persistent_groups(state: &PersistentState) -> Vec<PersistentGroup> {
    imp::persistent_groups(state)
}

/// `spec` 을 영구로 저장할 수 있는지와, 폼에 알릴 것.
pub fn persistent_add_check(state: &PersistentState, spec: &RouteSpec) -> PersistentAddCheck {
    imp::persistent_add_check(state, spec)
}

/// 이 활성 라우트가 영구 항목 `entry` 로 설치된 것인지 (대상·다음 홉·장치·메트릭·테이블).
pub fn entry_matches(entry: &PersistentEntry, route: &Route) -> bool {
    imp::entry_matches(entry, route)
}

/// 영구 항목들을 지운다. 묶음마다 한 번 저장하고 다시 적용한다 (Linux: 활성 라우트도 지워진다).
pub fn persistent_remove(entries: &[PersistentEntry]) -> Result<(), Error> {
    imp::persistent_remove(entries)
}

/// 영구 항목 `old` 를 `spec` 으로 바꾼다 (같은 프로필이면 한 번에, 장치가 바뀌면 새 프로필에 넣은 뒤 옛 항목을 지운다).
pub fn persistent_replace(old: &PersistentEntry, spec: &RouteSpec) -> Result<(), Error> {
    imp::persistent_replace(old, spec)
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
pub fn relaunch_elevated() -> Result<(), Error> {
    imp::relaunch_elevated()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Lang};

    /// `delete_route_as(old, "op.delete_old_route")` 가 만드는 실패 (Linux 꼴. Windows 는 이유 뒤에 오류 번호가 붙는다).
    fn old_route_delete_failed(reason: &str) -> Error {
        Error::failed(tf(
            "error.op_failed",
            &[("op", t("op.delete_old_route")), ("reason", reason)],
        ))
    }

    /// 편집에서 새 라우트를 추가한 뒤 옛 라우트 삭제가 실패: 작업 이름은 "기존 라우트 삭제" 이고, 영구 라우트로
    /// 저장한 뒤 옛 라우트 삭제가 실패한 길(`error.persistent_saved_delete_failed`)과 같은 끝이다. 두 OS 모두 이
    /// 함수를 거친다.
    #[test]
    fn new_added_then_old_route_delete_failed() {
        let added = new_added_but(old_route_delete_failed("x"));
        assert!(!added.is_auth_canceled());
        assert_eq!(
            added,
            "새 라우트를 추가했습니다 · 기존 라우트 삭제 실패 · x"
        );
        let saved = tf(
            "error.persistent_saved_delete_failed",
            &[("error", old_route_delete_failed("x").message())],
        );
        let tail = "기존 라우트 삭제 실패 · x";
        assert!(
            added.ends_with(tail) && saved.ends_with(tail),
            "{added} / {saved}"
        );

        let canceled = new_added_but(Error::canceled(t("error.auth_canceled")));
        assert!(canceled.is_auth_canceled());
        assert_eq!(
            canceled,
            "새 라우트를 추가했습니다 · 인증을 취소해 기존 라우트는 삭제하지 않았습니다"
        );

        let _en = i18n::test_lang(Lang::En);
        assert_eq!(
            new_added_but(old_route_delete_failed("x")),
            "Added the new route · Could not delete the old route · x"
        );
    }
}
