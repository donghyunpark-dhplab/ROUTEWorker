//! 라우트를 실제로 바꾸는 시험. **시험 컨테이너(`tools/linux-test/`) 안에서 root 로만** 돈다.
//!
//! 모두 `#[ignore]` 이고, 다음을 모두 만족할 때만 무엇이든 한다 (아니면 SKIP 으로 통과):
//! `ROUTEWORKER_CONTAINER_TESTS=1`, `/.dockerenv` 있음, 호스트 이름 `routeworker-test`, root.
//! 실행은 `tools/linux-test/tests/t4-step2.sh` 를 쓴다 (도우미 설치, 덮어쓰기 경로, `--test-threads=1`).
//!
//! 장치는 이 시험이 만드는 `rwc*` dummy 뿐이고, 대상은 문서용 대역(192.0.2.0/24, 198.51.100.0/24,
//! 203.0.113.0/24, 2001:db8::/32)이다.

use std::net::IpAddr;
use std::process::Command;

use super::helper_client::{self, HELPER_PATH, Launch, Session};
use super::netlink::{
    ChangeOp, KernelRoute, Netlink, NextHopSpec, PROTO_STATIC, RouteChange, TABLE_MAIN,
};
use super::proto::Request;
use super::{EditPlan, plan_edit, routes};
use crate::model::{Route, RouteKind, RouteSpec};
use crate::platform;

/// 컨테이너 안이 아니면 false (그 시험은 아무것도 하지 않고 통과한다).
fn in_test_container() -> bool {
    let env = std::env::var("ROUTEWORKER_CONTAINER_TESTS").is_ok_and(|v| v == "1");
    let docker = std::path::Path::new("/.dockerenv").exists();
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .is_ok_and(|h| h.trim() == "routeworker-test");
    // SAFETY: geteuid 는 부작용이 없다.
    let root = unsafe { libc::geteuid() } == 0;
    let ok = env && docker && host && root;
    if !ok {
        eprintln!("SKIP: 시험 컨테이너 밖 (env={env} docker={docker} host={host} root={root})");
    }
    ok
}

