//! 화면 ↔ 도우미 프로토콜 (docs/LINUX.md 5절): 한 줄에 JSON 명령 하나, 응답도 한 줄 JSON.
//!
//! 화면(`helper_client.rs`)과 도우미(`src/bin/routeworker-helper.rs`)가 함께 쓴다. 도우미는 이 파일을
//! `#[path]` 로 넣으므로 `crate::` 를 쓰지 않는다 (std, serde, 형제 모듈 `netlink` 만).
//!
//! ```text
//! → {"op":"add","dest":"198.51.100.0","prefix":24,"gateway":"192.0.2.254","ifindex":3,"metric":100,"table":254}
//! → {"op":"replace", (add 와 같은 칸)}
//! → {"op":"delete","dest":"198.51.100.0","prefix":24,"gateway":"192.0.2.254","ifindex":3,"metric":100,
//!    "table":254,"protocol":4,"tos":0,"nexthops":[],"nhid":null}
//! ← {"ok":true,"errno":0,"message":""}
//! ← {"ok":false,"errno":17,"message":"File exists (os error 17)"}
//! ```
//!
//! 받는 것은 main 테이블의 unicast 라우트 추가·교체·삭제뿐이다. 추가·교체는 항상 `proto static`, TOS 0 으로
//! 만든다. 삭제는 덤프에서 얻은 키를 모두 담아야 하고, 도우미는 정확히 같은 라우트가 있을 때만 지운다
//! (커널은 메트릭 0·프로토콜 0 을 "아무것"으로 읽으므로 다른 라우트가 지워질 수 있다).

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use super::netlink::{
    ChangeOp, KernelRoute, NextHopSpec, PROTO_STATIC, PROTO_UNSPEC, RTN_UNICAST, RouteChange,
    TABLE_MAIN,
};

/// 한 줄의 최대 길이 (바이트, 줄바꿈 제외). 넘으면 도우미는 거부하고 끝낸다.
pub const MAX_LINE: usize = 4096;
/// 도우미 한 번 실행에서 받는 최대 명령 수.
pub const MAX_COMMANDS: usize = 1024;
/// 다중 경로 삭제에서 받는 최대 nexthop 수.
pub const MAX_HOPS: usize = 32;

/// `EINVAL`: 형식·검증 오류.
pub const EINVAL: i32 = 22;
/// `ESRCH`: 지울(바꿀) 라우트가 없다.
pub const ESRCH: i32 = 3;
/// `ENOTUNIQ`: 같은 키의 라우트가 여럿이라 교체할 대상을 정할 수 없다.
pub const ENOTUNIQ: i32 = 76;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Request {
    /// 새 라우트 (같은 대상·메트릭이 있으면 EEXIST).
    Add {
        dest: IpAddr,
        prefix: u8,
        gateway: Option<IpAddr>,
        ifindex: u32,
        metric: u32,
        table: u32,
    },
    /// 같은 대상·메트릭의 라우트 하나를 이 게이트웨이·장치로 바꾼다 (원자적).
    Replace {
        dest: IpAddr,
        prefix: u8,
        gateway: Option<IpAddr>,
        ifindex: u32,
        metric: u32,
        table: u32,
    },
    /// 덤프에서 얻은 라우트 하나를 정확히 지운다. 다중 경로는 `nexthops` 전부(통째 삭제),
    /// nexthop 객체 라우트는 `nhid` 로 지정하고, 이때 `gateway` 는 null, `ifindex` 는 0 이다.
    Delete {
        dest: IpAddr,
        prefix: u8,
        gateway: Option<IpAddr>,
        ifindex: u32,
        metric: u32,
        table: u32,
        protocol: u8,
        tos: u8,
        #[serde(default)]
        nexthops: Vec<Hop>,
        #[serde(default)]
        nhid: Option<u32>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hop {
    pub gateway: Option<IpAddr>,
    pub ifindex: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub ok: bool,
    /// 0 이면 성공. 그 밖에는 커널의 errno, 또는 도우미의 검증 거부(EINVAL·ESRCH·ENOTUNIQ).
    pub errno: i32,
    pub message: String,
}

impl Response {
    pub fn ok() -> Self {
        Self {
            ok: true,
            errno: 0,
            message: String::new(),
        }
    }

    pub fn error(errno: i32, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            errno,
            message: message.into(),
        }
    }
}

/// 검증을 마친 명령.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub op: ChangeOp,
    pub change: RouteChange,
}

