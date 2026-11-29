//! Linux 백엔드 (docs/LINUX.md 4·5절, 10절 2단계).
//!
//! - 읽기: netlink 덤프, 일반 권한 (`routes.rs`, `netlink.rs`).
//! - 쓰기: 권한 도우미를 pkexec 로 띄워 한 줄 JSON 을 보낸다 (`helper_client.rs`, `proto.rs`,
//!   `src/bin/routeworker-helper.rs`). 도우미가 없으면 보기 전용이다.
//! - 영구 라우트(NetworkManager)는 3단계에서 `nm.rs` 로 들어온다. 지금은 목록이 비어 있다.

mod helper_client;
// 두 파일은 도우미와 함께 쓴다. 도우미 쪽 코드(명령 검증·라우트 변경)는 화면에서는 시험에서만 부른다.
#[allow(dead_code)]
mod netlink;
#[allow(dead_code)]
mod proto;
mod routes;

#[cfg(test)]
mod container_tests;

use std::net::IpAddr;

use self::helper_client::error_text;
use self::netlink::{RTN_UNICAST, TABLE_MAIN};
use self::proto::{Hop, Request};
use super::{CommandStyle, EditMode, PlatformCaps, RouteHop, RouteNotes};
use crate::model::{Interface, PersistentRoute, Route, RouteSpec};

/// 다중 경로 라우트의 nexthop 하나 (덤프 순서대로).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NextHop {
    pub gateway: Option<IpAddr>,
    pub if_index: u32,
    pub dead: bool,
    pub linkdown: bool,
    pub weight: u16,
}

/// 수정/삭제 때 쓸 원본 정보 (커널 덤프의 칸).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawRoute {
    pub table: u32,
    /// `rtm_protocol` (`RTPROT_*`).
    pub protocol: u8,
    /// `rtm_scope`.
    pub scope: u8,
    /// `rtm_type` (`RTN_*`): unicast, blackhole, unreachable, prohibit, local ...
    pub kind: u8,
    pub tos: u8,
    /// 라우트 플래그 `linkdown`, 또는 다중 경로의 모든 nexthop 이 dead/linkdown.
    pub linkdown: bool,
    /// 다중 경로 nexthop (둘 이상일 때만).
    pub hops: Vec<NextHop>,
    /// nexthop 객체 id (`ip nexthop`).
    pub nhid: Option<u32>,
}

/// Linux 라우트 키의 OS 별 부분 (docs/LINUX.md 3·4절): 메트릭과 테이블, 그리고 같은 대상·메트릭에서
/// 라우트를 가르는 TOS·종류·nexthop 지정. scope 와 linkdown 은 상태라 키에 넣지 않는다
/// (링크가 오르내릴 때 선택이 풀리지 않게).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyPart {
    /// IPv6 의 0 은 1024 로 바꾼 값 (커널이 그렇게 저장한다).
    pub metric: u32,
    pub table: u32,
    pub tos: u8,
    pub kind: u8,
    pub nhid: Option<u32>,
    pub hops: Vec<(Option<IpAddr>, u32)>,
}

pub fn route_key_part(route: &Route) -> KeyPart {
    KeyPart {
        metric: netlink::normalize_metric(route.dest, route.metric),
        table: route.raw.table,
        tos: route.raw.tos,
        kind: route.raw.kind,
        nhid: route.raw.nhid,
        hops: route
            .raw
            .hops
            .iter()
            .map(|h| (h.gateway, h.if_index))
            .collect(),
    }
}

/// RouteWorker 가 만드는 라우트는 항상 main 테이블의 단일 경로 unicast 다.
pub fn spec_key_part(spec: &RouteSpec) -> KeyPart {
    KeyPart {
        metric: netlink::normalize_metric(spec.dest, spec.metric),
        table: TABLE_MAIN,
        tos: 0,
        kind: RTN_UNICAST,
        nhid: None,
        hops: Vec::new(),
    }
}

pub fn caps() -> PlatformCaps {
    PlatformCaps {
        os_name: "Linux",
        interface_metric: false,
        persistent: false,
        edit_mode: if helper_client::launch().is_some() {
            EditMode::Helper
        } else {
            EditMode::ReadOnly
        },
        command_style: CommandStyle::IpRoute,
        max_metric: u32::MAX,
        route_filters: true,
    }
}

