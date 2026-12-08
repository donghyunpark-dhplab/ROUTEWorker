//! rtnetlink 동기 소켓 (docs/LINUX.md 4절): 라우트·링크·주소 덤프와 라우트 변경 요청.
//!
//! 화면(`routeworker`)과 도우미(`routeworker-helper`)가 함께 쓴다. 도우미는 이 파일을 `#[path]` 로 넣으므로
//! 여기서는 `crate::` 를 쓰지 않는다 (std 와 netlink 크레이트만).
//!
//! 덤프는 권한 없이 된다. 변경에는 `CAP_NET_ADMIN` 이 필요하고, 없으면 커널이 `EPERM` 을 돌려준다.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use netlink_packet_core::{
    NLM_F_ACK, NLM_F_CREATE, NLM_F_DUMP, NLM_F_EXCL, NLM_F_REPLACE, NLM_F_REQUEST, NetlinkHeader,
    NetlinkMessage, NetlinkPayload,
};
use netlink_packet_route::address::{AddressAttribute, AddressMessage};
use netlink_packet_route::link::{LinkAttribute, LinkFlags, LinkMessage, State};
use netlink_packet_route::route::{
    RouteAddress, RouteAttribute, RouteFlags, RouteHeader, RouteMessage, RouteNextHop,
    RouteNextHopFlags, RouteProtocol, RouteScope, RouteType,
};
use netlink_packet_route::{AddressFamily, RouteNetlinkMessage};
use netlink_sys::protocols::NETLINK_ROUTE;
use netlink_sys::{Socket, SocketAddr};

/// `RT_TABLE_MAIN`.
pub const TABLE_MAIN: u32 = 254;
/// `RT_TABLE_LOCAL`.
pub const TABLE_LOCAL: u32 = 255;
/// `RT_TABLE_DEFAULT`.
pub const TABLE_DEFAULT: u32 = 253;
/// `RT_TABLE_COMPAT`: 헤더의 8비트 칸에 들어가지 않는 테이블 번호 (실제 값은 `RTA_TABLE`).
const TABLE_COMPAT: u8 = 252;

/// `RTPROT_*` (rtnetlink(7), `/usr/share/iproute2/rt_protos`).
pub const PROTO_UNSPEC: u8 = 0;
pub const PROTO_REDIRECT: u8 = 1;
pub const PROTO_KERNEL: u8 = 2;
pub const PROTO_BOOT: u8 = 3;
pub const PROTO_STATIC: u8 = 4;
pub const PROTO_RA: u8 = 9;
pub const PROTO_DHCP: u8 = 16;

/// `RTN_*` (라우트 종류).
pub const RTN_UNICAST: u8 = 1;
pub const RTN_LOCAL: u8 = 2;
pub const RTN_BROADCAST: u8 = 3;
pub const RTN_ANYCAST: u8 = 4;
pub const RTN_MULTICAST: u8 = 5;
pub const RTN_BLACKHOLE: u8 = 6;
pub const RTN_UNREACHABLE: u8 = 7;
pub const RTN_PROHIBIT: u8 = 8;
pub const RTN_THROW: u8 = 9;

/// IPv6 에서 메트릭 0 은 커널이 이 값으로 저장한다 (`IP6_RT_PRIO_USER`).
pub const IPV6_DEFAULT_METRIC: u32 = 1024;

/// 커널에 넣을 때의 메트릭: IPv6 의 0 은 1024 가 된다 (실측, nm-settings-nmcli(5)).
pub fn normalize_metric(dest: IpAddr, metric: u32) -> u32 {
    if dest.is_ipv6() && metric == 0 {
        IPV6_DEFAULT_METRIC
    } else {
        metric
    }
}