/// 거부 사유 (errno + 짧은 문구).
pub type Reject = (i32, String);

fn invalid(message: impl Into<String>) -> Reject {
    (EINVAL, message.into())
}

/// 한 줄을 해석하고 검증한다.
pub fn parse_line(line: &str) -> Result<Command, Reject> {
    let request: Request =
        serde_json::from_str(line).map_err(|e| invalid(format!("bad request: {e}")))?;
    validate(&request)
}

fn max_prefix(ip: IpAddr) -> u8 {
    if ip.is_ipv4() { 32 } else { 128 }
}

/// 호스트 비트가 0 인지.
fn is_network(ip: IpAddr, prefix: u8) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let bits = u32::from(v4);
            prefix >= 32 || bits.checked_shl(u32::from(prefix)).unwrap_or(0) == 0
        }
        IpAddr::V6(v6) => {
            let bits = u128::from(v6);
            prefix >= 128 || bits.checked_shl(u32::from(prefix)).unwrap_or(0) == 0
        }
    }
}

fn check_dest(dest: IpAddr, prefix: u8, table: u32) -> Result<(), Reject> {
    if table != TABLE_MAIN {
        return Err(invalid(format!(
            "only table {TABLE_MAIN} (main) is allowed"
        )));
    }
    if prefix > max_prefix(dest) {
        return Err(invalid("prefix length out of range"));
    }
    if !is_network(dest, prefix) {
        return Err(invalid("destination has host bits set"));
    }
    Ok(())
}

fn check_gateway(dest: IpAddr, gateway: Option<IpAddr>) -> Result<(), Reject> {
    let Some(gw) = gateway else {
        return Ok(());
    };
    if gw.is_ipv4() != dest.is_ipv4() {
        return Err(invalid("gateway family differs from destination"));
    }
    if gw.is_unspecified() {
        return Err(invalid("unspecified gateway (use null for on-link)"));
    }
    if gw.is_multicast() {
        return Err(invalid("multicast gateway"));
    }
    if let IpAddr::V4(v4) = gw
        && v4.is_broadcast()
    {
        return Err(invalid("broadcast gateway"));
    }
    Ok(())
}

fn check_ifindex(ifindex: u32) -> Result<(), Reject> {
    // 커널의 ifindex 는 양의 int 다.
    if ifindex == 0 || ifindex > i32::MAX as u32 {
        return Err(invalid("interface index out of range"));
    }
    Ok(())
}

/// 모든 칸을 다시 검증한다 (화면이 이미 검증했어도 믿지 않는다).
pub fn validate(request: &Request) -> Result<Command, Reject> {
    match *request {
        Request::Add {
            dest,
            prefix,
            gateway,
            ifindex,
            metric,
            table,
        }
        | Request::Replace {
            dest,
            prefix,
            gateway,
            ifindex,
            metric,
            table,
        } => {
            check_dest(dest, prefix, table)?;
            check_gateway(dest, gateway)?;
            check_ifindex(ifindex)?;
            let op = if matches!(request, Request::Add { .. }) {
                ChangeOp::Add
            } else {
                ChangeOp::Replace
            };
            Ok(Command {
                op,
                change: RouteChange {
                    dest,
                    prefix_len: prefix,
                    tos: 0,
                    table,
                    protocol: PROTO_STATIC,
                    metric,
                    nexthop: NextHopSpec::Single {
                        gateway,
                        oif: ifindex,
                    },
                },
            })
        }
        Request::Delete {
            dest,
            prefix,
            gateway,
            ifindex,
            metric,
            table,
            protocol,
            tos,
            ref nexthops,
            nhid,
        } => {
            check_dest(dest, prefix, table)?;
            if protocol == PROTO_UNSPEC {
                return Err(invalid("protocol 0 would match any route"));
            }
            if dest.is_ipv6() && metric == 0 {
                return Err(invalid("IPv6 metric 0 would match any route"));
            }
            let nexthop = match (nhid, nexthops.is_empty()) {
                (Some(_), false) => return Err(invalid("nhid and nexthops are exclusive")),
                (Some(id), true) => {
                    if id == 0 {
                        return Err(invalid("nhid 0"));
                    }
                    if gateway.is_some() || ifindex != 0 {
                        return Err(invalid("nhid route: gateway must be null, ifindex 0"));
                    }
                    NextHopSpec::NhId(id)
                }
                (None, false) => {
                    if !(2..=MAX_HOPS).contains(&nexthops.len()) {
                        return Err(invalid("multipath needs 2..=32 nexthops"));
                    }
                    if gateway.is_some() || ifindex != 0 {
                        return Err(invalid("multipath route: gateway must be null, ifindex 0"));
                    }
                    for hop in nexthops {
                        check_gateway(dest, hop.gateway)?;
                        check_ifindex(hop.ifindex)?;
                    }
                    NextHopSpec::Multi(nexthops.iter().map(|h| (h.gateway, h.ifindex)).collect())
                }
                (None, true) => {
                    check_gateway(dest, gateway)?;
                    check_ifindex(ifindex)?;
                    NextHopSpec::Single {
                        gateway,
                        oif: ifindex,
                    }
                }
            };
            Ok(Command {
                op: ChangeOp::Delete,
                change: RouteChange {
                    dest,
                    prefix_len: prefix,
                    tos,
                    table,
                    protocol,
                    metric,
                    nexthop,
                },
            })
        }
    }
}