// ---------------------------------------------------------------------------
// 조회
// ---------------------------------------------------------------------------

/// 모든 테이블을 읽는다. 화면이 main(기본)/모든 테이블 필터를 건다.
pub fn list_routes() -> Result<Vec<Route>, String> {
    routes::list_routes(routes::Tables::All)
}

pub fn list_interfaces() -> Result<Vec<Interface>, String> {
    routes::list_interfaces()
}

// ---------------------------------------------------------------------------
// 변경 (도우미)
// ---------------------------------------------------------------------------

fn add_request(spec: &RouteSpec) -> Request {
    Request::Add {
        dest: spec.dest,
        prefix: spec.prefix_len,
        gateway: spec.gateway,
        ifindex: spec.if_index,
        metric: spec.metric,
        table: TABLE_MAIN,
    }
}

fn replace_request(spec: &RouteSpec) -> Request {
    Request::Replace {
        dest: spec.dest,
        prefix: spec.prefix_len,
        gateway: spec.gateway,
        ifindex: spec.if_index,
        metric: spec.metric,
        table: TABLE_MAIN,
    }
}

/// 덤프에서 얻은 키를 모두 담은 삭제 명령. 다중 경로는 nexthop 전부(통째 삭제), nhid 라우트는 id 로.
fn delete_request(route: &Route) -> Request {
    let raw = &route.raw;
    let (gateway, ifindex) = if raw.hops.is_empty() && raw.nhid.is_none() {
        (
            (!route.is_on_link()).then_some(route.next_hop),
            route.if_index,
        )
    } else {
        (None, 0)
    };
    Request::Delete {
        dest: route.dest,
        prefix: route.prefix_len,
        gateway,
        ifindex,
        metric: route.metric,
        table: raw.table,
        protocol: raw.protocol,
        tos: raw.tos,
        nexthops: if raw.nhid.is_some() {
            Vec::new()
        } else {
            raw.hops
                .iter()
                .map(|h| Hop {
                    gateway: h.gateway,
                    ifindex: h.if_index,
                })
                .collect()
        },
        nhid: raw.nhid,
    }
}

fn helper_call(what: &str, request: &Request) -> Result<(), String> {
    helper_client::call(request).map_err(|e| error_text(what, &e))
}

pub fn add_route(spec: &RouteSpec) -> Result<(), String> {
    helper_call("라우트 추가", &add_request(spec))
}

pub fn delete_route(route: &Route) -> Result<(), String> {
    if let Some(reason) = delete_block_reason(route) {
        return Err(format!("라우트 삭제 실패: {reason}"));
    }
    helper_call("라우트 삭제", &delete_request(route))
}

/// 편집 절차 (docs/LINUX.md 4절). [`plan_edit`] 가 고른다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditPlan {
    /// 바뀐 것이 없다.
    Unchanged,
    /// 대상·메트릭이 같고 게이트웨이·장치만 바뀌며 같은 키의 라우트가 하나뿐: `NLM_F_REPLACE` (원자적).
    Replace,
    /// 대상·메트릭이 바뀜: 새 라우트를 EXCL 로 추가하고, 성공하면 옛 라우트를 정확히 지정해 지운다.
    AddThenDelete,
}

/// 커널이 같은 라우트로 보는 키 (패밀리는 대상 주소에 들어 있다).
fn kernel_key(route: &Route) -> (IpAddr, u8, u8, u32, u32) {
    (
        route.dest,
        route.prefix_len,
        route.raw.tos,
        route.raw.table,
        netlink::normalize_metric(route.dest, route.metric),
    )
}

/// 같은 키(대상·메트릭·테이블·TOS)를 가진 라우트 수 (자신 포함).
fn same_key_count(route: &Route, all: &[Route]) -> usize {
    let key = kernel_key(route);
    all.iter().filter(|r| kernel_key(r) == key).count()
}

