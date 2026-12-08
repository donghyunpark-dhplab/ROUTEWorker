//! 화면의 영구 라우트 흐름(Linux NM)을 진짜 NetworkManager 와 도우미로 끝까지 해 보는 시험.
//! **시험 컨테이너 안의 root 에서만** 돈다 (`tools/linux-test/tests/t4-nm-rust.sh`).
//!
//! - `#[ignore]` 이고, `RW_NM_CONTAINER=1` + `/.dockerenv` + 호스트 이름 `routeworker-test` + root 일 때만 무언가 한다.
//!   아니면 SKIP 으로 통과한다.
//! - 화면이 작업 스레드에서 부르는 함수(`profiles_apply`, `profiles_delete`)와 화면이 들고 있는 모델
//!   (`load_persistent_state` → `persistent_groups`, `entry_matches`)을 그대로 쓴다.
//! - "지금만" 라우트는 도우미로 넣는다: `ROUTEWORKER_TEST_HELPER` (디버그 + root) 가 있어야 한다.
//! - 장치는 이 시험이 만드는 dummy `rwe2e` 와 그 NM 프로필뿐이고, 대상은 문서용 대역이다.

use std::process::Command;
use std::time::{Duration, Instant};

use super::*;

fn in_test_container() -> bool {
    let env = std::env::var("RW_NM_CONTAINER").as_deref() == Ok("1");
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

fn sh(cmd: &str) -> String {
    let out = Command::new("bash")
        .arg("-c")
        .arg(cmd)
        .output()
        .expect("bash");
    assert!(
        out.status.success(),
        "명령 실패: {cmd}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn sh_ok(cmd: &str) -> bool {
    Command::new("bash")
        .arg("-c")
        .arg(cmd)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(
            start.elapsed() < Duration::from_secs(40),
            "시간 초과: {what}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// 시험용 NM 관리 dummy 장치 (10.123.40.1/24, fd00:123:40::1/64). 지울 때 프로필과 장치를 함께 없앤다.
struct Dummy {
    name: &'static str,
}

impl Dummy {
    fn new() -> Self {
        let name = "rwe2e";
        let _ = sh_ok(&format!("nmcli con delete {name}; ip link del {name}"));
        sh(&format!("ip link add {name} type dummy"));
        sh(&format!(
            "nmcli con add type dummy ifname {name} con-name {name} ipv4.method manual \
             ipv4.addresses 10.123.40.1/24 ipv6.method manual ipv6.addresses fd00:123:40::1/64"
        ));
        sh(&format!("nmcli con up {name}"));
        wait_until("장치 활성화", || {
            sh_ok(&format!(
                "nmcli -t dev | grep -q '^{name}:dummy:connected:'"
            ))
        });
        Dummy { name }
    }

    fn ifindex(&self) -> u32 {
        std::fs::read_to_string(format!("/sys/class/net/{}/ifindex", self.name))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    /// 커널 라우트 (`ip -o route show dev`).
    fn kernel(&self, v6: bool) -> String {
        sh(&format!(
            "ip -o {} route show dev {}",
            if v6 { "-6" } else { "-4" },
            self.name
        ))
    }
}

impl Drop for Dummy {
    fn drop(&mut self) {
        let _ = sh_ok(&format!("nmcli con delete {0}; ip link del {0}", self.name));
    }
}

fn spec(dest: &str, prefix: u8, gw: Option<&str>, oif: u32, metric: u32) -> RouteSpec {
    RouteSpec {
        dest: dest.parse().unwrap(),
        prefix_len: prefix,
        gateway: gw.map(|g| g.parse().unwrap()),
        if_index: oif,
        metric,
    }
}

/// 화면이 새로 고칠 때 받는 것: NM 상태와 묶음, 커널 라우트.
fn view() -> (PersistentState, Vec<PersistentGroup>, Vec<Route>) {
    let state = platform::load_persistent_state().expect("NM 상태");
    let groups = platform::persistent_groups(&state);
    (state, groups, platform::list_routes().expect("라우트"))
}

fn group<'a>(groups: &'a [PersistentGroup], name: &str) -> Option<&'a PersistentGroup> {
    groups.iter().find(|g| g.name == name)
}

/// 이 항목으로 설치된 커널 라우트.
fn installed<'a>(routes: &'a [Route], e: &PersistentEntry) -> Option<&'a Route> {
    routes.iter().find(|r| platform::entry_matches(e, r))
}

fn find_route(routes: &[Route], s: &RouteSpec) -> Option<Route> {
    routes.iter().find(|r| r.key() == s.key()).cloned()
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn ui_persistent_flow_on_nm_device() {
    if !in_test_container() {
        return;
    }
    assert!(platform::caps().persistent, "NM 이 돌고 있어야 한다");
    assert_eq!(platform::caps().persistent_mode, PersistentMode::Profiles);
    assert!(platform::caps().background_writes);
    assert_eq!(
        platform::caps().edit_mode,
        EditMode::Helper,
        "ROUTEWORKER_TEST_HELPER 가 필요하다"
    );
    let d = Dummy::new();
    let oif = d.ifindex();

    // 폼 안내: NM 관리 장치 경고("지금만"), 저장 위치, Reapply 경고.
    let (state, _, _) = view();
    let v4 = spec("198.51.100.0", 24, Some("10.123.40.254"), oif, 33);
    assert!(
        platform::add_route_warning(&state, &v4)
            .unwrap()
            .contains("NetworkManager 가 관리하는 인터페이스")
    );
    let check = platform::persistent_add_check(&state, &v4);
    assert_eq!(check.blocked, None);
    let target = check.target.unwrap();
    assert!(
        target.contains("'rwe2e'") && target.contains("/etc/netplan/90-NM-"),
        "{target}"
    );
    assert_eq!(
        check.warnings.len(),
        1,
        "저장된 프로필이라 새 파일 경고는 없다"
    );
    assert!(check.warnings[0].contains("Reapply"));
    // NM 이 관리하지 않는 장치(eth0)는 막는다.
    let eth0: u32 = sh("cat /sys/class/net/eth0/ifindex")
        .trim()
        .parse()
        .unwrap();
    let blocked = platform::persistent_add_check(&state, &spec("198.51.100.0", 24, None, eth0, 1));
    assert!(blocked.blocked.unwrap().contains("관리하지 않는"));

    // "지금만" 라우트 (도우미) → 영구 추가의 Reapply 가 그것을 지운다 (폼의 경고 그대로).
    let foreign = spec("203.0.113.0", 24, None, oif, 5);
    assert_eq!(
        profiles_apply(None, None, &foreign, false).unwrap(),
        "라우트 203.0.113.0/24 추가됨"
    );
    assert!(d.kernel(false).contains("203.0.113.0/24"));

    // 영구 추가: 도우미 없이 NM 이 설치한다. 프로필과 커널 둘 다에 있다.
    assert_eq!(
        profiles_apply(None, None, &v4, true).unwrap(),
        "라우트 198.51.100.0/24 추가됨 (영구 라우트로 저장)"
    );
    let v6 = spec("2001:db8:40::", 64, None, oif, 7);
    assert_eq!(
        profiles_apply(None, None, &v6, true).unwrap(),
        "라우트 2001:db8:40::/64 추가됨 (영구 라우트로 저장)"
    );
    wait_until("커널에 영구 라우트", || {
        d.kernel(false)
            .contains("198.51.100.0/24 via 10.123.40.254")
            && d.kernel(true).contains("2001:db8:40::/64")
    });
    assert!(
        d.kernel(false).contains("proto static metric 33"),
        "{}",
        d.kernel(false)
    );
    assert!(
        !d.kernel(false).contains("203.0.113.0/24"),
        "Reapply 가 프로필에 없는 라우트를 지운다"
    );
    let (_, groups, routes) = view();
    let g = group(&groups, "rwe2e").expect("묶음");
    assert_eq!(g.devices, ["rwe2e"]);
    assert!(g.storage.ends_with("(netplan)"), "{}", g.storage);
    assert_eq!(g.entries.len(), 2);
    let e4 = g.entries.iter().find(|e| e.dest.is_ipv4()).unwrap().clone();
    let e6 = g.entries.iter().find(|e| e.dest.is_ipv6()).unwrap().clone();
    assert_eq!((e4.metric, e4.gateway.is_some()), (Some(33), true));
    assert_eq!((e6.metric, e6.gateway), (Some(7), None));
    let r4 = installed(&routes, &e4).expect("IPv4 커널 라우트").clone();
    let r6 = installed(&routes, &e6)
        .expect("IPv6 on-link 커널 라우트")
        .clone();
    assert_eq!(r4.metric, 33);
    assert!(r6.is_on_link());

    // 편집: 프로필 항목의 메트릭을 바꾼다 (같은 프로필에서 한 번에 교체).
    let v4b = spec("198.51.100.0", 24, Some("10.123.40.254"), oif, 34);
    assert_eq!(
        profiles_apply(Some(r4.clone()), Some(e4.clone()), &v4b, true).unwrap(),
        "라우트 198.51.100.0/24 변경됨 (영구 라우트로 저장)"
    );
    wait_until("메트릭 교체", || {
        let k = d.kernel(false);
        k.contains("metric 34") && !k.contains("metric 33")
    });

    // "지금만" 라우트를 하나 더 두고, 프로필 항목 둘과 함께 한 번에 지운다:
    // 도우미가 먼저 지우고, 프로필은 한 번 저장 + Reapply.
    let foreign2 = spec("192.0.2.0", 24, None, oif, 9);
    profiles_apply(None, None, &foreign2, false).unwrap();
    let (_, groups, routes) = view();
    let g = group(&groups, "rwe2e").unwrap();
    assert_eq!(g.entries.len(), 2);
    let items: Vec<(Route, Option<PersistentEntry>)> = [
        find_route(&routes, &foreign2).expect("지금만 라우트"),
        find_route(&routes, &v4b).expect("영구 IPv4"),
        r6.clone(),
    ]
    .into_iter()
    .map(|r| {
        let e = g
            .entries
            .iter()
            .find(|e| platform::entry_matches(e, &r))
            .cloned();
        (r, e)
    })
    .collect();
    assert!(items[0].1.is_none() && items[1].1.is_some() && items[2].1.is_some());
    assert_eq!(profiles_delete(&items).unwrap(), "라우트 3개 삭제됨");
    wait_until("커널 라우트 제거", || {
        let (k4, k6) = (d.kernel(false), d.kernel(true));
        !k4.contains("198.51.100.0/24")
            && !k4.contains("192.0.2.0/24")
            && !k6.contains("2001:db8:40::")
    });
    let (_, groups, _) = view();
    assert!(
        group(&groups, "rwe2e").is_none(),
        "라우트가 없는 프로필은 묶음에서 빠진다"
    );
    assert_eq!(
        sh("nmcli -g ipv4.routes,ipv6.routes con show rwe2e").trim(),
        ""
    );
    // 이미 지운 항목을 다시 지우면 찾지 못했다고 한다.
    let err = platform::persistent_remove(std::slice::from_ref(&e6)).unwrap_err();
    assert!(err.contains("찾지 못했습니다"), "{err}");
}
