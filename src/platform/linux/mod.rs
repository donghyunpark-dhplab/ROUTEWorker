//! Linux 백엔드 (빈 구현, docs/LINUX.md 10절 1단계).
//!
//! 목록은 비어 있고 변경은 "아직 구현되지 않음" 오류를 돌려준다. 2단계에서 netlink 읽기
//! (`routes.rs`)와 도우미(`helper_client.rs`), 3단계에서 NetworkManager(`nm.rs`)가 들어온다.

use super::{CommandStyle, EditMode, PlatformCaps};
use crate::model::{Interface, PersistentRoute, Route, RouteSpec};

/// 커널의 main 라우팅 테이블 번호 (`RT_TABLE_MAIN`).
const RT_TABLE_MAIN: u32 = 254;

/// 수정/삭제 때 쓸 원본 정보. 2단계에서 프로토콜·스코프·타입 등이 더해진다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawRoute {
    pub table: u32,
}

/// Linux 는 메트릭과 테이블도 라우트 키의 일부다 (docs/LINUX.md 3·4절).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyPart {
    pub metric: u32,
    pub table: u32,
}

pub fn route_key_part(route: &Route) -> KeyPart {
    KeyPart {
        metric: route.metric,
        table: route.raw.table,
    }
}

/// RouteWorker 가 만드는 라우트는 항상 main 테이블에 들어간다.
pub fn spec_key_part(spec: &RouteSpec) -> KeyPart {
    KeyPart {
        metric: spec.metric,
        table: RT_TABLE_MAIN,
    }
}

pub fn caps() -> PlatformCaps {
    PlatformCaps {
        os_name: "Linux",
        interface_metric: false,
        persistent: false,
        edit_mode: EditMode::ReadOnly,
        command_style: CommandStyle::IpRoute,
    }
}

fn not_implemented(what: &str) -> String {
    format!("{what} 실패: Linux 판에서는 아직 구현되지 않았습니다.")
}

pub fn list_routes() -> Result<Vec<Route>, String> {
    Ok(Vec::new())
}

pub fn list_interfaces() -> Result<Vec<Interface>, String> {
    Ok(Vec::new())
}

pub fn add_route(_spec: &RouteSpec) -> Result<(), String> {
    Err(not_implemented("라우트 추가"))
}

pub fn set_metric(_route: &Route, _metric: u32) -> Result<(), String> {
    Err(not_implemented("메트릭 변경"))
}

pub fn delete_route(_route: &Route) -> Result<(), String> {
    Err(not_implemented("라우트 삭제"))
}

pub fn persistent_list() -> Result<Vec<PersistentRoute>, String> {
    Ok(Vec::new())
}

pub fn persistent_add(_spec: &RouteSpec) -> Result<(), String> {
    Err(not_implemented("영구 라우트 저장"))
}

pub fn persistent_delete(_entry: &PersistentRoute) -> Result<(), String> {
    Err(not_implemented("영구 라우트 삭제"))
}

/// 도우미가 없으므로 편집할 수 없다.
pub fn is_elevated() -> bool {
    false
}

/// Linux 는 화면을 다시 띄우지 않는다 (편집할 때 도우미가 pkexec 인증을 받는다).
pub fn relaunch_elevated() -> Result<(), String> {
    Err(not_implemented("관리자 권한으로 다시 시작"))
}