fn type_name(kind: u8) -> String {
    match kind {
        netlink::RTN_UNICAST => "unicast".to_owned(),
        netlink::RTN_LOCAL => "local".to_owned(),
        netlink::RTN_BROADCAST => "broadcast".to_owned(),
        netlink::RTN_ANYCAST => "anycast".to_owned(),
        netlink::RTN_MULTICAST => "multicast".to_owned(),
        netlink::RTN_BLACKHOLE => "blackhole".to_owned(),
        netlink::RTN_UNREACHABLE => "unreachable".to_owned(),
        netlink::RTN_PROHIBIT => "prohibit".to_owned(),
        netlink::RTN_THROW => "throw".to_owned(),
        k => format!("type {k}"),
    }
}

/// "유형" 열에 덧붙이는 종류 이름 (unicast 는 비움).
fn type_text(kind: u8) -> Option<String> {
    match kind {
        netlink::RTN_UNICAST => None,
        netlink::RTN_BLACKHOLE => Some("차단(blackhole)".to_owned()),
        netlink::RTN_UNREACHABLE => Some("도달 불가(unreachable)".to_owned()),
        netlink::RTN_PROHIBIT => Some("금지(prohibit)".to_owned()),
        k => Some(type_name(k)),
    }
}

/// 이 라우트를 편집할 수 없는 이유 (화면은 버튼을 끄고 이 문구를 보인다).
pub fn edit_block_reason(route: &Route, all: &[Route]) -> Option<String> {
    let raw = &route.raw;
    if raw.table != TABLE_MAIN {
        return Some(format!(
            "main 이 아닌 테이블({})의 라우트는 편집할 수 없습니다",
            routes::table_name(raw.table)
        ));
    }
    if raw.kind != RTN_UNICAST {
        return Some(format!(
            "{} 라우트는 편집할 수 없습니다",
            type_name(raw.kind)
        ));
    }
    if !raw.hops.is_empty() {
        return Some(
            "다중 경로 라우트는 편집할 수 없습니다 (통째 삭제만 할 수 있습니다)".to_owned(),
        );
    }
    if let Some(id) = raw.nhid {
        return Some(format!(
            "nexthop 객체(nhid {id})를 쓰는 라우트는 편집할 수 없습니다 (삭제만 할 수 있습니다)"
        ));
    }
    if raw.tos != 0 {
        return Some("TOS 가 지정된 라우트는 편집할 수 없습니다".to_owned());
    }
    let same = same_key_count(route, all);
    if same > 1 {
        return Some(format!(
            "같은 대상·메트릭의 라우트가 {same}개 있어 편집할 수 없습니다. 삭제한 뒤 다시 추가하세요"
        ));
    }
    None
}

/// 이 라우트를 지울 수 없는 이유.
pub fn delete_block_reason(route: &Route) -> Option<String> {
    let raw = &route.raw;
    if raw.table != TABLE_MAIN {
        return Some(format!(
            "main 이 아닌 테이블({})의 라우트는 지울 수 없습니다",
            routes::table_name(raw.table)
        ));
    }
    if raw.kind != RTN_UNICAST {
        return Some(format!("{} 라우트는 지울 수 없습니다", type_name(raw.kind)));
    }
    if raw.protocol == netlink::PROTO_UNSPEC {
        return Some("프로토콜이 지정되지 않은 라우트는 정확히 지정해 지울 수 없습니다".to_owned());
    }
    None
}

/// 편집 절차를 고른다 (순수 함수). `all` 은 지금의 라우트 목록이다.
pub fn plan_edit(old: &Route, spec: &RouteSpec, all: &[Route]) -> Result<EditPlan, String> {
    if let Some(reason) = edit_block_reason(old, all) {
        return Err(format!("{reason}."));
    }
    let new_key = (
        spec.dest,
        spec.prefix_len,
        0,
        TABLE_MAIN,
        netlink::normalize_metric(spec.dest, spec.metric),
    );
    if new_key != kernel_key(old) {
        Ok(EditPlan::AddThenDelete)
    } else if spec.key() == old.key() {
        // 대상·메트릭에 더해 게이트웨이·장치까지 같다.
        Ok(EditPlan::Unchanged)
    } else {
        Ok(EditPlan::Replace)
    }
}