/// 시험 단언용 `ip` (앱 코드는 `ip` 를 부르지 않는다).
fn ip_cmd(args: &str) -> String {
    let out = Command::new("ip")
        .args(args.split_whitespace())
        .output()
        .expect("ip");
    assert!(
        out.status.success(),
        "ip {args}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn ip_try(args: &str) {
    let _ = Command::new("ip").args(args.split_whitespace()).output();
}

/// dummy 장치를 새로 만든다 (있으면 지우고). NM 이 건드리지 않게 unmanaged 로 둔다.
fn dummy(name: &str, addrs: &[&str]) -> u32 {
    ip_try(&format!("link del {name}"));
    ip_cmd(&format!("link add {name} type dummy"));
    let _ = Command::new("nmcli")
        .args(["dev", "set", name, "managed", "no"])
        .output();
    for a in addrs {
        ip_cmd(&format!("addr add {a} dev {name}"));
    }
    ip_cmd(&format!("link set {name} up"));
    // IPv6 주소의 DAD 가 끝나야 그 대역의 게이트웨이를 쓸 수 있다 (nodad 로 넣어도 잠깐 기다린다).
    std::thread::sleep(std::time::Duration::from_millis(300));
    std::fs::read_to_string(format!("/sys/class/net/{name}/ifindex"))
        .expect("ifindex")
        .trim()
        .parse()
        .unwrap()
}

struct Dummy(&'static str);

impl Drop for Dummy {
    fn drop(&mut self) {
        // 장치를 지우면 그 장치의 라우트도 커널이 지운다.
        ip_try(&format!("link del {}", self.0));
    }
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn main_routes() -> Vec<Route> {
    routes::list_routes(routes::Tables::Main).expect("list_routes")
}

fn find<'a>(all: &'a [Route], dest: &str, prefix: u8) -> Vec<&'a Route> {
    all.iter()
        .filter(|r| r.dest == ip(dest) && r.prefix_len == prefix)
        .collect()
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

fn change(dest: &str, prefix: u8, gw: Option<&str>, oif: u32, metric: u32) -> RouteChange {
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

fn errno(r: std::io::Result<()>) -> Option<i32> {
    r.err().and_then(|e| e.raw_os_error())
}

/// 도우미 실행 횟수 (t4-step2.sh 의 덮어쓰기 래퍼가 실행마다 한 줄씩 남긴다).
fn helper_runs() -> usize {
    std::fs::read_to_string("/tmp/rw-helper-runs.log")
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn netlink_read_add_replace_delete_v4_v6() {
    if !in_test_container() {
        return;
    }
    let idx = dummy("rwc0", &["192.0.2.1/24", "2001:db8:c0::1/64 nodad"]);
    let _d = Dummy("rwc0");
    let mut nl = Netlink::open().unwrap();

    // 읽기: 컨테이너의 eth0 연결 라우트, dummy 의 kernel 라우트.
    let all = main_routes();
    let eth0 = find(&all, "172.30.57.0", 24);
    assert_eq!(eth0.len(), 1, "eth0 172.30.57.0/24");
    assert_eq!(eth0[0].kind, RouteKind::System);
    assert!(eth0[0].is_on_link());
    let connected = find(&all, "192.0.2.0", 24);
    assert_eq!(connected[0].if_index, idx);
    let ifaces = routes::list_interfaces().unwrap();
    let d = ifaces.iter().find(|i| i.index == idx).unwrap();
    assert_eq!(d.alias, "rwc0");
    assert!(d.connected);
    assert!(d.addrs.contains(&(ip("192.0.2.1"), 24)));

    for (dest, prefix, gw, gw2) in [
        ("198.51.100.0", 24, "192.0.2.254", "192.0.2.253"),
        ("2001:db8:100::", 48, "2001:db8:c0::fe", "2001:db8:c0::fd"),
    ] {
        // 추가 (proto static) → 목록에 정적으로 보인다.
        nl.change(ChangeOp::Add, &change(dest, prefix, Some(gw), idx, 100))
            .unwrap();
        let all = main_routes();
        let r = find(&all, dest, prefix);
        assert_eq!(r.len(), 1, "{dest}");
        assert_eq!(r[0].kind, RouteKind::Static);
        assert_eq!(r[0].next_hop, ip(gw));
        assert_eq!(r[0].metric, 100);
        // 교체: 같은 키에서 게이트웨이만.
        nl.change(
            ChangeOp::Replace,
            &change(dest, prefix, Some(gw2), idx, 100),
        )
        .unwrap();
        let all = main_routes();
        let r = find(&all, dest, prefix);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].next_hop, ip(gw2));
        // 삭제 (정확히).
        nl.change(ChangeOp::Delete, &change(dest, prefix, Some(gw2), idx, 100))
            .unwrap();
        assert!(find(&main_routes(), dest, prefix).is_empty());
    }

    // IPv6 메트릭 0 → 1024, on-link.
    nl.change(ChangeOp::Add, &change("2001:db8:101::", 48, None, idx, 0))
        .unwrap();
    let all = main_routes();
    let r = find(&all, "2001:db8:101::", 48);
    assert_eq!(r[0].metric, 1024);
    assert!(r[0].is_on_link());
    // 키는 폼의 메트릭 0 과 같다.
    assert_eq!(r[0].key(), spec("2001:db8:101::", 48, None, idx, 0).key());

    // proto boot(`ip route add` 기본값) → "수동".
    ip_cmd("route add 203.0.113.0/24 via 192.0.2.254 dev rwc0");
    let all = main_routes();
    let r = find(&all, "203.0.113.0", 24);
    assert_eq!(r[0].kind, RouteKind::Manual);
    assert_eq!(r[0].kind_text(), "수동");
    assert!(r[0].is_static());
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn error_codes() {
    if !in_test_container() {
        return;
    }
    let idx = dummy("rwc1", &["192.0.2.1/24", "2001:db8:c1::1/64 nodad"]);
    let _d = Dummy("rwc1");
    let mut nl = Netlink::open().unwrap();
    let c = change("198.51.100.0", 24, Some("192.0.2.254"), idx, 100);
    nl.change(ChangeOp::Add, &c).unwrap();
    // 같은 것을 다시: EEXIST(17). 같은 대상·메트릭에 게이트웨이만 달라도 EEXIST.
    assert_eq!(errno(nl.change(ChangeOp::Add, &c)), Some(17));
    let other_gw = change("198.51.100.0", 24, Some("192.0.2.253"), idx, 100);
    assert_eq!(errno(nl.change(ChangeOp::Add, &other_gw)), Some(17));
    // 없는 것 지우기: ESRCH(3).
    let missing = change("198.51.100.0", 24, Some("192.0.2.254"), idx, 999);
    assert_eq!(errno(nl.change(ChangeOp::Delete, &missing)), Some(3));
    // 게이트웨이가 서브넷 밖: ENETUNREACH(101).
    let unreach = change("203.0.113.0", 24, Some("10.255.0.1"), idx, 1);
    assert_eq!(errno(nl.change(ChangeOp::Add, &unreach)), Some(101));
    // 바꿀 것이 없는 교체(CREATE 없음): ENOENT(2).
    let none = change("203.0.113.0", 24, Some("192.0.2.254"), idx, 1);
    assert_eq!(errno(nl.change(ChangeOp::Replace, &none)), Some(2));
    // 없는 장치: ENODEV(19).
    let nodev = change("203.0.113.0", 24, None, 999_999, 1);
    assert_eq!(errno(nl.change(ChangeOp::Add, &nodev)), Some(19));
    // IPv6 도 같다.
    let c6 = change("2001:db8:200::", 48, Some("2001:db8:c1::fe"), idx, 5);
    nl.change(ChangeOp::Add, &c6).unwrap();
    assert_eq!(errno(nl.change(ChangeOp::Add, &c6)), Some(17));
    let mut m6 = c6.clone();
    m6.metric = 6;
    assert_eq!(errno(nl.change(ChangeOp::Delete, &m6)), Some(3));
    // 화면 문구 (EPERM 은 일반 사용자로 도우미를 돌리는 tests/linux_helper.rs 에서 실측).
    for (e, text) in [
        (17, "이미 있습니다"),
        (3, "찾을 수 없습니다"),
        (101, "서브넷 밖"),
        (1, "권한이 없습니다"),
    ] {
        assert!(helper_client::errno_hint(e).contains(text), "{e}");
    }
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn same_key_two_metrics() {
    if !in_test_container() {
        return;
    }
    let idx = dummy("rwc2", &["192.0.2.1/24", "2001:db8:c2::1/64 nodad"]);
    let _d = Dummy("rwc2");
    let mut nl = Netlink::open().unwrap();
    for (dest, prefix, gw) in [
        ("198.51.100.0", 24, "192.0.2.254"),
        ("2001:db8:300::", 48, "2001:db8:c2::fe"),
    ] {
        // 대상·게이트웨이·장치가 같고 메트릭만 다른 두 라우트가 함께 있다.
        nl.change(ChangeOp::Add, &change(dest, prefix, Some(gw), idx, 100))
            .unwrap();
        nl.change(ChangeOp::Add, &change(dest, prefix, Some(gw), idx, 200))
            .unwrap();
        let all = main_routes();
        let two = find(&all, dest, prefix);
        assert_eq!(two.len(), 2, "{dest}");
        assert_ne!(two[0].key(), two[1].key());
        // 서로 다른 키라 둘 다 편집할 수 있다.
        for r in &two {
            assert!(super::edit_block_reason(r, &all).is_none());
        }
        // 메트릭 200 만 정확히 지운다 (도우미 경로).
        let m200 = two.iter().find(|r| r.metric == 200).unwrap();
        platform::delete_route(m200).expect("delete metric 200");
        let all = main_routes();
        let left = find(&all, dest, prefix);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].metric, 100);
        // 메트릭이 없는(0) 삭제 명령은 도우미가 거부하거나(IPv6) 정확히 맞는 것이 없어 거부한다(IPv4).
        let mut ghost = left[0].clone();
        ghost.metric = 0;
        assert!(platform::delete_route(&ghost).is_err());
        assert_eq!(find(&main_routes(), dest, prefix).len(), 1);
    }
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn linkdown_multipath_blackhole_nhid_listing() {
    if !in_test_container() {
        return;
    }
    let a = dummy("rwc3", &["192.0.2.1/24", "2001:db8:c3::1/64 nodad"]);
    let _da = Dummy("rwc3");
    let b = dummy("rwc4", &["198.18.0.1/24"]);
    let _db = Dummy("rwc4");

    // 캐리어만 끊긴 장치의 라우트는 linkdown 으로 남는다.
    ip_cmd("route add 203.0.113.0/24 via 198.18.0.254 dev rwc4 proto static");
    ip_cmd("link set rwc4 carrier off");
    std::thread::sleep(std::time::Duration::from_millis(200));
    let all = main_routes();
    let down = find(&all, "203.0.113.0", 24);
    assert!(down[0].raw.linkdown, "linkdown flag");
    assert_eq!(platform::route_notes(down[0], &all).link_down, Some(true));
    ip_cmd("link set rwc4 carrier on");

    // 다중 경로 (IPv4): 한 행, nexthop 둘, 편집 막힘, 삭제는 통째로.
    ip_cmd(
        "route add 198.51.100.0/24 proto static metric 7 \
         nexthop via 192.0.2.10 dev rwc3 nexthop via 198.18.0.10 dev rwc4 weight 2",
    );
    let all = main_routes();
    let mp = find(&all, "198.51.100.0", 24);
    assert_eq!(mp.len(), 1);
    let mp = mp[0];
    assert_eq!(mp.raw.hops.len(), 2);
    assert_eq!(mp.raw.hops[1].if_index, b);
    assert_eq!(mp.raw.hops[1].weight, 2);
    assert!(mp.is_on_link() && mp.if_index == 0);
    let notes = platform::route_notes(mp, &all);
    assert_eq!(notes.hops.len(), 2);
    assert!(notes.no_edit.unwrap().contains("다중 경로"));
    assert!(notes.no_delete.is_none());
    assert_eq!(
        platform::route_command(mp, &|i| if i == a { "rwc3".into() } else { "rwc4".into() })
            .unwrap(),
        "ip route add 198.51.100.0/24 metric 7 proto static nexthop via 192.0.2.10 dev rwc3 \
         nexthop via 198.18.0.10 dev rwc4 weight 2"
    );

    // blackhole / unreachable / prohibit: 보이지만 편집·삭제 막힘.
    for kind in ["blackhole", "unreachable", "prohibit"] {
        ip_cmd(&format!("route add {kind} 198.51.101.0/24 metric 3"));
        let all = main_routes();
        let r = find(&all, "198.51.101.0", 24);
        assert_eq!(r.len(), 1, "{kind}");
        let notes = platform::route_notes(r[0], &all);
        assert!(notes.type_text.unwrap().contains(kind));
        assert!(notes.no_edit.unwrap().contains(kind));
        assert!(notes.no_delete.unwrap().contains(kind));
        ip_cmd(&format!("route del {kind} 198.51.101.0/24 metric 3"));
    }

    // nexthop 객체.
    ip_try("nexthop del id 4242");
    ip_cmd("nexthop add id 4242 via 192.0.2.20 dev rwc3");
    ip_cmd("route add 198.51.102.0/24 nhid 4242 proto static metric 9");
    let all = main_routes();
    let nh = find(&all, "198.51.102.0", 24);
    assert_eq!(nh[0].raw.nhid, Some(4242));
    let notes = platform::route_notes(nh[0], &all);
    assert!(notes.no_edit.unwrap().contains("nhid 4242"));
    assert!(notes.no_delete.is_none());

    // 다른 테이블: 모든 테이블 목록에만, main 이 아니라는 표시.
    ip_cmd("route add 198.51.103.0/24 via 192.0.2.30 dev rwc3 table 100 proto static");
    let every = routes::list_routes(routes::Tables::All).unwrap();
    let t = find(&every, "198.51.103.0", 24);
    assert_eq!(t.len(), 1);
    assert_eq!(
        platform::route_notes(t[0], &every).other_table.as_deref(),
        Some("100")
    );
    assert!(find(&main_routes(), "198.51.103.0", 24).is_empty());
    ip_cmd("route del 198.51.103.0/24 table 100");
    ip_try("nexthop del id 4242");
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn platform_edit_and_delete_flows_via_helper() {
    if !in_test_container() {
        return;
    }
    assert!(
        std::env::var_os(helper_client::TEST_HELPER_ENV).is_some(),
        "t4-step2.sh 가 {} 를 정한다",
        helper_client::TEST_HELPER_ENV
    );
    assert_eq!(platform::caps().edit_mode, platform::EditMode::Helper);
    let idx = dummy("rwc5", &["192.0.2.1/24", "2001:db8:c5::1/64 nodad"]);
    let _d = Dummy("rwc5");
    let idx2 = dummy("rwc6", &["192.0.2.101/24"]);
    let _d2 = Dummy("rwc6");

    for (dest, prefix, gw, gw2) in [
        ("198.51.100.0", 24, "192.0.2.254", "192.0.2.253"),
        ("2001:db8:400::", 48, "2001:db8:c5::fe", "2001:db8:c5::fd"),
    ] {
        // 추가 (도우미 1회).
        let runs = helper_runs();
        platform::add_route(&spec(dest, prefix, Some(gw), idx, 50)).unwrap();
        assert_eq!(helper_runs(), runs + 1);
        // 같은 것을 또: EEXIST 문구.
        let err = platform::add_route(&spec(dest, prefix, Some(gw), idx, 50)).unwrap_err();
        assert!(
            err.contains("이미 있습니다") && err.contains("(오류 17)"),
            "{err}"
        );

        // 게이트웨이만 바꾸기 → 교체 (한 라우트, 새 게이트웨이).
        let all = main_routes();
        let old = find(&all, dest, prefix)[0].clone();
        let s = spec(dest, prefix, Some(gw2), idx, 50);
        assert_eq!(plan_edit(&old, &s, &all), Ok(EditPlan::Replace));
        let runs = helper_runs();
        platform::edit_route(&old, &s).unwrap();
        assert_eq!(helper_runs(), runs + 1);
        let all = main_routes();
        let now = find(&all, dest, prefix);
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].next_hop, ip(gw2));
        assert_eq!(now[0].kind, RouteKind::Static);

        // 메트릭 바꾸기 → 추가 후 정확히 삭제 (도우미 1회 = 인증 1회).
        let old = now[0].clone();
        let s = spec(dest, prefix, Some(gw2), idx, 60);
        assert_eq!(plan_edit(&old, &s, &all), Ok(EditPlan::AddThenDelete));
        let runs = helper_runs();
        platform::edit_route(&old, &s).unwrap();
        assert_eq!(helper_runs(), runs + 1, "추가+삭제가 도우미 한 번");
        let all = main_routes();
        let now = find(&all, dest, prefix);
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].metric, 60);

        // 바뀐 것 없음 → 도우미를 띄우지 않는다.
        let runs = helper_runs();
        platform::edit_route(now[0], &s).unwrap();
        assert_eq!(helper_runs(), runs);
        platform::delete_route(now[0]).unwrap();
        assert!(find(&main_routes(), dest, prefix).is_empty());
    }

    // 장치까지 바꾸는 교체 (IPv4: rwc5 → rwc6 의 같은 대역 게이트웨이).
    platform::add_route(&spec("198.51.104.0", 24, Some("192.0.2.254"), idx, 5)).unwrap();
    let all = main_routes();
    let old = find(&all, "198.51.104.0", 24)[0].clone();
    platform::edit_route(
        &old,
        &spec("198.51.104.0", 24, Some("192.0.2.250"), idx2, 5),
    )
    .unwrap();
    let all = main_routes();
    let now = find(&all, "198.51.104.0", 24);
    assert_eq!((now.len(), now[0].if_index), (1, idx2));
    platform::delete_route(now[0]).unwrap();

    // 같은 키가 둘 (append): 편집 막힘, 커널은 그대로.
    ip_cmd("route add 198.51.105.0/24 via 192.0.2.254 dev rwc5 metric 8 proto static");
    ip_cmd("route append 198.51.105.0/24 via 192.0.2.253 dev rwc5 metric 8 proto static");
    let all = main_routes();
    let two = find(&all, "198.51.105.0", 24);
    assert_eq!(two.len(), 2);
    let runs = helper_runs();
    let err = platform::edit_route(
        two[0],
        &spec("198.51.105.0", 24, Some("192.0.2.252"), idx, 8),
    )
    .unwrap_err();
    assert!(err.contains("2개"), "{err}");
    let err = platform::edit_route(
        two[0],
        &spec("198.51.105.0", 24, Some("192.0.2.254"), idx, 9),
    )
    .unwrap_err();
    assert!(err.contains("2개"), "{err}");
    assert_eq!(helper_runs(), runs, "막힌 편집은 도우미를 띄우지 않는다");
    assert_eq!(find(&main_routes(), "198.51.105.0", 24).len(), 2);
    // 정확한 삭제는 고른 쪽만 지운다.
    let second = two
        .iter()
        .find(|r| r.next_hop == ip("192.0.2.253"))
        .unwrap();
    platform::delete_route(second).unwrap();
    let all = main_routes();
    let left = find(&all, "198.51.105.0", 24);
    assert_eq!((left.len(), left[0].next_hop), (1, ip("192.0.2.254")));

    // 다중 경로 통째 삭제 (IPv4 와 IPv6).
    ip_cmd(
        "route add 198.51.106.0/24 proto static metric 4 \
         nexthop via 192.0.2.10 dev rwc5 nexthop via 192.0.2.11 dev rwc5",
    );
    ip_cmd(
        "-6 route add 2001:db8:500::/48 proto static metric 4 \
         nexthop via 2001:db8:c5::10 dev rwc5 nexthop via 2001:db8:c5::11 dev rwc5",
    );
    // nexthop 객체 라우트.
    ip_try("nexthop del id 4343");
    ip_cmd("nexthop add id 4343 via 192.0.2.20 dev rwc5");
    ip_cmd("route add 198.51.107.0/24 nhid 4343 proto static metric 9");
    let all = main_routes();
    let mp4 = find(&all, "198.51.106.0", 24)[0].clone();
    let mp6 = find(&all, "2001:db8:500::", 48)[0].clone();
    let nh = find(&all, "198.51.107.0", 24)[0].clone();
    assert_eq!(mp4.raw.hops.len(), 2);
    assert_eq!(mp6.raw.hops.len(), 2, "IPv6 ECMP 은 한 라우트로 덤프된다");
    assert_eq!(nh.raw.nhid, Some(4343));

    // 다중 삭제: 배치 한 번 = 도우미 한 번. 하나가 실패해도 나머지는 지운다.
    let mut gone = left[0].clone();
    gone.metric = 77; // 없는 라우트
    let runs = helper_runs();
    let results: Vec<Result<(), platform::Error>> = platform::batch(|| {
        [&mp4, &gone, &mp6, &nh, left[0]]
            .iter()
            .map(|r| platform::delete_route(r))
            .collect()
    });
    assert_eq!(helper_runs(), runs + 1, "배치는 도우미 한 번");
    assert!(results[0].is_ok(), "{:?}", results[0]);
    assert!(
        results[1].as_ref().unwrap_err().contains("(오류 3)"),
        "{:?}",
        results[1]
    );
    assert!(results[2].is_ok(), "{:?}", results[2]);
    assert!(results[3].is_ok(), "{:?}", results[3]);
    assert!(results[4].is_ok(), "{:?}", results[4]);
    let all = main_routes();
    for (d, p) in [
        ("198.51.106.0", 24),
        ("2001:db8:500::", 48),
        ("198.51.107.0", 24),
        ("198.51.105.0", 24),
    ] {
        assert!(find(&all, d, p).is_empty(), "{d}/{p}");
    }
    ip_try("nexthop del id 4343");

    // 서브넷 밖 게이트웨이: ENETUNREACH 문구.
    let err =
        platform::add_route(&spec("203.0.113.0", 24, Some("10.255.0.1"), idx, 1)).unwrap_err();
    assert!(
        err.contains("서브넷 밖") && err.contains("(오류 101)"),
        "{err}"
    );
}

