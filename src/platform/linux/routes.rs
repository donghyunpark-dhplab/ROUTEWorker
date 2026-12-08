//! netlink 읽기 (일반 권한): 커널 덤프를 공통 모델(`Route`, `Interface`)로 바꾼다.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::netlink::{
    self, KernelRoute, Netlink, PROTO_BOOT, PROTO_DHCP, PROTO_KERNEL, PROTO_RA, PROTO_REDIRECT,
    PROTO_STATIC, TABLE_MAIN,
};
use super::{NextHop, RawRoute};
use crate::i18n::{t, tf};
use crate::model::{Interface, Route, RouteKind};
use crate::platform::Error;
use crate::text::linux as names;

/// 어느 테이블을 읽을지.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tables {
    /// main(254) 만 (화면의 기본 필터와 같다).
    Main,
    /// local·default·번호 테이블까지 모두.
    All,
}

/// "{작업} 실패 · {이유}" (`op` 는 작업 이름의 사전 키, 이유는 커널·소켓 오류의 원문).
fn op_failed(op: &str, e: &std::io::Error) -> Error {
    Error::failed(tf(
        "error.op_failed",
        &[("op", t(op)), ("reason", &e.to_string())],
    ))
}

fn open() -> Result<Netlink, Error> {
    Netlink::open().map_err(|e| op_failed("op.netlink_open", &e))
}

/// IPv4 + IPv6 라우트.
pub fn list_routes(tables: Tables) -> Result<Vec<Route>, Error> {
    let routes = open()?
        .routes()
        .map_err(|e| op_failed("op.read_routes", &e))?;
    Ok(routes
        .into_iter()
        .filter(|r| tables == Tables::All || r.table == TABLE_MAIN)
        .map(to_route)
        .collect())
}

/// 인터페이스 목록 (이름, 연결 상태, 주소). Linux 에는 인터페이스 메트릭이 없다.
pub fn list_interfaces() -> Result<Vec<Interface>, Error> {
    let mut nl = open()?;
    let links = nl
        .links()
        .map_err(|e| op_failed("op.read_interfaces", &e))?;
    let addrs = nl
        .addresses()
        .map_err(|e| op_failed("op.read_addresses", &e))?;
    let mut out: Vec<Interface> = links
        .iter()
        .map(|l| Interface {
            index: l.index,
            alias: l.name.clone(),
            metric_v4: None,
            metric_v6: None,
            connected: l.connected(),
            addrs: addrs
                .iter()
                .filter(|a| a.index == l.index)
                .map(|a| (a.addr, a.prefix_len))
                .collect(),
        })
        .collect();
    out.sort_by_key(|i| i.index);
    Ok(out)
}

/// `rtm_protocol` → [`RouteKind`] (docs/LINUX.md 4절).
pub fn route_kind(protocol: u8) -> RouteKind {
    match protocol {
        PROTO_KERNEL => RouteKind::System,
        PROTO_BOOT => RouteKind::Manual,
        PROTO_STATIC => RouteKind::Static,
        PROTO_DHCP => RouteKind::Dhcp,
        PROTO_RA => RouteKind::RouterAdvert,
        PROTO_REDIRECT => RouteKind::Icmp,
        p => RouteKind::Other(i32::from(p)),
    }
}

fn unspecified_like(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    }
}

/// 커널 라우트 → 공통 모델. 다중 경로 라우트는 다음 홉이 `::`/`0.0.0.0`, 인터페이스가 0 이고
/// nexthop 들은 `raw.hops` 에 있다. 메트릭은 커널 값 그대로다 (IPv6 의 0 은 커널이 이미 1024 로 바꿔 둔다).
pub fn to_route(k: KernelRoute) -> Route {
    let hops: Vec<NextHop> = k
        .hops
        .iter()
        .map(|h| NextHop {
            gateway: h.gateway,
            if_index: h.oif,
            dead: h.dead,
            linkdown: h.linkdown,
            weight: h.weight,
        })
        .collect();
    // 라우트 플래그, 또는 다중 경로의 모든 nexthop 이 dead/linkdown 이면 "링크 내려감".
    let linkdown = k.linkdown || (!hops.is_empty() && hops.iter().all(|h| h.dead || h.linkdown));
    Route {
        dest: k.dest,
        prefix_len: k.prefix_len,
        next_hop: k.gateway.unwrap_or(unspecified_like(k.dest)),
        if_index: k.oif,
        metric: k.metric,
        kind: route_kind(k.protocol),
        raw: RawRoute {
            table: k.table,
            protocol: k.protocol,
            scope: k.scope,
            kind: k.kind,
            tos: k.tos,
            linkdown,
            hops,
            nhid: k.nhid,
        },
    }
}

