//! Linux 백엔드 (docs/LINUX.md 4·5·6절, 10절 2·3단계).
//!
//! - 읽기: netlink 덤프, 일반 권한 (`routes.rs`, `netlink.rs`).
//! - 쓰기: 권한 도우미를 pkexec 로 띄워 한 줄 JSON 을 보낸다 (`helper_client.rs`, `proto.rs`,
//!   `src/bin/routeworker-helper.rs`). 도우미가 없으면 보기 전용이다.
//! - 영구 라우트: NetworkManager D-Bus (`nm.rs`, 6절, 3단계). 도우미를 거치지 않고 NM 자신의 polkit 이 묻는다.

mod helper_client;
pub mod nm;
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
use self::nm::{NmRoute, NmSnapshot};
use self::proto::{Hop, Request};
use super::{
    CommandStyle, EditMode, Error, PersistentAddCheck, PersistentEntry, PersistentGroup,
    PersistentMode, PlatformCaps, RouteHop, RouteNotes,
};
use crate::i18n::{t, tf};
use crate::model::{Interface, PersistentRoute, Route, RouteSpec};
use crate::text;
use crate::text::linux as names;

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
        os_name: text::OS_LINUX,
        interface_metric: false,
        // NM 이 시스템 버스에 있을 때만 영구 기능을 보인다 (docs/LINUX.md 1·6절).
        persistent: nm::available(),
        // AppImage 판은 .deb 의 도우미가 설치되어 있어도 쓰지 않는다 (판이 다르면 명령 형식이 어긋날 수 있다).
        edit_mode: if helper_client::is_appimage() {
            EditMode::AppImage
        } else if helper_client::launch().is_some() {
            EditMode::Helper
        } else {
            EditMode::ReadOnly
        },
        command_style: CommandStyle::IpRoute,
        max_metric: u32::MAX,
        route_filters: true,
        persistent_mode: PersistentMode::Profiles,
        // pkexec 인증 창·NM polkit 을 기다리는 동안(최대 180초) 화면이 굳지 않게 한다 (docs/LINUX.md 6절).
        background_writes: true,
    }
}

// ---------------------------------------------------------------------------
// 조회
// ---------------------------------------------------------------------------

/// 모든 테이블을 읽는다. 화면이 main(기본)/모든 테이블 필터를 건다.
pub fn list_routes() -> Result<Vec<Route>, Error> {
    routes::list_routes(routes::Tables::All)
}