/// 커널 덤프의 라우트 한 건 (OS 중립 모델로 바꾸기 전의 원본).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelRoute {
    pub dest: IpAddr,
    pub prefix_len: u8,
    pub tos: u8,
    pub table: u32,
    pub protocol: u8,
    pub scope: u8,
    /// `RTN_*`.
    pub kind: u8,
    /// 라우트 헤더의 `RTNH_F_LINKDOWN`.
    pub linkdown: bool,
    /// `RTA_PRIORITY`. 없으면 0.
    pub metric: u32,
    pub gateway: Option<IpAddr>,
    /// `RTA_OIF`. 없으면 0 (blackhole·다중 경로 등).
    pub oif: u32,
    /// `RTA_MULTIPATH` (다중 경로일 때만, 둘 이상).
    pub hops: Vec<KernelHop>,
    /// `RTA_NH_ID` (nexthop 객체를 쓰는 라우트).
    pub nhid: Option<u32>,
}

/// 다중 경로 라우트의 nexthop 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelHop {
    pub gateway: Option<IpAddr>,
    pub oif: u32,
    /// `RTNH_F_DEAD`.
    pub dead: bool,
    /// `RTNH_F_LINKDOWN`.
    pub linkdown: bool,
    /// 가중치 (`rtnh_hops + 1`).
    pub weight: u16,
}

/// 링크 한 건.
#[derive(Clone, Debug)]
pub struct KernelLink {
    pub index: u32,
    pub name: String,
    pub oper_state: OperState,
    /// `IFF_UP` (관리상 켜짐).
    pub up: bool,
    /// `IFF_LOWER_UP` (캐리어 있음).
    pub lower_up: bool,
}

/// RFC 2863 운영 상태 (`IF_OPER_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperState {
    Unknown,
    NotPresent,
    Down,
    LowerLayerDown,
    Testing,
    Dormant,
    Up,
}

impl KernelLink {
    /// "연결됨": 운영 상태가 Up 이거나, Unknown 이면서 캐리어가 있다 (lo·dummy 는 Unknown 이 정상).
    pub fn connected(&self) -> bool {
        match self.oper_state {
            OperState::Up => true,
            OperState::Unknown => self.up && self.lower_up,
            _ => false,
        }
    }
}

/// 주소 한 건.
#[derive(Clone, Debug)]
pub struct KernelAddr {
    pub index: u32,
    pub addr: IpAddr,
    pub prefix_len: u8,
}

/// 바꿀 라우트의 다음 홉 지정.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextHopSpec {
    /// 게이트웨이(없으면 on-link) + 장치.
    Single { gateway: Option<IpAddr>, oif: u32 },
    /// 다중 경로 (삭제 전용): 덤프에서 얻은 nexthop 전부, 덤프 순서대로.
    Multi(Vec<(Option<IpAddr>, u32)>),
    /// nexthop 객체 id (삭제 전용).
    NhId(u32),
}

/// 커널에 보낼 라우트 변경 (종류는 항상 unicast).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteChange {
    pub dest: IpAddr,
    pub prefix_len: u8,
    pub tos: u8,
    pub table: u32,
    pub protocol: u8,
    pub metric: u32,
    pub nexthop: NextHopSpec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeOp {
    /// `RTM_NEWROUTE` + `NLM_F_CREATE | NLM_F_EXCL` (같은 키가 있으면 EEXIST).
    Add,
    /// `RTM_NEWROUTE` + `NLM_F_REPLACE` (CREATE 없음: 바꿀 라우트가 없으면 ENOENT).
    Replace,
    /// `RTM_DELROUTE`.
    Delete,
}

/// rtnetlink 소켓 하나. 요청을 하나씩 보내고 응답(덤프 끝 또는 ACK)까지 받는다.
pub struct Netlink {
    sock: Socket,
    seq: u32,
}

impl Netlink {
    pub fn open() -> io::Result<Self> {
        let mut sock = Socket::new(NETLINK_ROUTE)?;
        sock.bind_auto()?;
        sock.connect(&SocketAddr::new(0, 0))?;
        Ok(Self { sock, seq: 1 })
    }