/// pkexec 경로 (root): 설치된 도우미를 pkexec 로 띄운다. root 는 polkit 이 바로 허용한다.
#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn pkexec_path_as_root() {
    if !in_test_container() {
        return;
    }
    assert!(
        std::path::Path::new(HELPER_PATH).is_file(),
        "t4-step2.sh 가 도우미를 설치한다"
    );
    let idx = dummy("rwc7", &["192.0.2.1/24"]);
    let _d = Dummy("rwc7");
    let launch = Launch::Pkexec {
        pkexec: "/usr/bin/pkexec".into(),
        helper: HELPER_PATH.into(),
    };
    let mut session = Session::start(&launch).expect("pkexec");
    let add = Request::Add {
        dest: ip("198.51.100.0"),
        prefix: 24,
        gateway: Some(ip("192.0.2.254")),
        ifindex: idx,
        metric: 11,
        table: TABLE_MAIN,
    };
    session.call(&add).expect("add via pkexec");
    // 같은 실행에 두 번째 명령 (배치).
    let err = session.call(&add).unwrap_err();
    assert!(
        matches!(err, helper_client::HelperError::Errno { errno: 17, .. }),
        "{err:?}"
    );
    let all = main_routes();
    let r = find(&all, "198.51.100.0", 24);
    assert_eq!((r.len(), r[0].metric), (1, 11));
    session
        .call(&super::delete_request(r[0]))
        .expect("delete via pkexec");
    drop(session);
    assert!(find(&main_routes(), "198.51.100.0", 24).is_empty());
}