/// 테이블 이름 (`/etc/iproute2/rt_tables` 의 기본값).
pub fn table_name(table: u32) -> String {
    match table {
        netlink::TABLE_MAIN => names::TABLE_MAIN.to_owned(),
        netlink::TABLE_LOCAL => names::TABLE_LOCAL.to_owned(),
        netlink::TABLE_DEFAULT => names::TABLE_DEFAULT.to_owned(),
        t => t.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::netlink::{KernelHop, RTN_UNICAST, TABLE_LOCAL};
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn protocol_mapping() {
        assert_eq!(route_kind(2), RouteKind::System);
        assert_eq!(route_kind(3), RouteKind::Manual);
        assert_eq!(route_kind(4), RouteKind::Static);
        assert_eq!(route_kind(16), RouteKind::Dhcp);
        assert_eq!(route_kind(9), RouteKind::RouterAdvert);
        assert_eq!(route_kind(1), RouteKind::Icmp);
        assert_eq!(route_kind(0), RouteKind::Other(0));
        assert_eq!(route_kind(12), RouteKind::Other(12));
        assert_eq!(route_kind(186), RouteKind::Other(186));
        assert_eq!(route_kind(3).text(), "수동");
        // "자동 라우트 삭제" 경고의 기준: static·boot 만 사람이 넣은 것.
        for (p, manual) in [(2, false), (3, true), (4, true), (16, false), (9, false)] {
            let mut k = kernel_route();
            k.protocol = p;
            assert_eq!(to_route(k).is_static(), manual, "proto {p}");
        }
    }

    fn kernel_route() -> KernelRoute {
        KernelRoute {
            dest: ip("198.51.100.0"),
            prefix_len: 24,
            tos: 0,
            table: TABLE_MAIN,
            protocol: PROTO_STATIC,
            scope: 0,
            kind: RTN_UNICAST,
            linkdown: false,
            metric: 0,
            gateway: Some(ip("192.0.2.254")),
            oif: 3,
            hops: Vec::new(),
            nhid: None,
        }
    }

    #[test]
    fn maps_kernel_route() {
        let r = to_route(kernel_route());
        assert_eq!(r.next_hop, ip("192.0.2.254"));
        assert_eq!(r.if_index, 3);
        assert_eq!(r.metric, 0);
        assert!(!r.raw.linkdown);

        // on-link: 게이트웨이 없음 → 0.0.0.0 / ::
        let mut k = kernel_route();
        k.gateway = None;
        assert!(to_route(k).is_on_link());
        let mut k = kernel_route();
        k.dest = ip("2001:db8::");
        k.gateway = None;
        k.metric = 1024;
        let r = to_route(k);
        assert_eq!(r.next_hop, ip("::"));
        assert_eq!(r.metric, 1024);

        // 다중 경로: 모든 nexthop 이 linkdown 일 때만 라우트가 linkdown.
        let hop = |gw: &str, down: bool| KernelHop {
            gateway: Some(ip(gw)),
            oif: 3,
            dead: false,
            linkdown: down,
            weight: 1,
        };
        let mut k = kernel_route();
        k.gateway = None;
        k.oif = 0;
        k.hops = vec![hop("192.0.2.1", true), hop("192.0.2.2", false)];
        let r = to_route(k.clone());
        assert!(!r.raw.linkdown);
        assert_eq!(r.raw.hops.len(), 2);
        assert!(r.is_on_link());
        k.hops[1].linkdown = true;
        assert!(to_route(k).raw.linkdown);

        let mut k = kernel_route();
        k.linkdown = true;
        k.table = TABLE_LOCAL;
        let r = to_route(k);
        assert!(r.raw.linkdown);
        assert_eq!(table_name(r.raw.table), "local");
    }

    /// 읽기 전용: 이 PC(또는 컨테이너)의 실제 라우트와 인터페이스를 읽는다. 권한이 필요 없다.
    #[test]
    fn reads_live_tables() {
        let all = list_routes(Tables::All).expect("list_routes(All)");
        let main = list_routes(Tables::Main).expect("list_routes(Main)");
        assert!(main.iter().all(|r| r.raw.table == TABLE_MAIN));
        assert!(all.len() >= main.len());
        let interfaces = list_interfaces().expect("list_interfaces");
        let lo = interfaces
            .iter()
            .find(|i| i.alias == "lo")
            .expect("lo 인터페이스");
        assert!(lo.connected);
        assert!(lo.addrs.iter().any(|(a, _)| *a == ip("127.0.0.1")));
        assert!(lo.metric_v4.is_none());
        // 127.0.0.1 은 local 테이블의 local 라우트로 있다.
        assert!(all.iter().any(|r| r.raw.table == TABLE_LOCAL
            && r.dest == ip("127.0.0.1")
            && r.if_index == lo.index));
    }
}