    /// 요청 하나를 보내고 응답 메시지를 모은다. NACK 은 errno 를 담은 `io::Error` 다.
    fn request(
        &mut self,
        msg: RouteNetlinkMessage,
        flags: u16,
    ) -> io::Result<Vec<RouteNetlinkMessage>> {
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);
        let mut header = NetlinkHeader::default();
        header.flags = flags;
        header.sequence_number = seq;
        let mut packet = NetlinkMessage::new(header, NetlinkPayload::from(msg));
        packet.finalize();
        let mut buf = vec![0u8; packet.buffer_len()];
        packet.serialize(&mut buf);
        self.sock.send(&buf, 0)?;

        let mut out = Vec::new();
        loop {
            let (data, _) = self.sock.recv_from_full()?;
            let mut offset = 0;
            while offset < data.len() {
                let msg = NetlinkMessage::<RouteNetlinkMessage>::deserialize(&data[offset..])
                    // 도우미와 함께 쓰는 파일이라 사전이 없다. 원문(영어)으로 두고 화면이 작업 이름을 붙인다.
                    .map_err(|e| {
                        io::Error::other(format!("could not parse the netlink reply: {e}"))
                    })?;
                let len = msg.header.length as usize;
                // 다른 요청의 응답(이론상 없음)은 건너뛴다.
                if msg.header.sequence_number == seq {
                    match msg.payload {
                        NetlinkPayload::Done(_) => return Ok(out),
                        NetlinkPayload::Error(e) => {
                            return match e.code {
                                None => Ok(out),
                                Some(_) => Err(e.to_io()),
                            };
                        }
                        NetlinkPayload::InnerMessage(inner) => out.push(inner),
                        _ => {}
                    }
                }
                if len == 0 {
                    break;
                }
                offset += (len + 3) & !3;
            }
        }
    }

    fn dump(&mut self, msg: RouteNetlinkMessage) -> io::Result<Vec<RouteNetlinkMessage>> {
        self.request(msg, NLM_F_REQUEST | NLM_F_DUMP)
    }

    /// 모든 테이블의 IPv4·IPv6 라우트 (`AF_UNSPEC` 덤프). IPv4/IPv6 가 아닌 것은 뺀다.
    pub fn routes(&mut self) -> io::Result<Vec<KernelRoute>> {
        let replies = self.dump(RouteNetlinkMessage::GetRoute(RouteMessage::default()))?;
        Ok(replies
            .iter()
            .filter_map(|m| match m {
                RouteNetlinkMessage::NewRoute(r) => parse_route(r),
                _ => None,
            })
            .collect())
    }

    pub fn links(&mut self) -> io::Result<Vec<KernelLink>> {
        let replies = self.dump(RouteNetlinkMessage::GetLink(LinkMessage::default()))?;
        Ok(replies
            .iter()
            .filter_map(|m| match m {
                RouteNetlinkMessage::NewLink(l) => Some(parse_link(l)),
                _ => None,
            })
            .collect())
    }

    pub fn addresses(&mut self) -> io::Result<Vec<KernelAddr>> {
        let replies = self.dump(RouteNetlinkMessage::GetAddress(AddressMessage::default()))?;
        Ok(replies
            .iter()
            .filter_map(|m| match m {
                RouteNetlinkMessage::NewAddress(a) => parse_addr(a),
                _ => None,
            })
            .collect())
    }

    /// 라우트를 추가·교체·삭제한다 (`CAP_NET_ADMIN` 필요).
    pub fn change(&mut self, op: ChangeOp, change: &RouteChange) -> io::Result<()> {
        let msg = route_message(op, change);
        let (msg, flags) = match op {
            ChangeOp::Add => (
                RouteNetlinkMessage::NewRoute(msg),
                NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_EXCL,
            ),
            ChangeOp::Replace => (
                RouteNetlinkMessage::NewRoute(msg),
                NLM_F_REQUEST | NLM_F_ACK | NLM_F_REPLACE,
            ),
            ChangeOp::Delete => (
                RouteNetlinkMessage::DelRoute(msg),
                NLM_F_REQUEST | NLM_F_ACK,
            ),
        };
        self.request(msg, flags).map(|_| ())
    }
}