/// 커널이 같은 라우트로 보는 키: (패밀리, 대상/길이, TOS, 테이블, 메트릭).
pub fn same_kernel_key(route: &KernelRoute, change: &RouteChange) -> bool {
    route.dest == change.dest
        && route.prefix_len == change.prefix_len
        && route.tos == change.tos
        && route.table == change.table
        && route.metric == super::netlink::normalize_metric(change.dest, change.metric)
}

/// 삭제 명령이 이 라우트를 정확히 가리키는지 (키 + 종류 unicast + 프로토콜 + 다음 홉 전부).
pub fn exactly_matches(route: &KernelRoute, change: &RouteChange) -> bool {
    if !same_kernel_key(route, change)
        || route.kind != RTN_UNICAST
        || route.protocol != change.protocol
    {
        return false;
    }
    match &change.nexthop {
        NextHopSpec::Single { gateway, oif } => {
            route.hops.is_empty()
                && route.nhid.is_none()
                && route.gateway == *gateway
                && route.oif == *oif
        }
        NextHopSpec::Multi(hops) => {
            route.nhid.is_none()
                && route.hops.len() == hops.len()
                && route
                    .hops
                    .iter()
                    .zip(hops)
                    .all(|(h, (gw, oif))| h.gateway == *gw && h.oif == *oif)
        }
        NextHopSpec::NhId(id) => route.nhid == Some(*id),
    }
}

/// 교체해도 되는지: main 테이블에 같은 키의 라우트가 정확히 하나이고, 그것이 단일 경로 unicast 다.
pub fn check_replace_target(routes: &[KernelRoute], change: &RouteChange) -> Result<(), Reject> {
    let same: Vec<&KernelRoute> = routes
        .iter()
        .filter(|r| same_kernel_key(r, change))
        .collect();
    match same.as_slice() {
        [] => Err((
            ESRCH,
            "no route with this destination and metric".to_owned(),
        )),
        [r] if r.kind == RTN_UNICAST && r.hops.is_empty() && r.nhid.is_none() => Ok(()),
        [_] => Err(invalid("only single-path unicast routes can be replaced")),
        many => Err((
            ENOTUNIQ,
            format!("{} routes share this destination and metric", many.len()),
        )),
    }
}