pub fn list_interfaces() -> Result<Vec<Interface>, Error> {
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

/// 도우미에 명령 하나를 보낸다. `op` 는 실패 문구에 넣을 작업 이름의 사전 키.
fn helper_call(op: &str, request: &Request) -> Result<(), Error> {
    helper_client::call(request).map_err(|e| error_text(op, &e))
}

/// "{작업} 실패 · {이유}" (`op` 는 작업 이름의 사전 키).
fn op_failed(op: &str, reason: &str) -> Error {
    Error::failed(tf("error.op_failed", &[("op", t(op)), ("reason", reason)]))
}

pub fn add_route(spec: &RouteSpec) -> Result<(), Error> {
    helper_call("op.add_route", &add_request(spec))
}

pub fn delete_route(route: &Route) -> Result<(), Error> {
    delete_route_as(route, "op.delete_route")
}

/// [`delete_route`] 와 같고, 실패 문구의 작업 이름만 `op`(사전 키)다.
pub fn delete_route_as(route: &Route, op: &str) -> Result<(), Error> {
    if let Some(reason) = delete_block_reason(route) {
        return Err(op_failed(op, &reason));
    }
    helper_call(op, &delete_request(route))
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

/// 커널 종류 이름 (`ip route` 의 낱말, 두 언어 같음).
fn type_name(kind: u8) -> String {
    match kind {
        netlink::RTN_UNICAST => names::TYPE_UNICAST.to_owned(),
        netlink::RTN_LOCAL => names::TYPE_LOCAL.to_owned(),
        netlink::RTN_BROADCAST => names::TYPE_BROADCAST.to_owned(),
        netlink::RTN_ANYCAST => names::TYPE_ANYCAST.to_owned(),
        netlink::RTN_MULTICAST => names::TYPE_MULTICAST.to_owned(),
        netlink::RTN_BLACKHOLE => names::TYPE_BLACKHOLE.to_owned(),
        netlink::RTN_UNREACHABLE => names::TYPE_UNREACHABLE.to_owned(),
        netlink::RTN_PROHIBIT => names::TYPE_PROHIBIT.to_owned(),
        netlink::RTN_THROW => names::TYPE_THROW.to_owned(),
        k => format!("{} {k}", names::TYPE_NUMBERED),
    }
}

/// "유형" 열에 덧붙이는 종류 이름 (unicast 는 비움).
fn type_text(kind: u8) -> Option<String> {
    match kind {
        netlink::RTN_UNICAST => None,
        netlink::RTN_BLACKHOLE => Some(t("type.blackhole").to_owned()),
        netlink::RTN_UNREACHABLE => Some(t("type.unreachable").to_owned()),
        netlink::RTN_PROHIBIT => Some(t("type.prohibit").to_owned()),
        k => Some(type_name(k)),
    }
}

/// 이 라우트를 편집할 수 없는 이유 (화면은 버튼을 끄고 이 문구를 보인다).
pub fn edit_block_reason(route: &Route, all: &[Route]) -> Option<String> {
    let raw = &route.raw;
    if raw.table != TABLE_MAIN {
        return Some(tf(
            "linux.no_edit_table",
            &[("table", &routes::table_name(raw.table))],
        ));
    }
    if raw.kind != RTN_UNICAST {
        return Some(tf("linux.no_edit_type", &[("type", &type_name(raw.kind))]));
    }
    if !raw.hops.is_empty() {
        return Some(t("linux.no_edit_multipath").to_owned());
    }
    if let Some(id) = raw.nhid {
        return Some(tf("linux.no_edit_nhid", &[("id", &id.to_string())]));
    }
    if raw.tos != 0 {
        return Some(t("linux.no_edit_tos").to_owned());
    }
    let same = same_key_count(route, all);
    if same > 1 {
        return Some(tf(
            "linux.no_edit_duplicate",
            &[("count", &same.to_string())],
        ));
    }
    None
}

/// 이 라우트를 지울 수 없는 이유.
pub fn delete_block_reason(route: &Route) -> Option<String> {
    let raw = &route.raw;
    if raw.table != TABLE_MAIN {
        return Some(tf(
            "linux.no_delete_table",
            &[("table", &routes::table_name(raw.table))],
        ));
    }
    if raw.kind != RTN_UNICAST {
        return Some(tf(
            "linux.no_delete_type",
            &[("type", &type_name(raw.kind))],
        ));
    }
    if raw.protocol == netlink::PROTO_UNSPEC {
        return Some(t("linux.no_delete_unspec").to_owned());
    }
    None
}

/// 편집 절차를 고른다 (순수 함수). `all` 은 지금의 라우트 목록이다. 편집할 수 없으면 그 이유.
pub fn plan_edit(old: &Route, spec: &RouteSpec, all: &[Route]) -> Result<EditPlan, String> {
    if let Some(reason) = edit_block_reason(old, all) {
        return Err(reason);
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
pub fn edit_route(old: &Route, spec: &RouteSpec) -> Result<(), Error> {
    let current = routes::list_routes(routes::Tables::Main)?;
    // 목록을 읽은 사이에 옛 라우트가 사라졌으면 멈춘다.
    let Some(old_now) = current.iter().find(|r| r.key() == old.key()) else {
        return Err(op_failed("op.change_route", &helper_client::errno_hint(3)));
    };
    match plan_edit(old_now, spec, &current).map_err(|e| op_failed("op.change_route", &e))? {
        EditPlan::Unchanged => Ok(()),
        EditPlan::Replace => helper_call("op.change_route", &replace_request(spec)),
        EditPlan::AddThenDelete => helper_client::batch(|| {
            add_route(spec)?;
            // 새 라우트는 이미 들어갔다: "새 라우트를 추가했습니다 · {오류}" (인증 취소면 그 안내).
            helper_call("op.delete_route", &delete_request(old_now)).map_err(|e| {
                if e.is_auth_canceled() {
                    Error::canceled(t("error.new_added_canceled"))
                } else {
                    e.map(|m| tf("error.new_added_delete_failed", &[("error", m)]))
                }
            })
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

/// 이 장치를 NM 이 관리하는지 (`state` 의 NM 스냅숏으로 판단한다. 화면이 매 프레임 묻기 때문에 D-Bus 를
/// 부르지 않는다). NM 이 없거나 아직 읽지 않았거나 NM 이 모르는 장치면 `None`.
pub fn device_managed_by_nm(state: &PersistentState, if_index: u32) -> Option<bool> {
    state.snapshot.as_ref()?.managed(if_index)
}

/// "지금만" 추가할 때 폼에 보일 경고. NM 이 관리하는 장치면 NM 이 다시 적용·재연결할 때 그 라우트를 지운다
/// (docs/LINUX.md 6절, 컨테이너 실측).
pub fn add_route_warning(state: &PersistentState, spec: &RouteSpec) -> Option<String> {
    managed_warning(device_managed_by_nm(state, spec.if_index))
}

fn managed_warning(managed: Option<bool>) -> Option<String> {
    (managed == Some(true)).then(|| t("linux.nm_managed_warning").to_owned())
}

// ---------------------------------------------------------------------------
// 영구 라우트: NetworkManager (docs/LINUX.md 6절, `nm.rs`)
// ---------------------------------------------------------------------------

/// 화면이 들고 있는 NM 상태. `snapshot` 이 `None` 이면 NM 이 없거나 아직 읽지 않았다.
#[derive(Clone, Debug, Default)]
pub struct PersistentState {
    snapshot: Option<NmSnapshot>,
}

/// NM 의 장치·프로필을 읽는다 (D-Bus 를 여러 번 부른다. 화면은 작업 스레드에서 부른다).
pub fn load_persistent_state() -> Result<PersistentState, Error> {
    Ok(PersistentState {
        snapshot: Some(nm::snapshot()?),
    })
}

/// NM 라우트 항목을 화면 모델로.
fn entry_of(snap: &NmSnapshot, profile: &nm::NmProfile, route: &NmRoute) -> PersistentEntry {
    PersistentEntry {
        dest: route.dest,
        prefix_len: route.prefix,
        gateway: route.next_hop,
        metric: route.metric,
        table: route.table,
        attrs: route.attrs.clone(),
        group: profile.id.clone(),
        group_id: profile.uuid.clone(),
        id: nm::value_name(profile, route),
        if_indexes: snap
            .devices
            .iter()
            .filter(|d| d.active_profile.as_deref() == Some(profile.path.as_str()))
            .filter_map(|d| d.ifindex)
            .collect(),
    }
}

/// 라우트가 있는 프로필을 묶음으로. 활성 프로필이 먼저, 그다음 이름순.
pub fn persistent_groups(state: &PersistentState) -> Vec<PersistentGroup> {
    let Some(snap) = &state.snapshot else {
        return Vec::new();
    };
    let mut groups: Vec<PersistentGroup> = snap
        .profiles
        .iter()
        .filter(|p| !p.routes.is_empty())
        .map(|p| PersistentGroup {
            name: p.id.clone(),
            storage: p.storage.text(),
            devices: p.active_on.clone(),
            note: p
                .unsaved
                .then(|| t("linux.group_in_memory_note").to_owned()),
            locked: p
                .is_external()
                .then(|| t("linux.group_external_locked").to_owned()),
            entries: p.routes.iter().map(|r| entry_of(snap, p, r)).collect(),
        })
        .collect();
    groups.sort_by(|a, b| {
        a.devices
            .is_empty()
            .cmp(&b.devices.is_empty())
            .then_with(|| a.name.cmp(&b.name))
    });
    groups
}

/// 폼의 "영구" 안내 (docs/LINUX.md 6절): 저장할 프로필, 새 파일이 생기는지, Reapply 의 부작용.
pub fn persistent_add_check(state: &PersistentState, spec: &RouteSpec) -> PersistentAddCheck {
    let Some(snap) = &state.snapshot else {
        return PersistentAddCheck {
            blocked: Some(t("linux.nm_not_loaded").to_owned()),
            ..Default::default()
        };
    };
    match snap.plan_add(spec.if_index) {
        Err(reason) => PersistentAddCheck {
            blocked: Some(reason),
            ..Default::default()
        },
        Ok(plan) => {
            let mut warnings = Vec::new();
            if plan.creates_file {
                warnings.push(tf(
                    "linux.creates_file_warning",
                    &[("storage", &plan.storage_after)],
                ));
            }
            warnings.push(tf("linux.reapply_warning", &[("interface", &plan.iface)]));
            PersistentAddCheck {
                blocked: None,
                // 새 파일이 생기면 그 위치는 위 경고에 있다.
                target: Some(if plan.creates_file {
                    tf("linux.save_target_new", &[("profile", &plan.profile.id)])
                } else {
                    tf(
                        "linux.save_target",
                        &[
                            ("profile", &plan.profile.id),
                            ("storage", &plan.storage_after),
                        ],
                    )
                }),
                warnings,
            }
        }
    }
}

/// NM 이 이 항목으로 설치한 커널 라우트인가. 메트릭·테이블을 생략한 항목은 연결의 기본값을 따르므로
/// 메트릭은 보지 않고 테이블은 main 으로 본다.
pub fn entry_matches(entry: &PersistentEntry, route: &Route) -> bool {
    let raw = &route.raw;
    let table = match entry.table {
        None | Some(0) => TABLE_MAIN,
        Some(t) => t,
    };
    raw.kind == RTN_UNICAST
        && raw.hops.is_empty()
        && raw.nhid.is_none()
        && raw.table == table
        && route.dest == entry.dest
        && route.prefix_len == entry.prefix_len
        && match entry.gateway {
            Some(gw) => route.next_hop == gw,
            None => route.is_on_link(),
        }
        && entry.if_indexes.contains(&route.if_index)
        && entry.metric.is_none_or(|m| {
            netlink::normalize_metric(entry.dest, m)
                == netlink::normalize_metric(route.dest, route.metric)
        })
}

fn spec_route(spec: &RouteSpec) -> NmRoute {
    NmRoute::new(spec.dest, spec.prefix_len, spec.gateway, Some(spec.metric))
}

fn not_found() -> Error {
    op_failed(
        "op.persistent_delete",
        t("linux.persistent_entry_not_found"),
    )
}

/// 항목들을 프로필마다 한 번씩 지운다 (`Update2` + `Reapply`, Reapply 가 활성 라우트도 지운다).
pub fn persistent_remove(entries: &[PersistentEntry]) -> Result<(), Error> {
    let snap = nm::snapshot()?;
    let mut by_profile: Vec<(String, Vec<NmRoute>)> = Vec::new();
    for entry in entries {
        let (profile, route) = snap.resolve(&entry.id).ok_or_else(not_found)?;
        match by_profile
            .iter_mut()
            .find(|(uuid, _)| *uuid == profile.uuid)
        {
            Some((_, routes)) => {
                if !routes.contains(route) {
                    routes.push(route.clone());
                }
            }
            None => by_profile.push((profile.uuid.clone(), vec![route.clone()])),
        }
    }
    for (uuid, routes) in by_profile {
        nm::update_routes(&uuid, &routes, &[], false)?;
    }
    Ok(())
}

/// 항목 `old` 를 `spec` 으로 바꾼다. 같은 프로필이면 `Update2` 한 번, 장치(프로필)가 바뀌면 새 프로필에
/// 먼저 넣고 성공했을 때만 옛 항목을 지운다.
pub fn persistent_replace(old: &PersistentEntry, spec: &RouteSpec) -> Result<(), Error> {
    let snap = nm::snapshot()?;
    let (profile, route) = snap.resolve(&old.id).ok_or_else(not_found)?;
    let plan = snap
        .plan_add(spec.if_index)
        .map_err(|e| op_failed("op.persistent_save", &e))?;
    let new = spec_route(spec);
    if plan.profile.uuid == profile.uuid {
        nm::update_routes(&profile.uuid, std::slice::from_ref(route), &[new], true)?;
    } else {
        nm::update_routes(&plan.profile.uuid, &[], &[new], true)?;
        nm::update_routes(&profile.uuid, std::slice::from_ref(route), &[], false)
            .map_err(|e| e.map(|m| tf("linux.saved_new_profile_but", &[("error", m)])))?;
    }
    Ok(())
}

/// NM 프로필에 저장된 IPv4 + 게이트웨이 라우트 (공통 모델 모양). NM 이 없으면 빈 목록.
/// 화면은 프로필 방식([`persistent_groups`])을 쓴다. 이 목록은 레지스트리 모양을 바라는 곳(시험)용이다.
pub fn persistent_list() -> Result<Vec<PersistentRoute>, Error> {
    if !nm::available() {
        return Ok(Vec::new());
    }
    Ok(nm::snapshot()?.persistent_routes())
}

/// 장치(`spec.if_index`)의 활성 NM 프로필에 저장하고 바로 적용한다(`Update2(TO_DISK)` + `Reapply`).
/// 라우트는 NM 이 설치하므로 netlink 로 따로 넣지 않는다. 같은 대상/게이트웨이 항목이 있으면 교체한다.
pub fn persistent_add(spec: &RouteSpec) -> Result<(), Error> {
    nm::add_route(spec.if_index, &spec_route(spec), true).map(|_| ())
}

/// 프로필에서 그 항목을 지우고 바로 적용한다. Windows 와 달리 Reapply 때 NM 이 활성 라우트도 지운다.
pub fn persistent_delete(entry: &PersistentRoute) -> Result<(), Error> {
    let snapshot = nm::snapshot()?;
    let (profile, route) = snapshot.resolve(&entry.value_name).ok_or_else(not_found)?;
    nm::delete_route(&profile.uuid, route).map(|_| ())
}

// ---------------------------------------------------------------------------
// 권한
// ---------------------------------------------------------------------------

/// 도우미가 있으면 편집할 수 있다 (실제 인증은 편집할 때 pkexec 가 묻는다).
pub fn is_elevated() -> bool {
    // `caps()` 는 NM 도 묻는다 (D-Bus). 여기서는 도우미만 본다.
    helper_client::launch().is_some()
}

/// "{작업} 실패 · Linux 판에서는 지원하지 않습니다" (`op` 는 작업 이름의 사전 키).
fn not_implemented(op: &str) -> Error {
    op_failed(op, t("linux.not_supported"))
}

/// Linux 는 화면을 다시 띄우지 않는다 (편집할 때 도우미가 pkexec 인증을 받는다).
pub fn relaunch_elevated() -> Result<(), Error> {
    Err(not_implemented("op.restart_admin"))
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
        // 편집 중 옛 라우트를 지울 때는 작업 이름만 "기존 라우트 삭제" 다.
        assert!(
            delete_route_as(&bh, "op.delete_old_route")
                .unwrap_err()
                .starts_with("기존 라우트 삭제 실패 · ")
        );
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
        // NM 스냅숏이 없으면(NM 없음·아직 읽지 않음) NM 경고가 없다.
        let empty = PersistentState::default();
        assert_eq!(device_managed_by_nm(&empty, 3), None);
        assert_eq!(
            add_route_warning(&empty, &spec("198.51.100.0", 24, None, 3, 0)),
            None
        );
        assert!(
            managed_warning(Some(true))
                .unwrap()
                .contains("NetworkManager")
        );
        assert_eq!(managed_warning(Some(false)), None);
    }

    /// 장치 rwp1(3, 저장된 netplan 프로필), enp1s0(4, 메모리 전용), docker0(5, 외부 연결), eth0(2, 비관리).
    fn nm_state() -> PersistentState {
        use self::nm::{NmDevice, NmProfile, ProfileStorage};
        let dev = |iface: &str, ifindex: u32, managed: bool, active: Option<&str>| NmDevice {
            path: format!("/d/{iface}"),
            iface: iface.into(),
            ifindex: Some(ifindex),
            managed,
            state: 100,
            active_profile: active.map(Into::into),
            available_profiles: vec![],
        };
        let profile = |path: &str, id: &str, flags: u32, storage, routes, on: &[&str]| NmProfile {
            path: path.into(),
            id: id.into(),
            uuid: format!("uuid-{id}"),
            kind: "dummy".into(),
            flags,
            unsaved: flags & nm::FLAG_UNSAVED != 0,
            filename: String::new(),
            storage,
            routes,
            active_on: on.iter().map(|s| (*s).to_owned()).collect(),
        };
        let v6 = NmRoute {
            table: Some(100),
            ..NmRoute::new(ip("fd00:1::"), 64, Some(ip("fd00::fe")), Some(0))
        };
        PersistentState {
            snapshot: Some(NmSnapshot {
                devices: vec![
                    dev("eth0", 2, false, None),
                    dev("rwp1", 3, true, Some("/p/a")),
                    dev("enp1s0", 4, true, Some("/p/gen")),
                    dev("docker0", 5, true, Some("/p/ext")),
                ],
                profiles: vec![
                    profile(
                        "/p/idle",
                        "idle",
                        0,
                        ProfileStorage::File("/etc/NetworkManager/system-connections/idle".into()),
                        vec![NmRoute::new(ip("10.9.0.0"), 16, None, None)],
                        &[],
                    ),
                    profile(
                        "/p/a",
                        "a",
                        0,
                        ProfileStorage::Netplan {
                            yaml: Some("/etc/netplan/90-NM-uuid-a.yaml".into()),
                            generated: "/run/x".into(),
                        },
                        vec![
                            NmRoute::new(ip("10.200.1.0"), 24, Some(ip("10.123.1.254")), None),
                            NmRoute::new(ip("10.201.0.0"), 16, None, Some(12)),
                            v6,
                        ],
                        &["rwp1"],
                    ),
                    profile(
                        "/p/gen",
                        "Wired connection 1",
                        nm::FLAG_UNSAVED | nm::FLAG_NM_GENERATED,
                        ProfileStorage::Memory,
                        vec![],
                        &["enp1s0"],
                    ),
                    profile(
                        "/p/ext",
                        "docker0",
                        nm::FLAG_UNSAVED | nm::FLAG_EXTERNAL,
                        ProfileStorage::Memory,
                        vec![NmRoute::new(ip("172.17.0.0"), 16, None, Some(0))],
                        &["docker0"],
                    ),
                ],
                netplan_nm_yaml: true,
            }),
        }
    }

    #[test]
    fn groups_from_snapshot() {
        let state = nm_state();
        let groups = persistent_groups(&state);
        // 라우트 있는 프로필만, 활성 프로필 먼저 이름순, 그다음 비활성.
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["a", "docker0", "idle"]);
        let a = &groups[0];
        assert_eq!(a.storage, "/etc/netplan/90-NM-uuid-a.yaml (netplan)");
        assert_eq!(a.devices, ["rwp1"]);
        assert!(a.note.is_none() && a.locked.is_none());
        assert_eq!(a.entries.len(), 3);
        assert_eq!(a.entries[0].if_indexes, [3]);
        assert_eq!(a.entries[0].group_id, "uuid-a");
        assert_eq!(a.entries[1].gateway, None);
        assert_eq!(a.entries[2].table, Some(100));
        // 식별자는 nm.rs 의 resolve 로 되돌아간다.
        let snap = state.snapshot.as_ref().unwrap();
        let (p, r) = snap.resolve(&a.entries[2].id).unwrap();
        assert_eq!((p.uuid.as_str(), r.dest), ("uuid-a", ip("fd00:1::")));
        assert!(groups[1].locked.as_deref().unwrap().contains("외부 연결"));
        assert!(groups[1].note.as_deref().unwrap().contains("메모리 전용"));
        assert!(groups[2].devices.is_empty());
        assert!(groups[2].entries[0].if_indexes.is_empty());
        assert!(persistent_groups(&PersistentState::default()).is_empty());
        // 스냅숏으로 판단하는 NM 관리 여부.
        assert_eq!(device_managed_by_nm(&state, 3), Some(true));
        assert_eq!(device_managed_by_nm(&state, 2), Some(false));
        assert_eq!(device_managed_by_nm(&state, 99), None);
        assert!(add_route_warning(&state, &spec("198.51.100.0", 24, None, 3, 0)).is_some());
        assert!(add_route_warning(&state, &spec("198.51.100.0", 24, None, 2, 0)).is_none());
    }

    #[test]
    fn entries_match_kernel_routes() {
        let groups = persistent_groups(&nm_state());
        let e = &groups[0].entries;
        // 메트릭 생략: 커널 메트릭은 무엇이든 (연결의 기본 메트릭).
        assert!(entry_matches(
            &e[0],
            &route("10.200.1.0", 24, Some("10.123.1.254"), 3, 550)
        ));
        // 다른 장치·게이트웨이·프리픽스는 아니다.
        assert!(!entry_matches(
            &e[0],
            &route("10.200.1.0", 24, Some("10.123.1.254"), 4, 550)
        ));
        assert!(!entry_matches(
            &e[0],
            &route("10.200.1.0", 24, Some("10.123.1.253"), 3, 550)
        ));
        assert!(!entry_matches(
            &e[0],
            &route("10.200.1.0", 25, Some("10.123.1.254"), 3, 550)
        ));
        // on-link 과 메트릭 지정.
        assert!(entry_matches(&e[1], &route("10.201.0.0", 16, None, 3, 12)));
        assert!(!entry_matches(&e[1], &route("10.201.0.0", 16, None, 3, 13)));
        assert!(!entry_matches(
            &e[1],
            &route("10.201.0.0", 16, Some("10.123.1.1"), 3, 12)
        ));
        // IPv6 메트릭 0 은 커널의 1024, 테이블 100.
        let mut v6 = route("fd00:1::", 64, Some("fd00::fe"), 3, 1024);
        assert!(!entry_matches(&e[2], &v6), "main 테이블이면 아니다");
        v6.raw.table = 100;
        assert!(entry_matches(&e[2], &v6));
        // 다른 테이블의 같은 라우트, blackhole 은 아니다.
        let mut t = route("10.201.0.0", 16, None, 3, 12);
        t.raw.table = 100;
        assert!(!entry_matches(&e[1], &t));
        let mut bh = route("10.201.0.0", 16, None, 3, 12);
        bh.raw.kind = netlink::RTN_BLACKHOLE;
        assert!(!entry_matches(&e[1], &bh));
        // 비활성 프로필의 항목은 어떤 라우트와도 맞지 않는다.
        assert!(!entry_matches(
            &groups[2].entries[0],
            &route("10.9.0.0", 16, None, 3, 0)
        ));
    }

    #[test]
    fn add_checks() {
        let state = nm_state();
        let check = |oif| persistent_add_check(&state, &spec("198.51.100.0", 24, None, oif, 5));
        let saved = check(3);
        assert_eq!(saved.blocked, None);
        assert_eq!(
            saved.target.as_deref(),
            Some("저장 위치: NetworkManager 프로필 'a' · /etc/netplan/90-NM-uuid-a.yaml (netplan)")
        );
        assert_eq!(saved.warnings.len(), 1);
        assert!(saved.warnings[0].contains("Reapply") && saved.warnings[0].contains("rwp1"));
        let unsaved = check(4);
        assert_eq!(unsaved.blocked, None);
        assert_eq!(
            unsaved.warnings[0],
            "메모리 전용 연결이라 영구 라우트로 저장하면 디스크에 새 프로필이 생깁니다: \
             /etc/netplan/90-NM-uuid-Wired connection 1.yaml (netplan, 예상)"
        );
        assert!(unsaved.warnings[1].contains("Reapply"));
        assert_eq!(
            unsaved.target.as_deref(),
            Some("저장할 곳: NetworkManager 프로필 'Wired connection 1'")
        );
        assert!(check(2).blocked.unwrap().contains("관리하지 않는"));
        assert!(check(5).blocked.unwrap().contains("외부 연결"));
        assert!(check(99).blocked.unwrap().contains("모르는"));
        let none = persistent_add_check(
            &PersistentState::default(),
            &spec("10.0.0.0", 8, None, 3, 1),
        );
        assert!(none.blocked.unwrap().contains("아직 읽지 못했습니다"));
    }
}