fn route_ip(addr: &RouteAddress) -> Option<IpAddr> {
    match addr {
        RouteAddress::Inet(v4) => Some(IpAddr::V4(*v4)),
        RouteAddress::Inet6(v6) => Some(IpAddr::V6(*v6)),
        _ => None,
    }
}

fn parse_route(msg: &RouteMessage) -> Option<KernelRoute> {
    let h = &msg.header;
    let family_zero = match h.address_family {
        AddressFamily::Inet => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        AddressFamily::Inet6 => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        _ => return None,
    };
    let mut route = KernelRoute {
        dest: family_zero,
        prefix_len: h.destination_prefix_length,
        tos: h.tos,
        table: u32::from(h.table),
        protocol: u8::from(h.protocol),
        scope: u8::from(h.scope),
        kind: u8::from(h.kind),
        linkdown: h.flags.contains(RouteFlags::Linkdown),
        metric: 0,
        gateway: None,
        oif: 0,
        hops: Vec::new(),
        nhid: None,
    };
    for attr in &msg.attributes {
        match attr {
            RouteAttribute::Destination(d) => {
                if let Some(ip) = route_ip(d).filter(|ip| ip.is_ipv4() == family_zero.is_ipv4()) {
                    route.dest = ip;
                }
            }
            RouteAttribute::Gateway(g) => route.gateway = route_ip(g),
            RouteAttribute::Oif(o) => route.oif = *o,
            RouteAttribute::Priority(p) => route.metric = *p,
            RouteAttribute::Table(t) => route.table = *t,
            RouteAttribute::NhId(id) => route.nhid = Some(*id),
            RouteAttribute::MultiPath(hops) => {
                route.hops = hops
                    .iter()
                    .map(|hop| KernelHop {
                        gateway: hop.attributes.iter().find_map(|a| match a {
                            RouteAttribute::Gateway(g) => route_ip(g),
                            _ => None,
                        }),
                        oif: hop.interface_index,
                        dead: hop.flags.contains(RouteNextHopFlags::Dead),
                        linkdown: hop.flags.contains(RouteNextHopFlags::Linkdown),
                        weight: u16::from(hop.hops) + 1,
                    })
                    .collect();
            }
            _ => {}
        }
    }
    // 게이트웨이 0.0.0.0/:: 는 on-link 와 같다.
    if route.gateway.is_some_and(|g| g.is_unspecified()) {
        route.gateway = None;
    }
    Some(route)
}

fn parse_link(msg: &LinkMessage) -> KernelLink {
    let mut link = KernelLink {
        index: msg.header.index,
        name: String::new(),
        oper_state: OperState::Unknown,
        up: msg.header.flags.contains(LinkFlags::Up),
        lower_up: msg.header.flags.contains(LinkFlags::LowerUp),
    };
    for attr in &msg.attributes {
        match attr {
            LinkAttribute::IfName(name) => link.name = name.clone(),
            LinkAttribute::OperState(state) => {
                link.oper_state = match state {
                    State::NotPresent => OperState::NotPresent,
                    State::Down => OperState::Down,
                    State::LowerLayerDown => OperState::LowerLayerDown,
                    State::Testing => OperState::Testing,
                    State::Dormant => OperState::Dormant,
                    State::Up => OperState::Up,
                    _ => OperState::Unknown,
                }
            }
            _ => {}
        }
    }
    if link.name.is_empty() {
        link.name = format!("if{}", link.index);
    }
    link
}