/// 삭제해도 되는지: 정확히 같은 라우트가 있어야 한다.
pub fn check_delete_target(routes: &[KernelRoute], change: &RouteChange) -> Result<(), Reject> {
    if routes.iter().any(|r| exactly_matches(r, change)) {
        Ok(())
    } else {
        Err((ESRCH, "no exactly matching route".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::netlink::{KernelHop, PROTO_DHCP, PROTO_KERNEL, RTN_BLACKHOLE};
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn errno(line: &str) -> i32 {
        parse_line(line).expect_err(line).0
    }

    #[test]
    fn accepts_add_replace_delete() {
        let add = parse_line(
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":"192.0.2.254","ifindex":3,"metric":100,"table":254}"#,
        )
        .unwrap();
        assert_eq!(add.op, ChangeOp::Add);
        assert_eq!(add.change.protocol, PROTO_STATIC);
        assert_eq!(add.change.tos, 0);
        assert_eq!(
            add.change.nexthop,
            NextHopSpec::Single {
                gateway: Some(ip("192.0.2.254")),
                oif: 3
            }
        );

        let rep = parse_line(
            r#"{"op":"replace","dest":"2001:db8::","prefix":32,"gateway":null,"ifindex":3,"metric":0,"table":254}"#,
        )
        .unwrap();
        assert_eq!(rep.op, ChangeOp::Replace);

        let del = parse_line(
            r#"{"op":"delete","dest":"0.0.0.0","prefix":0,"gateway":"192.0.2.1","ifindex":2,"metric":100,"table":254,"protocol":16,"tos":0}"#,
        )
        .unwrap();
        assert_eq!(del.op, ChangeOp::Delete);
        assert_eq!(del.change.protocol, PROTO_DHCP);

        let multi = parse_line(
            r#"{"op":"delete","dest":"198.51.100.0","prefix":24,"gateway":null,"ifindex":0,"metric":0,"table":254,"protocol":4,"tos":0,
               "nexthops":[{"gateway":"192.0.2.1","ifindex":3},{"gateway":"192.0.2.2","ifindex":3}]}"#,
        )
        .unwrap();
        assert!(matches!(multi.change.nexthop, NextHopSpec::Multi(ref h) if h.len() == 2));

        let nh = parse_line(
            r#"{"op":"delete","dest":"198.51.100.0","prefix":24,"gateway":null,"ifindex":0,"metric":0,"table":254,"protocol":4,"tos":0,"nhid":7}"#,
        )
        .unwrap();
        assert_eq!(nh.change.nexthop, NextHopSpec::NhId(7));
    }

    #[test]
    fn rejects_malformed_and_out_of_scope() {
        let base =
            r#""dest":"198.51.100.0","prefix":24,"gateway":"192.0.2.254","ifindex":3,"metric":100"#;
        for line in [
            "",
            "not json",
            "{}",
            r#"{"op":"flush"}"#,
            r#"{"op":"add"}"#,
            // 모르는 칸 (속성을 몰래 넣지 못하게)
            &format!(r#"{{"op":"add",{base},"table":254,"protocol":4}}"#),
            &format!(r#"{{"op":"add",{base},"table":254,"type":"blackhole"}}"#),
            &format!(r#"{{"op":"add",{base},"table":254,"cmd":"rm -rf /"}}"#),
            // main 이 아닌 테이블
            &format!(r#"{{"op":"add",{base},"table":100}}"#),
            &format!(r#"{{"op":"replace",{base},"table":255}}"#),
            // 범위·형식
            r#"{"op":"add","dest":"198.51.100.0","prefix":33,"gateway":null,"ifindex":3,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":300,"gateway":null,"ifindex":3,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.7","prefix":24,"gateway":null,"ifindex":3,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":"2001:db8::1","ifindex":3,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":"0.0.0.0","ifindex":3,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":"224.0.0.1","ifindex":3,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":"255.255.255.255","ifindex":3,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":null,"ifindex":0,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":null,"ifindex":4294967295,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":null,"ifindex":3,"metric":-1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0/24","prefix":24,"gateway":null,"ifindex":3,"metric":1,"table":254}"#,
            r#"{"op":"add","dest":"198.51.100.0","prefix":24,"gateway":null,"ifindex":"eth0","metric":1,"table":254}"#,
        ] {
            assert_eq!(errno(line), EINVAL, "{line}");
        }
    }

    #[test]
    fn delete_must_be_fully_specified() {
        // 칸이 빠지면 거부 (protocol·tos·table·metric 은 필수).
        for missing in ["protocol", "tos", "table", "metric", "ifindex", "prefix"] {
            let mut fields = vec![
                r#""op":"delete""#.to_owned(),
                r#""dest":"198.51.100.0""#.to_owned(),
                r#""gateway":"192.0.2.254""#.to_owned(),
            ];
            for (k, v) in [
                ("prefix", "24"),
                ("ifindex", "3"),
                ("metric", "100"),
                ("table", "254"),
                ("protocol", "4"),
                ("tos", "0"),
            ] {
                if k != missing {
                    fields.push(format!(r#""{k}":{v}"#));
                }
            }
            let line = format!("{{{}}}", fields.join(","));
            assert_eq!(errno(&line), EINVAL, "{line}");
        }
        let base = r#""op":"delete","dest":"198.51.100.0","prefix":24,"table":254,"tos":0"#;
        for tail in [
            // 와일드카드가 되는 값
            r#""gateway":"192.0.2.254","ifindex":3,"metric":100,"protocol":0"#,
            // 다중 경로·nhid 의 모양
            r#""gateway":"192.0.2.254","ifindex":3,"metric":1,"protocol":4,"nexthops":[{"gateway":"192.0.2.1","ifindex":3},{"gateway":"192.0.2.2","ifindex":3}]"#,
            r#""gateway":null,"ifindex":0,"metric":1,"protocol":4,"nexthops":[{"gateway":"192.0.2.1","ifindex":3}]"#,
            r#""gateway":null,"ifindex":0,"metric":1,"protocol":4,"nexthops":[{"gateway":"192.0.2.1","ifindex":3},{"gateway":"192.0.2.2","ifindex":0}]"#,
            r#""gateway":null,"ifindex":3,"metric":1,"protocol":4,"nhid":5"#,
            r#""gateway":null,"ifindex":0,"metric":1,"protocol":4,"nhid":0"#,
            r#""gateway":null,"ifindex":0,"metric":1,"protocol":4,"nhid":5,"nexthops":[{"gateway":"192.0.2.1","ifindex":3},{"gateway":"192.0.2.2","ifindex":3}]"#,
        ] {
            let line = format!("{{{base},{tail}}}");
            assert_eq!(errno(&line), EINVAL, "{line}");
        }
        // IPv6 메트릭 0 은 와일드카드다.
        assert_eq!(
            errno(
                r#"{"op":"delete","dest":"2001:db8::","prefix":32,"gateway":null,"ifindex":3,"metric":0,"table":254,"protocol":4,"tos":0}"#
            ),
            EINVAL
        );
    }

    #[test]
    fn response_roundtrip() {
        let ok = serde_json::to_string(&Response::ok()).unwrap();
        assert_eq!(ok, r#"{"ok":true,"errno":0,"message":""}"#);
        let err: Response =
            serde_json::from_str(r#"{"ok":false,"errno":17,"message":"File exists"}"#).unwrap();
        assert_eq!(err, Response::error(17, "File exists"));
        // 화면이 보내는 요청을 도우미가 그대로 받는다.
        let req = Request::Delete {
            dest: ip("198.51.100.0"),
            prefix: 24,
            gateway: None,
            ifindex: 0,
            metric: 7,
            table: 254,
            protocol: 3,
            tos: 0,
            nexthops: vec![
                Hop {
                    gateway: Some(ip("192.0.2.1")),
                    ifindex: 3,
                },
                Hop {
                    gateway: None,
                    ifindex: 4,
                },
            ],
            nhid: None,
        };
        let line = serde_json::to_string(&req).unwrap();
        assert!(!line.contains('\n'));
        assert!(parse_line(&line).is_ok(), "{line}");
    }

    fn kroute(dest: &str, prefix: u8, gw: Option<&str>, oif: u32, metric: u32) -> KernelRoute {
        KernelRoute {
            dest: ip(dest),
            prefix_len: prefix,
            tos: 0,
            table: TABLE_MAIN,
            protocol: PROTO_STATIC,
            scope: 0,
            kind: RTN_UNICAST,
            linkdown: false,
            metric,
            gateway: gw.map(ip),
            oif,
            hops: Vec::new(),
            nhid: None,
        }
    }

    fn del(dest: &str, prefix: u8, gw: Option<&str>, oif: u32, metric: u32) -> RouteChange {
        RouteChange {
            dest: ip(dest),
            prefix_len: prefix,
            tos: 0,
            table: TABLE_MAIN,
            protocol: PROTO_STATIC,
            metric,
            nexthop: NextHopSpec::Single {
                gateway: gw.map(ip),
                oif,
            },
        }
    }

    #[test]
    fn exact_delete_matching() {
        let a = kroute("198.51.100.0", 24, Some("192.0.2.254"), 3, 100);
        let b = kroute("198.51.100.0", 24, Some("192.0.2.254"), 3, 200);
        let routes = vec![a.clone(), b];
        // 메트릭까지 같아야 한다.
        assert!(
            check_delete_target(
                &routes,
                &del("198.51.100.0", 24, Some("192.0.2.254"), 3, 100)
            )
            .is_ok()
        );
        assert_eq!(
            check_delete_target(&routes, &del("198.51.100.0", 24, Some("192.0.2.254"), 3, 0))
                .unwrap_err()
                .0,
            ESRCH
        );
        // 게이트웨이·장치·프로토콜이 다르면 없다.
        assert!(
            check_delete_target(
                &routes,
                &del("198.51.100.0", 24, Some("192.0.2.253"), 3, 100)
            )
            .is_err()
        );
        assert!(
            check_delete_target(
                &routes,
                &del("198.51.100.0", 24, Some("192.0.2.254"), 4, 100)
            )
            .is_err()
        );
        let mut c = del("198.51.100.0", 24, Some("192.0.2.254"), 3, 100);
        c.protocol = PROTO_KERNEL;
        assert!(check_delete_target(&routes, &c).is_err());
        // blackhole 은 unicast 가 아니므로 지우지 않는다.
        let mut bh = kroute("203.0.113.0", 24, None, 0, 0);
        bh.kind = RTN_BLACKHOLE;
        assert!(check_delete_target(&[bh], &del("203.0.113.0", 24, None, 0, 0)).is_err());

        // 다중 경로는 nexthop 전부, 순서까지.
        let mut mp = kroute("198.51.100.0", 24, None, 0, 5);
        mp.hops = vec![
            KernelHop {
                gateway: Some(ip("192.0.2.1")),
                oif: 3,
                dead: false,
                linkdown: false,
                weight: 1,
            },
            KernelHop {
                gateway: Some(ip("192.0.2.2")),
                oif: 3,
                dead: false,
                linkdown: false,
                weight: 1,
            },
        ];
        let mut c = del("198.51.100.0", 24, None, 0, 5);
        c.nexthop =
            NextHopSpec::Multi(vec![(Some(ip("192.0.2.1")), 3), (Some(ip("192.0.2.2")), 3)]);
        assert!(exactly_matches(&mp, &c));
        c.nexthop =
            NextHopSpec::Multi(vec![(Some(ip("192.0.2.2")), 3), (Some(ip("192.0.2.1")), 3)]);
        assert!(!exactly_matches(&mp, &c));
        // 단일 경로 삭제로는 다중 경로 라우트를 가리킬 수 없다.
        assert!(!exactly_matches(&mp, &del("198.51.100.0", 24, None, 0, 5)));

        // IPv6 메트릭 0 은 1024 로 저장되므로 교체 키 비교에서 같게 본다.
        let v6 = kroute("2001:db8::", 32, None, 3, 1024);
        let mut c = del("2001:db8::", 32, Some("2001:db8:1::1"), 3, 0);
        c.protocol = PROTO_STATIC;
        assert!(same_kernel_key(&v6, &c));
    }

    #[test]
    fn replace_target_rules() {
        let a = kroute("198.51.100.0", 24, Some("192.0.2.254"), 3, 100);
        let c = del("198.51.100.0", 24, Some("192.0.2.253"), 3, 100);
        assert!(check_replace_target(std::slice::from_ref(&a), &c).is_ok());
        assert_eq!(check_replace_target(&[], &c).unwrap_err().0, ESRCH);
        let mut b = a.clone();
        b.gateway = Some(ip("192.0.2.252"));
        assert_eq!(
            check_replace_target(&[a.clone(), b], &c).unwrap_err().0,
            ENOTUNIQ
        );
        // 메트릭이 다른 라우트는 같은 키가 아니다.
        let other = kroute("198.51.100.0", 24, Some("192.0.2.254"), 3, 200);
        assert!(check_replace_target(&[a.clone(), other], &c).is_ok());
        let mut mp = a;
        mp.hops = vec![
            KernelHop {
                gateway: Some(ip("192.0.2.1")),
                oif: 3,
                dead: false,
                linkdown: false,
                weight: 1,
            };
            2
        ];
        assert_eq!(check_replace_target(&[mp], &c).unwrap_err().0, EINVAL);
    }
}