/// 라우트를 편집한다. 지금 커널 상태를 다시 읽어 절차를 고르고, 두 단계가 필요하면 도우미 한 번에 보낸다.
pub fn edit_route(old: &Route, spec: &RouteSpec) -> Result<(), String> {
    let current = routes::list_routes(routes::Tables::Main)?;
    // 목록을 읽은 사이에 옛 라우트가 사라졌으면 멈춘다.
    let Some(old_now) = current.iter().find(|r| r.key() == old.key()) else {
        return Err(format!(
            "라우트 변경 실패: {}",
            helper_client::errno_hint(3, "")
        ));
    };
    match plan_edit(old_now, spec, &current).map_err(|e| format!("라우트 변경 실패: {e}"))? {
        EditPlan::Unchanged => Ok(()),
        EditPlan::Replace => helper_call("라우트 변경", &replace_request(spec)),
        EditPlan::AddThenDelete => helper_client::batch(|| {
            add_route(spec)?;
            helper_call("라우트 삭제", &delete_request(old_now))
                .map_err(|e| format!("새 라우트는 추가했지만 기존 라우트를 지우지 못했습니다: {e}"))
        }),
    }
}

/// `f` 안의 변경을 도우미 한 번 실행으로 보낸다 (인증 한 번).
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    helper_client::batch(f)
}

// ---------------------------------------------------------------------------
// 화면에 보일 것
// ---------------------------------------------------------------------------

pub fn route_notes(route: &Route, all: &[Route]) -> RouteNotes {
    let raw = &route.raw;
    RouteNotes {
        other_table: (raw.table != TABLE_MAIN).then(|| routes::table_name(raw.table)),
        link_down: Some(raw.linkdown),
        type_text: type_text(raw.kind),
        hops: raw
            .hops
            .iter()
            .map(|h| RouteHop {
                gateway: h.gateway,
                if_index: h.if_index,
                down: h.dead || h.linkdown,
                weight: h.weight,
            })
            .collect(),
        nhid: raw.nhid,
        no_edit: edit_block_reason(route, all),
        no_delete: delete_block_reason(route),
    }
}

/// `ip route add ...` (docs/LINUX.md 8절). 같은 라우트를 손으로 만들 때 쓸 명령이다.
pub fn route_command(route: &Route, name: &dyn Fn(u32) -> String) -> Option<String> {
    let raw = &route.raw;
    let mut cmd = String::from("ip route add ");
    if raw.kind != RTN_UNICAST {
        cmd.push_str(&type_name(raw.kind));
        cmd.push(' ');
    }
    cmd.push_str(&route.dest_text());
    if let Some(id) = raw.nhid {
        cmd.push_str(&format!(" nhid {id}"));
    } else if raw.hops.is_empty() {
        if !route.is_on_link() {
            cmd.push_str(&format!(" via {}", route.next_hop));
        }
        if route.if_index != 0 {
            cmd.push_str(&format!(" dev {}", name(route.if_index)));
        }
    }
    if raw.table != TABLE_MAIN {
        cmd.push_str(&format!(" table {}", routes::table_name(raw.table)));
    }
    cmd.push_str(&format!(" metric {} proto static", route.metric));
    // nexthop 은 맨 끝에 와야 한다.
    for hop in &raw.hops {
        cmd.push_str(" nexthop");
        if let Some(gw) = hop.gateway {
            cmd.push_str(&format!(" via {gw}"));
        }
        cmd.push_str(&format!(" dev {}", name(hop.if_index)));
        if hop.weight > 1 {
            cmd.push_str(&format!(" weight {}", hop.weight));
        }
    }
    Some(cmd)
}

/// **3단계(NetworkManager) 자리**: 이 장치를 NM 이 관리하는지. `None` 은 "모름".
/// 3단계에서 NM D-Bus(`GetDeviceByIpIface` → `Managed`)로 채운다 (docs/LINUX.md 6절).
pub fn device_managed_by_nm(_if_index: u32) -> Option<bool> {
    None
}

/// "지금만" 추가할 때 폼에 보일 경고. NM 이 관리하는 장치면 NM 이 다시 적용·재연결할 때 그 라우트를 지운다
/// (docs/LINUX.md 6절, 컨테이너 실측). 지금은 [`device_managed_by_nm`] 이 늘 `None` 이라 보이지 않는다.
pub fn add_route_warning(spec: &RouteSpec) -> Option<String> {
    (device_managed_by_nm(spec.if_index) == Some(true)).then(|| {
        "NetworkManager 가 관리하는 장치입니다. NM 이 다시 적용하거나 재연결할 때 이 라우트는 사라집니다 \
         — 영구로 저장하려면 영구 추가를 쓰세요."
            .to_owned()
    })
}