fn parse_addr(msg: &AddressMessage) -> Option<KernelAddr> {
    // IPv4 점대점 장치는 IFA_ADDRESS 가 상대편이고 IFA_LOCAL 이 자기 주소다.
    let local = msg.attributes.iter().find_map(|a| match a {
        AddressAttribute::Local(ip) => Some(*ip),
        _ => None,
    });
    let address = msg.attributes.iter().find_map(|a| match a {
        AddressAttribute::Address(ip) => Some(*ip),
        _ => None,
    });
    Some(KernelAddr {
        index: msg.header.index,
        addr: local.or(address)?,
        prefix_len: msg.header.prefix_len,
    })
}

/// 변경 요청 메시지를 만든다. 스코프는 iproute2 와 같다: IPv4 삭제는 NOWHERE(아무 스코프나),
/// IPv4 추가는 게이트웨이가 있으면 universe 아니면 link, IPv6 는 항상 universe.
pub fn route_message(op: ChangeOp, change: &RouteChange) -> RouteMessage {
    let v4 = change.dest.is_ipv4();
    let scope = match (op, v4, &change.nexthop) {
        (_, false, _) => RouteScope::Universe,
        (ChangeOp::Delete, true, _) => RouteScope::NoWhere,
        (_, true, NextHopSpec::Single { gateway: None, .. }) => RouteScope::Link,
        (_, true, _) => RouteScope::Universe,
    };
    let mut msg = RouteMessage::default();
    msg.header = RouteHeader {
        address_family: if v4 {
            AddressFamily::Inet
        } else {
            AddressFamily::Inet6
        },
        destination_prefix_length: change.prefix_len,
        tos: change.tos,
        table: u8::try_from(change.table).unwrap_or(TABLE_COMPAT),
        protocol: RouteProtocol::from(change.protocol),
        scope,
        kind: RouteType::Unicast,
        ..Default::default()
    };
    let attrs = &mut msg.attributes;
    attrs.push(RouteAttribute::Table(change.table));
    if change.prefix_len > 0 {
        attrs.push(RouteAttribute::Destination(RouteAddress::from(change.dest)));
    }
    match &change.nexthop {
        NextHopSpec::Single { gateway, oif } => {
            if let Some(gw) = gateway {
                attrs.push(RouteAttribute::Gateway(RouteAddress::from(*gw)));
            }
            attrs.push(RouteAttribute::Oif(*oif));
        }
        NextHopSpec::Multi(hops) => {
            let hops = hops
                .iter()
                .map(|(gateway, oif)| {
                    let mut hop = RouteNextHop::default();
                    hop.interface_index = *oif;
                    if let Some(gw) = gateway {
                        hop.attributes
                            .push(RouteAttribute::Gateway(RouteAddress::from(*gw)));
                    }
                    hop
                })
                .collect();
            attrs.push(RouteAttribute::MultiPath(hops));
        }
        NextHopSpec::NhId(id) => attrs.push(RouteAttribute::NhId(*id)),
    }
    attrs.push(RouteAttribute::Priority(change.metric));
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn change(dest: &str, prefix_len: u8, nexthop: NextHopSpec) -> RouteChange {
        RouteChange {
            dest: ip(dest),
            prefix_len,
            tos: 0,
            table: TABLE_MAIN,
            protocol: PROTO_STATIC,
            metric: 100,
            nexthop,
        }
    }

    #[test]
    fn metric_normalization() {
        assert_eq!(normalize_metric(ip("2001:db8::"), 0), 1024);
        assert_eq!(normalize_metric(ip("2001:db8::"), 5), 5);
        assert_eq!(normalize_metric(ip("10.0.0.0"), 0), 0);
    }

    #[test]
    fn message_scope_follows_iproute2() {
        let gw = NextHopSpec::Single {
            gateway: Some(ip("192.0.2.254")),
            oif: 3,
        };
        let onlink = NextHopSpec::Single {
            gateway: None,
            oif: 3,
        };
        let c = change("198.51.100.0", 24, gw.clone());
        assert_eq!(
            route_message(ChangeOp::Add, &c).header.scope,
            RouteScope::Universe
        );
        assert_eq!(
            route_message(ChangeOp::Delete, &c).header.scope,
            RouteScope::NoWhere
        );
        let c = change("198.51.100.0", 24, onlink);
        assert_eq!(
            route_message(ChangeOp::Add, &c).header.scope,
            RouteScope::Link
        );
        let c = change("2001:db8::", 32, gw);
        assert_eq!(
            route_message(ChangeOp::Delete, &c).header.scope,
            RouteScope::Universe
        );
    }

    #[test]
    fn message_attributes() {
        let c = change(
            "0.0.0.0",
            0,
            NextHopSpec::Single {
                gateway: Some(ip("192.0.2.254")),
                oif: 7,
            },
        );
        let m = route_message(ChangeOp::Add, &c);
        assert_eq!(m.header.table, 254);
        assert_eq!(m.header.kind, RouteType::Unicast);
        assert_eq!(m.header.protocol, RouteProtocol::Static);
        // 기본 경로에는 RTA_DST 를 넣지 않는다.
        assert!(
            !m.attributes
                .iter()
                .any(|a| matches!(a, RouteAttribute::Destination(_)))
        );
        assert!(m.attributes.contains(&RouteAttribute::Oif(7)));
        assert!(m.attributes.contains(&RouteAttribute::Priority(100)));

        let mut c = change("198.51.100.0", 24, NextHopSpec::NhId(9));
        c.table = 1000;
        let m = route_message(ChangeOp::Delete, &c);
        assert_eq!(m.header.table, TABLE_COMPAT);
        assert!(m.attributes.contains(&RouteAttribute::Table(1000)));
        assert!(m.attributes.contains(&RouteAttribute::NhId(9)));
        assert!(
            !m.attributes
                .iter()
                .any(|a| matches!(a, RouteAttribute::Oif(_) | RouteAttribute::Gateway(_)))
        );
    }

    /// 덤프 해석: 실제 커널 메시지 모양을 만들어 되돌려 본다.
    #[test]
    fn parse_multipath_route() {
        let c = change(
            "198.51.100.0",
            24,
            NextHopSpec::Multi(vec![(Some(ip("192.0.2.1")), 3), (Some(ip("192.0.2.2")), 4)]),
        );
        let mut m = route_message(ChangeOp::Add, &c);
        m.header.flags = RouteFlags::Linkdown;
        let r = parse_route(&m).unwrap();
        assert_eq!(r.dest, ip("198.51.100.0"));
        assert_eq!(r.metric, 100);
        assert_eq!(r.kind, RTN_UNICAST);
        assert!(r.linkdown);
        assert_eq!(r.oif, 0);
        assert_eq!(r.hops.len(), 2);
        assert_eq!(r.hops[1].gateway, Some(ip("192.0.2.2")));
        assert_eq!(r.hops[1].oif, 4);
        assert_eq!(r.hops[0].weight, 1);
    }

    /// 읽기 전용: 이 PC(또는 컨테이너)의 실제 라우트·링크를 덤프한다. 권한이 필요 없다.
    #[test]
    fn dumps_live_tables_read_only() {
        let mut nl = Netlink::open().expect("netlink 소켓");
        let links = nl.links().expect("링크 덤프");
        let lo = links.iter().find(|l| l.name == "lo").expect("lo");
        assert!(lo.connected());
        let addrs = nl.addresses().expect("주소 덤프");
        assert!(
            addrs
                .iter()
                .any(|a| a.index == lo.index && a.addr == ip("127.0.0.1"))
        );
        let routes = nl.routes().expect("라우트 덤프");
        // local 테이블에는 127.0.0.1 local 라우트가 항상 있다.
        assert!(
            routes.iter().any(|r| r.table == TABLE_LOCAL
                && r.kind == RTN_LOCAL
                && r.dest == ip("127.0.0.1"))
        );
    }
}
