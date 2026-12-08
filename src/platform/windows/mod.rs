//! Windows 백엔드: IP Helper(`route`), 레지스트리 영구 라우트(`persist`), UAC(`elevate`).
//! 동작은 v0.2.1 과 같다. 여기서는 경계(`platform`)의 함수 모양에 맞춰 잇기만 한다.

mod elevate;
mod persist;
mod route;

use std::net::IpAddr;

use super::{
    CommandStyle, EditMode, Error, PersistentAddCheck, PersistentEntry, PersistentGroup,
    PersistentMode, PlatformCaps, RouteNotes,
};
use crate::i18n::t;
use crate::model::{PersistentRoute, Route, RouteSpec, prefix_to_mask_v4};
use crate::text;

pub use elevate::{is_elevated, relaunch_as_admin as relaunch_elevated};
pub use route::{add_route, delete_route, delete_route_as, list_interfaces, list_routes};

/// 수정/삭제 시 그대로 API에 돌려주는 원본 행.
pub type RawRoute = windows::Win32::NetworkManagement::IpHelper::MIB_IPFORWARD_ROW2;

/// Windows 의 라우트 키는 대상/다음 홉/인터페이스뿐이다 (메트릭은 `SetIpForwardEntry2`로 바꾸는 값).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyPart;

pub fn route_key_part(_route: &Route) -> KeyPart {
    KeyPart
}

pub fn spec_key_part(_spec: &RouteSpec) -> KeyPart {
    KeyPart
}

pub fn caps() -> PlatformCaps {
    PlatformCaps {
        os_name: text::OS_WINDOWS,
        interface_metric: true,
        persistent: true,
        edit_mode: EditMode::RelaunchElevated,
        command_style: CommandStyle::Windows,
        max_metric: 9999,
        route_filters: false,
        persistent_mode: PersistentMode::Registry,
        // v0.2.1 처럼 화면 스레드에서 바로 부른다 (이미 관리자 권한으로 실행 중이라 기다릴 인증이 없다).
        background_writes: false,
    }
}

/// v0.2.1 의 `App::apply_form` 편집 순서 그대로: 키가 같으면 메트릭만 바꾸고(`SetIpForwardEntry2`),
/// 키가 바뀌면 새 라우트를 먼저 만들고 성공했을 때만 기존 것을 지운다.
pub fn edit_route(old: &Route, spec: &RouteSpec) -> Result<(), Error> {
    if old.key() == spec.key() {
        if old.metric != spec.metric {
            route::set_metric(old, spec.metric)?;
        }
    } else {
        // 새 라우트를 먼저 만들고 성공했을 때만 기존 것을 지운다. 실패 문구는
        // "새 라우트를 추가했습니다 · 기존 라우트 삭제 실패 · {이유}" (저장 길과 같은 끝, Linux 와 같음).
        add_route(spec)?;
        delete_route_as(old, "op.delete_old_route").map_err(super::new_added_but)?;
    }
    Ok(())
}

/// Windows 는 묶을 것이 없다 (이미 관리자 권한으로 실행 중).
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    f()
}

/// Windows 는 행마다 덧붙이거나 막을 것이 없다.
pub fn route_notes(_route: &Route, _all: &[Route]) -> RouteNotes {
    RouteNotes::default()
}

/// 화면의 Windows 문구(`route ADD`/`netsh`)를 쓴다.
pub fn route_command(_route: &Route, _name: &dyn Fn(u32) -> String) -> Option<String> {
    None
}

pub fn add_route_warning(_state: &PersistentState, _spec: &RouteSpec) -> Option<String> {
    None
}

pub fn persistent_list() -> Result<Vec<PersistentRoute>, Error> {
    persist::list()
}

/// 레지스트리 저장소는 IPv4 + 게이트웨이 라우트만 담는다 (화면의 폼이 먼저 막는다).
/// 메트릭은 `route -p`처럼 1 이상으로 저장한다.
pub fn persistent_add(spec: &RouteSpec) -> Result<(), Error> {
    let (IpAddr::V4(dest), Some(IpAddr::V4(gw))) = (spec.dest, spec.gateway) else {
        return Err(Error::failed(t("form.err_persistent_ipv4_gateway")));
    };
    persist::add(
        dest,
        prefix_to_mask_v4(spec.prefix_len),
        gw,
        spec.metric.max(1),
    )
}

pub fn persistent_delete(entry: &PersistentRoute) -> Result<(), Error> {
    persist::remove(&entry.value_name)
}

// ---------------------------------------------------------------------------
// 프로필 방식 영구 라우트 (`PersistentMode::Profiles`): Windows 는 레지스트리 방식이라 쓰지 않는다.
// 화면은 `PersistentMode::Registry` 에서 이 함수들을 부르지 않는다.
// ---------------------------------------------------------------------------

/// Windows 는 들고 있을 상태가 없다 (Linux 와 같은 모양으로 `Default` 로 만든다).
#[derive(Clone, Debug, Default)]
pub struct PersistentState {
    _empty: (),
}

fn profiles_unsupported() -> Error {
    Error::failed(t("windows.profiles_unsupported"))
}

pub fn load_persistent_state() -> Result<PersistentState, Error> {
    Ok(PersistentState::default())
}

pub fn persistent_groups(_state: &PersistentState) -> Vec<PersistentGroup> {
    Vec::new()
}

pub fn persistent_add_check(_state: &PersistentState, _spec: &RouteSpec) -> PersistentAddCheck {
    PersistentAddCheck::default()
}

pub fn entry_matches(_entry: &PersistentEntry, _route: &Route) -> bool {
    false
}

pub fn persistent_remove(_entries: &[PersistentEntry]) -> Result<(), Error> {
    Err(profiles_unsupported())
}

pub fn persistent_replace(_old: &PersistentEntry, _spec: &RouteSpec) -> Result<(), Error> {
    Err(profiles_unsupported())
}