/// 커널 덤프 해석이 `ip -j route` 와 맞는지 (main 테이블 전체).
#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn dump_matches_iproute2() {
    if !in_test_container() {
        return;
    }
    let mut nl = Netlink::open().unwrap();
    let ours: Vec<KernelRoute> = nl
        .routes()
        .unwrap()
        .into_iter()
        .filter(|r| r.table == TABLE_MAIN)
        .collect();
    for family in ["-4", "-6"] {
        let json: serde_json::Value =
            serde_json::from_str(&ip_cmd(&format!("{family} -j route show table main"))).unwrap();
        let theirs = json.as_array().unwrap();
        let count = ours
            .iter()
            .filter(|r| r.dest.is_ipv4() == (family == "-4"))
            .count();
        assert_eq!(count, theirs.len(), "{family}: {theirs:?}");
        for t in theirs {
            let dst = t["dst"].as_str().unwrap();
            let (addr, prefix) = match dst {
                "default" => (if family == "-4" { "0.0.0.0" } else { "::" }, 0),
                d => match d.split_once('/') {
                    Some((a, p)) => (a, p.parse().unwrap()),
                    None => (d, if family == "-4" { 32 } else { 128 }),
                },
            };
            let metric = t["metric"].as_u64().unwrap_or(0) as u32;
            assert!(
                ours.iter().any(|r| r.dest == ip(addr)
                    && r.prefix_len == prefix
                    && r.metric == metric
                    && t["gateway"].as_str().map(ip) == r.gateway),
                "{t}"
            );
        }
    }
}