// ---------------------------------------------------------------------------
// 영구 라우트: 3단계(NetworkManager)
// ---------------------------------------------------------------------------

fn not_implemented(what: &str) -> String {
    format!("{what} 실패: Linux 판에서는 아직 구현되지 않았습니다.")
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

// ---------------------------------------------------------------------------
// 권한
// ---------------------------------------------------------------------------

/// 도우미가 있으면 편집할 수 있다 (실제 인증은 편집할 때 pkexec 가 묻는다).
pub fn is_elevated() -> bool {
    caps().edit_mode == EditMode::Helper
}

/// Linux 는 화면을 다시 띄우지 않는다 (편집할 때 도우미가 pkexec 인증을 받는다).
pub fn relaunch_elevated() -> Result<(), String> {
    Err(not_implemented("관리자 권한으로 다시 시작"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RouteKind;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn route(dest: &str, prefix: u8, gw: Option<&str>, oif: u32, metric: u32) -> Route {
        let dest = ip(dest);
        Route {
            dest,
            prefix_len: prefix,
            next_hop: gw.map(ip).unwrap_or(if dest.is_ipv4() {
                ip("0.0.0.0")
            } else {
                ip("::")
            }),
            if_index: oif,
            metric,
            kind: RouteKind::Static,
            raw: RawRoute {
                table: TABLE_MAIN,
                protocol: netlink::PROTO_STATIC,
                scope: 0,
                kind: RTN_UNICAST,
                ..Default::default()
            },
        }
    }

    fn spec(dest: &str, prefix: u8, gw: Option<&str>, oif: u32, metric: u32) -> RouteSpec {
        RouteSpec {
            dest: ip(dest),
            prefix_len: prefix,
            gateway: gw.map(ip),
            if_index: oif,
            metric,
        }
    }

    #[test]
    fn edit_plan_table() {
        let old = route("198.51.100.0", 24, Some("192.0.2.254"), 3, 100);
        let all = vec![old.clone()];
        let plan = |s: &RouteSpec| plan_edit(&old, s, &all);
        // 바뀐 것 없음
        assert_eq!(
            plan(&spec("198.51.100.0", 24, Some("192.0.2.254"), 3, 100)),
            Ok(EditPlan::Unchanged)
        );
        // 게이트웨이만 / 장치만 / 둘 다 / on-link 로 → 교체
        assert_eq!(
            plan(&spec("198.51.100.0", 24, Some("192.0.2.253"), 3, 100)),
            Ok(EditPlan::Replace)
        );
        assert_eq!(
            plan(&spec("198.51.100.0", 24, Some("192.0.2.254"), 4, 100)),
            Ok(EditPlan::Replace)
        );
        assert_eq!(
            plan(&spec("198.51.100.0", 24, None, 3, 100)),
            Ok(EditPlan::Replace)
        );
        // 메트릭 / 대상 / 프리픽스 / 패밀리가 바뀜 → 추가 후 삭제
        assert_eq!(
            plan(&spec("198.51.100.0", 24, Some("192.0.2.254"), 3, 200)),
            Ok(EditPlan::AddThenDelete)
        );
        assert_eq!(
            plan(&spec("198.51.101.0", 24, Some("192.0.2.254"), 3, 100)),
            Ok(EditPlan::AddThenDelete)
        );
        assert_eq!(
            plan(&spec("198.51.100.0", 25, Some("192.0.2.254"), 3, 100)),
            Ok(EditPlan::AddThenDelete)
        );
        assert_eq!(
            plan(&spec("2001:db8::", 32, None, 3, 100)),
            Ok(EditPlan::AddThenDelete)
        );
    }

    #[test]
    fn edit_plan_ipv6_metric_zero_is_1024() {
        let old = route("2001:db8::", 32, Some("2001:db8:1::1"), 3, 1024);
        let all = vec![old.clone()];
        assert_eq!(
            plan_edit(
                &old,
                &spec("2001:db8::", 32, Some("2001:db8:1::2"), 3, 0),
                &all
            ),
            Ok(EditPlan::Replace)
        );
        assert_eq!(
            plan_edit(
                &old,
                &spec("2001:db8::", 32, Some("2001:db8:1::1"), 3, 0),
                &all
            ),
            Ok(EditPlan::Unchanged)
        );
        // 키도 같다 (편집 폼이 같은 라우트로 본다).
        assert_eq!(
            old.key(),
            spec("2001:db8::", 32, Some("2001:db8:1::1"), 3, 0).key()
        );
    }

    #[test]
    fn edit_blocked_cases() {
        // 같은 대상·메트릭이 둘 (ip route append): 메트릭을 바꾸는 편집도 막는다 (LINUX.md 4절).
        let a = route("198.51.100.0", 24, Some("192.0.2.254"), 3, 100);
        let b = route("198.51.100.0", 24, Some("192.0.2.253"), 3, 100);
        let all = vec![a.clone(), b];
        for s in [
            spec("198.51.100.0", 24, Some("192.0.2.252"), 3, 100),
            spec("198.51.100.0", 24, Some("192.0.2.254"), 3, 300),
        ] {
            let err = plan_edit(&a, &s, &all).unwrap_err();
            assert!(err.contains("2개"), "{err}");
        }
        // 메트릭만 다른 두 라우트는 서로 다른 키다 (둘 다 편집 가능).
        let c = route("198.51.100.0", 24, Some("192.0.2.254"), 3, 200);
        let all = vec![a.clone(), c.clone()];
        assert_ne!(a.key(), c.key());
        assert!(edit_block_reason(&a, &all).is_none());
        assert!(edit_block_reason(&c, &all).is_none());

        let mut bh = route("203.0.113.0", 24, None, 0, 0);
        bh.raw.kind = netlink::RTN_BLACKHOLE;
        assert!(edit_block_reason(&bh, &[]).unwrap().contains("blackhole"));
        assert!(delete_block_reason(&bh).unwrap().contains("blackhole"));

        let mut mp = route("198.51.100.0", 24, None, 0, 5);
        mp.raw.hops = vec![
            NextHop {
                gateway: Some(ip("192.0.2.1")),
                if_index: 3,
                dead: false,
                linkdown: false,
                weight: 1,
            },
            NextHop {
                gateway: Some(ip("192.0.2.2")),
                if_index: 4,
                dead: false,
                linkdown: false,
                weight: 2,
            },
        ];
        assert!(edit_block_reason(&mp, &[]).unwrap().contains("다중 경로"));
        assert!(delete_block_reason(&mp).is_none());

        let mut nh = route("198.51.100.0", 24, Some("192.0.2.1"), 3, 5);
        nh.raw.nhid = Some(7);
        assert!(edit_block_reason(&nh, &[]).unwrap().contains("nhid 7"));
        assert!(delete_block_reason(&nh).is_none());

        let mut local = route("127.0.0.1", 32, None, 1, 0);
        local.raw.table = netlink::TABLE_LOCAL;
        local.raw.kind = netlink::RTN_LOCAL;
        assert!(edit_block_reason(&local, &[]).unwrap().contains("local"));
        assert!(delete_block_reason(&local).unwrap().contains("local"));

        // 화면이 막은 것은 도우미 명령을 만들기 전에 막는다.
        assert!(delete_route(&bh).unwrap_err().contains("blackhole"));
    }

    #[test]
    fn delete_requests_carry_full_key() {
        let mut r = route("0.0.0.0", 0, Some("192.0.2.1"), 2, 100);
        r.raw.protocol = netlink::PROTO_DHCP;
        let req = delete_request(&r);
        assert_eq!(
            req,
            Request::Delete {
                dest: ip("0.0.0.0"),
                prefix: 0,
                gateway: Some(ip("192.0.2.1")),
                ifindex: 2,
                metric: 100,
                table: TABLE_MAIN,
                protocol: netlink::PROTO_DHCP,
                tos: 0,
                nexthops: Vec::new(),
                nhid: None,
            }
        );
        // 도우미의 검증을 통과한다.
        assert!(proto::validate(&req).is_ok());

        let onlink = route("198.51.100.0", 24, None, 3, 0);
        assert!(matches!(
            delete_request(&onlink),
            Request::Delete {
                gateway: None,
                ifindex: 3,
                ..
            }
        ));

        let mut mp = route("198.51.100.0", 24, None, 0, 5);
        mp.raw.hops = vec![
            NextHop {
                gateway: Some(ip("192.0.2.1")),
                if_index: 3,
                dead: false,
                linkdown: false,
                weight: 1,
            },
            NextHop {
                gateway: Some(ip("192.0.2.2")),
                if_index: 4,
                dead: true,
                linkdown: true,
                weight: 1,
            },
        ];
        let req = delete_request(&mp);
        assert!(
            matches!(&req, Request::Delete { gateway: None, ifindex: 0, nexthops, nhid: None, .. } if nexthops.len() == 2)
        );
        assert!(proto::validate(&req).is_ok());

        let mut nh = route("198.51.100.0", 24, Some("192.0.2.1"), 3, 5);
        nh.raw.nhid = Some(7);
        let req = delete_request(&nh);
        assert!(
            matches!(&req, Request::Delete { gateway: None, ifindex: 0, nexthops, nhid: Some(7), .. } if nexthops.is_empty())
        );
        assert!(proto::validate(&req).is_ok());
    }

    #[test]
    fn commands() {
        let name = |i: u32| format!("eth{i}");
        let r = route("10.0.0.0", 8, Some("192.168.0.1"), 0, 50);
        let mut r = r;
        r.if_index = 2;
        assert_eq!(
            route_command(&r, &name).unwrap(),
            "ip route add 10.0.0.0/8 via 192.168.0.1 dev eth2 metric 50 proto static"
        );
        let r = route("2001:db8::", 32, None, 3, 1024);
        assert_eq!(
            route_command(&r, &name).unwrap(),
            "ip route add 2001:db8::/32 dev eth3 metric 1024 proto static"
        );
        let mut bh = route("203.0.113.0", 24, None, 0, 0);
        bh.raw.kind = netlink::RTN_BLACKHOLE;
        assert_eq!(
            route_command(&bh, &name).unwrap(),
            "ip route add blackhole 203.0.113.0/24 metric 0 proto static"
        );
        let mut mp = route("198.51.100.0", 24, None, 0, 5);
        mp.raw.hops = vec![
            NextHop {
                gateway: Some(ip("192.0.2.1")),
                if_index: 3,
                dead: false,
                linkdown: false,
                weight: 1,
            },
            NextHop {
                gateway: Some(ip("192.0.2.2")),
                if_index: 4,
                dead: false,
                linkdown: false,
                weight: 3,
            },
        ];
        assert_eq!(
            route_command(&mp, &name).unwrap(),
            "ip route add 198.51.100.0/24 metric 5 proto static nexthop via 192.0.2.1 dev eth3 nexthop via 192.0.2.2 dev eth4 weight 3"
        );
        let mut t = route("198.51.100.0", 24, Some("192.0.2.1"), 3, 0);
        t.raw.table = 100;
        assert_eq!(
            route_command(&t, &name).unwrap(),
            "ip route add 198.51.100.0/24 via 192.0.2.1 dev eth3 table 100 metric 0 proto static"
        );
    }

    #[test]
    fn notes_and_nm_hook() {
        let r = route("198.51.100.0", 24, Some("192.0.2.254"), 3, 100);
        let n = route_notes(&r, std::slice::from_ref(&r));
        assert_eq!(n.other_table, None);
        assert_eq!(n.link_down, Some(false));
        assert!(n.type_text.is_none() && n.no_edit.is_none() && n.no_delete.is_none());
        let mut l = r.clone();
        l.raw.table = netlink::TABLE_LOCAL;
        l.raw.linkdown = true;
        let n = route_notes(&l, &[]);
        assert_eq!(n.other_table.as_deref(), Some("local"));
        assert_eq!(n.link_down, Some(true));
        // 3단계 전에는 NM 경고가 없다.
        assert_eq!(device_managed_by_nm(3), None);
        assert_eq!(
            add_route_warning(&spec("198.51.100.0", 24, None, 3, 0)),
            None
        );
    }
}
