//! Windows 백엔드: IP Helper(`route`), 레지스트리 영구 라우트(`persist`), UAC(`elevate`).
//! 동작은 v0.2.1 과 같다. 여기서는 경계(`platform`)의 함수 모양에 맞춰 잇기만 한다.

mod elevate;
mod persist;
mod route;

use std::net::IpAddr;

use super::{CommandStyle, EditMode, PlatformCaps};
use crate::model::{PersistentRoute, Route, RouteSpec, prefix_to_mask_v4};

pub use elevate::{is_elevated, relaunch_as_admin as relaunch_elevated};
pub use route::{add_route, delete_route, list_interfaces, list_routes, set_metric};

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
        os_name: "Windows",
        interface_metric: true,
        persistent: true,
        edit_mode: EditMode::RelaunchElevated,
        command_style: CommandStyle::Windows,
    }
}

pub fn persistent_list() -> Result<Vec<PersistentRoute>, String> {
    persist::list()
}

/// 레지스트리 저장소는 IPv4 + 게이트웨이 라우트만 담는다 (화면의 폼이 먼저 막는다).
/// 메트릭은 `route -p`처럼 1 이상으로 저장한다.
pub fn persistent_add(spec: &RouteSpec) -> Result<(), String> {
    let (IpAddr::V4(dest), Some(IpAddr::V4(gw))) = (spec.dest, spec.gateway) else {
        return Err("영구 라우트는 게이트웨이가 있는 IPv4 라우트만 지원합니다.".to_owned());
    };
    persist::add(
        dest,
        prefix_to_mask_v4(spec.prefix_len),
        gw,
        spec.metric.max(1),
    )
}

pub fn persistent_delete(entry: &PersistentRoute) -> Result<(), String> {
    persist::remove(&entry.value_name)
}
