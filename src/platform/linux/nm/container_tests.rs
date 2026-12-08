//! 진짜 NetworkManager 로 하는 통합 시험 (docs/LINUX.md 7절). **시험 컨테이너 안에서만** 돈다.
//!
//! - 모두 `#[ignore]` 이고, `RW_NM_CONTAINER=1` 이면서 `/.dockerenv` 가 있을 때만 무언가 한다.
//!   호스트에서 `cargo test -- --ignored` 를 해도 아무것도 바꾸지 않고 SKIP 으로 끝난다.
//! - 시험 대상은 시험마다 새로 만드는 `dummy`/`veth` 장치와 그 프로필이다. 끝나면 지운다.
//! - 실행: `tools/linux-test/tests/t4-nm-rust.sh` (root 시험 + 일반 사용자 거부/허용 시험).

use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use super::*;
use crate::model::RouteSpec;

fn in_test_container() -> bool {
    std::env::var("RW_NM_CONTAINER").as_deref() == Ok("1") && Path::new("/.dockerenv").exists()
}

fn is_root() -> bool {
    std::fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0)
}

/// 컨테이너 밖이면 SKIP. `root` 이면 root 로만, 아니면 일반 사용자로만 돈다.
macro_rules! guard {
    (root) => {
        if !in_test_container() || !is_root() {
            eprintln!("SKIP: 시험 컨테이너(RW_NM_CONTAINER=1, /.dockerenv) 안의 root 에서만 돈다");
            return;
        }
    };
    (user) => {
        if !in_test_container() || is_root() {
            eprintln!("SKIP: 시험 컨테이너 안의 일반 사용자에서만 돈다");
            return;
        }
    };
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

fn ifindex(name: &str) -> u32 {
    std::fs::read_to_string(format!("/sys/class/net/{name}/ifindex"))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// `proto static` 커널 라우트 (한 줄에 하나).
fn static_routes(dev: &str, v6: bool) -> String {
    sh(&format!(
        "ip -o {} route show table all dev {dev} proto static",
        if v6 { "-6" } else { "-4" }
    ))
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn profile(uuid: &str) -> NmProfile {
    snapshot()
        .unwrap()
        .profile_by_uuid(uuid)
        .cloned()
        .expect("프로필")
}

/// 시험용 dummy 장치 + NM 프로필. 지울 때 둘 다 없앤다.
struct Dummy {
    name: String,
    uuid: String,
}

impl Dummy {
    /// `n` 으로 대역을 고른다: 10.123.n.1/24, fd00:123:n::1/64.
    fn new(name: &str, n: u8, extra: &str) -> Self {
        let _ = sh_ok(&format!("nmcli con delete {name}; ip link del {name}"));
        sh(&format!("ip link add {name} type dummy"));
        sh(&format!(
            "nmcli con add type dummy ifname {name} con-name {name} ipv4.method manual \
             ipv4.addresses 10.123.{n}.1/24 ipv6.method manual ipv6.addresses fd00:123:{n}::1/64 {extra}"
        ));
        let uuid = sh(&format!("nmcli -g connection.uuid con show {name}"))
            .trim()
            .to_owned();
        sh(&format!("nmcli con up {uuid}"));
        let d = Dummy {
            name: name.to_owned(),
            uuid,
        };
        d.wait_activated();
        d
    }

    fn wait_activated(&self) {
        let dev = self.name.clone();
        wait_until("장치 활성화", || {
            sh_ok(&format!("nmcli -t dev | grep -q '^{dev}:dummy:connected:'"))
        });
    }

    fn ifindex(&self) -> u32 {
        ifindex(&self.name)
    }

    fn nmcli(&self, field: &str) -> String {
        sh(&format!("nmcli -g {field} con show {}", self.uuid))
            .trim()
            .to_owned()
    }
}

impl Drop for Dummy {
    fn drop(&mut self) {
        let _ = sh_ok(&format!(
            "nmcli con delete {}; ip link del {}",
            self.uuid, self.name
        ));
    }
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn nm_list_profiles_and_managed() {
    guard!(root);
    assert!(available());
    assert!(super::super::caps().persistent);
    let d = Dummy::new(
        "rwt1",
        21,
        "ipv4.routes '10.200.1.0/24 10.123.21.254 77' ipv6.routes 'fd00:211::/64 fd00:123:21::fe 9 table=100'",
    );

    let snap = snapshot().unwrap();
    let p = snap.profile_by_uuid(&d.uuid).expect("프로필");
    assert_eq!(p.id, "rwt1");
    assert_eq!(p.kind, "dummy");
    assert!(!p.unsaved);
    assert_eq!(p.flags, 0);
    assert_eq!(p.active_on, vec!["rwt1".to_owned()]);
    // Ubuntu 24.04 의 NM 은 netplan 으로 저장한다.
    let yaml = PathBuf::from(format!("/etc/netplan/90-NM-{}.yaml", d.uuid));
    assert_eq!(
        p.storage,
        ProfileStorage::Netplan {
            yaml: Some(yaml),
            generated: PathBuf::from(
                "/run/NetworkManager/system-connections/netplan-rwt1.nmconnection"
            ),
        },
        "Filename={}",
        p.filename
    );
    assert_eq!(
        p.routes,
        vec![
            NmRoute::new(ip("10.200.1.0"), 24, Some(ip("10.123.21.254")), Some(77)),
            NmRoute {
                table: Some(100),
                ..NmRoute::new(ip("fd00:211::"), 64, Some(ip("fd00:123:21::fe")), Some(9))
            },
        ]
    );

    // 장치: NM 이 관리하는 dummy, 시험 설정으로 unmanaged 인 eth0·lo, 모르는 번호.
    let dev = snap.device_by_ifindex(d.ifindex()).expect("장치");
    assert_eq!(dev.iface, "rwt1");
    assert_eq!(dev.state, DEVICE_STATE_ACTIVATED);
    assert_eq!(dev.active_profile.as_deref(), Some(p.path.as_str()));
    assert!(dev.available_profiles.contains(&p.path));
    assert_eq!(device_managed_by_nm(d.ifindex()), Some(true));
    assert_eq!(device_managed_by_nm(ifindex("eth0")), Some(false));
    assert_eq!(device_managed_by_nm(ifindex("lo")), Some(false));
    assert_eq!(device_managed_by_nm(999_999), None);

    // 공통 모델 목록: IPv4 + 게이트웨이 항목만.
    let list = super::super::persistent_list().unwrap();
    let entry = list
        .iter()
        .find(|r| r.value_name.starts_with(&format!("nm|{}|", d.uuid)))
        .expect("영구 목록");
    assert_eq!(entry.dest.to_string(), "10.200.1.0");
    assert_eq!(entry.mask.to_string(), "255.255.255.0");
    assert_eq!(entry.gateway.to_string(), "10.123.21.254");
    assert_eq!(entry.metric, 77);
    assert_eq!(
        list.iter()
            .filter(|r| r.value_name.contains(&d.uuid))
            .count(),
        1
    );
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn nm_add_replace_delete_ipv4_via_platform() {
    guard!(root);
    let d = Dummy::new(
        "rwt2",
        22,
        "ipv4.dns 10.123.22.53 ipv6.routes 'fd00:222::/64 fd00:123:22::fe 9 table=100'",
    );
    let before = [
        d.nmcli("ipv4.addresses"),
        d.nmcli("ipv6.addresses"),
        d.nmcli("ipv4.dns"),
        d.nmcli("ipv6.routes"),
    ];
    let mut spec = RouteSpec {
        dest: ip("10.201.0.0"),
        prefix_len: 16,
        gateway: Some(ip("10.123.22.254")),
        if_index: d.ifindex(),
        metric: 55,
    };
    super::super::persistent_add(&spec).unwrap();
    wait_until("커널에 정적 라우트", || {
        static_routes("rwt2", false).contains("10.201.0.0/16 via 10.123.22.254")
    });
    let k = static_routes("rwt2", false);
    assert!(k.contains("metric 55"), "{k}");
    // route-data 밖의 설정과, 손대지 않은 IPv6 라우트의 table 속성이 그대로다.
    let after = [
        d.nmcli("ipv4.addresses"),
        d.nmcli("ipv6.addresses"),
        d.nmcli("ipv4.dns"),
        d.nmcli("ipv6.routes"),
    ];
    assert_eq!(before, after);
    assert!(after[3].contains("table=100"), "{}", after[3]);
    assert!(static_routes("rwt2", true).contains("fd00:222::/64"));

    // 같은 대상/게이트웨이에 다시 넣으면 교체한다 (메트릭 55 → 56).
    spec.metric = 56;
    super::super::persistent_add(&spec).unwrap();
    wait_until("메트릭 교체", || {
        let k = static_routes("rwt2", false);
        k.contains("metric 56") && !k.contains("metric 55")
    });
    let routes = profile(&d.uuid).routes;
    assert_eq!(
        routes.iter().filter(|r| r.is_ipv4()).collect::<Vec<_>>(),
        vec![&NmRoute::new(
            ip("10.201.0.0"),
            16,
            Some(ip("10.123.22.254")),
            Some(56)
        )]
    );

    // 공통 모델로 지운다. Reapply 로 커널 라우트도 사라진다 (Windows 와 다른 점).
    let entry = super::super::persistent_list()
        .unwrap()
        .into_iter()
        .find(|r| r.value_name.contains(&d.uuid))
        .expect("영구 목록");
    super::super::persistent_delete(&entry).unwrap();
    wait_until("커널 라우트 제거", || {
        !static_routes("rwt2", false).contains("10.201.0.0/16")
    });
    let p = profile(&d.uuid);
    assert!(p.routes.iter().all(|r| !r.is_ipv4()));
    assert_eq!(p.routes.len(), 1, "IPv6 라우트는 남는다");
    assert_eq!(d.nmcli("ipv6.routes"), before[3]);
    // 이미 지운 항목을 다시 지우면 찾지 못했다고 한다.
    let err = super::super::persistent_delete(&entry).unwrap_err();
    assert!(err.contains("찾지 못했습니다"), "{err}");
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn nm_ipv6_and_onlink_routes() {
    guard!(root);
    let d = Dummy::new("rwt3", 23, "");
    let v6 = NmRoute::new(ip("fd00:201::"), 64, Some(ip("fd00:123:23::fe")), Some(66));
    let onlink = NmRoute::new(ip("10.203.0.0"), 16, None, Some(12));
    let v6_metric0 = NmRoute::new(ip("fd00:202::"), 64, None, Some(0));
    for r in [&v6, &onlink, &v6_metric0] {
        let out = add_route(d.ifindex(), r, false).unwrap();
        assert_eq!(out.reapplied, vec!["rwt3".to_owned()]);
        assert!(out.saved_to_disk && !out.created_file);
    }
    wait_until("IPv6 정적 라우트", || {
        static_routes("rwt3", true).contains("fd00:201::/64 via fd00:123:23::fe")
    });
    let k6 = static_routes("rwt3", true);
    let k4 = static_routes("rwt3", false);
    eprintln!("커널 IPv6:\n{k6}커널 IPv4:\n{k4}");
    assert!(k6.contains("metric 66"), "{k6}");
    assert!(k4.contains("10.203.0.0/16 scope link metric 12"), "{k4}");
    // IPv6 메트릭 0 은 커널에서 1024 로 저장된다 (docs/LINUX.md 4절). 프로필에는 0 으로 남는다.
    let line = k6
        .lines()
        .find(|l| l.starts_with("fd00:202::/64"))
        .expect("fd00:202::/64");
    assert!(line.contains("metric 1024"), "{line}");
    assert!(profile(&d.uuid).routes.contains(&v6_metric0));
    // 같은 항목을 또 넣으면 거부한다.
    assert!(
        add_route(d.ifindex(), &v6, false)
            .unwrap_err()
            .contains("이미")
    );

    for r in [&v6, &onlink, &v6_metric0] {
        delete_route(&d.uuid, r).unwrap();
    }
    wait_until("라우트 제거", || {
        static_routes("rwt3", true).is_empty() && static_routes("rwt3", false).is_empty()
    });
    assert!(profile(&d.uuid).routes.is_empty());
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn nm_unsaved_profile() {
    guard!(root);
    // 메모리 전용 프로필 (`nmcli con add … save no`): Unsaved, Flags=UNSAVED.
    let d = Dummy::new("rwt4", 24, "save no");
    let p = profile(&d.uuid);
    assert!(p.unsaved);
    assert_eq!(p.flags, FLAG_UNSAVED);
    assert_eq!(p.storage, ProfileStorage::Memory);
    let yaml = PathBuf::from(format!("/etc/netplan/90-NM-{}.yaml", d.uuid));
    assert!(!yaml.exists());

    let plan = snapshot().unwrap().plan_add(d.ifindex()).unwrap();
    assert!(plan.creates_file);
    // 예상 위치에는 netplan 경로가 들어 있다 (다른 netplan 흔적이 없으면 keyfile 위치와 함께 적힌다).
    eprintln!("저장 위치(예상): {}", plan.storage_after);
    assert!(
        plan.storage_after
            .contains(&format!("/etc/netplan/90-NM-{}.yaml", d.uuid)),
        "{}",
        plan.storage_after
    );

    let r = NmRoute::new(ip("10.204.0.0"), 16, Some(ip("10.123.24.254")), Some(44));
    let out = add_route(d.ifindex(), &r, false).unwrap();
    assert_eq!(
        out,
        EditOutcome {
            saved_to_disk: true,
            created_file: true,
            reapplied: vec!["rwt4".to_owned()]
        }
    );
    wait_until("커널 라우트", || {
        static_routes("rwt4", false).contains("10.204.0.0/16 via 10.123.24.254")
    });
    // 저장되어 디스크에 새 프로필(netplan YAML)이 생겼다. 장치는 그대로 활성.
    let p = profile(&d.uuid);
    assert!(!p.unsaved);
    assert_eq!(p.flags, 0);
    assert_eq!(
        p.storage,
        ProfileStorage::Netplan {
            yaml: Some(yaml.clone()),
            generated: PathBuf::from(
                "/run/NetworkManager/system-connections/netplan-rwt4.nmconnection"
            ),
        }
    );
    assert!(yaml.exists());
    d.wait_activated();
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn nm_unsaved_delete_stays_in_memory() {
    guard!(root);
    let d = Dummy::new(
        "rwt5",
        25,
        "save no ipv4.routes '10.205.0.0/16 10.123.25.254 45'",
    );
    wait_until("커널 라우트", || {
        static_routes("rwt5", false).contains("10.205.0.0/16")
    });
    let r = NmRoute::new(ip("10.205.0.0"), 16, Some(ip("10.123.25.254")), Some(45));
    let out = delete_route(&d.uuid, &r).unwrap();
    assert!(!out.saved_to_disk && !out.created_file);
    wait_until("커널 라우트 제거", || {
        !static_routes("rwt5", false).contains("10.205.0.0/16")
    });
    let p = profile(&d.uuid);
    assert!(p.unsaved, "지우기만 하면 파일을 만들지 않는다");
    assert!(p.routes.is_empty());
    assert!(!Path::new(&format!("/etc/netplan/90-NM-{}.yaml", d.uuid)).exists());
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn nm_external_connection_refused() {
    guard!(root);
    let name = "rwt6";
    let _ = sh_ok(&format!("ip link del {name}"));
    sh(&format!(
        "ip link add {name} type dummy && ip addr add 10.123.26.1/24 dev {name} && ip link set {name} up"
    ));
    wait_until("외부 연결", || {
        sh_ok(&format!(
            "nmcli -t dev | grep -q '^{name}:dummy:connected (externally):'"
        ))
    });
    let snap = snapshot().unwrap();
    let dev = snap.device_by_ifindex(ifindex(name)).expect("장치");
    let p = snap
        .profile_by_path(dev.active_profile.as_deref().unwrap())
        .unwrap()
        .clone();
    assert!(p.is_external() && p.unsaved, "flags={}", p.flags);
    assert_eq!(snap.managed(ifindex(name)), Some(true));
    assert!(
        snap.plan_add(ifindex(name))
            .unwrap_err()
            .contains("외부 연결")
    );

    let r = NmRoute::new(ip("10.206.0.0"), 16, Some(ip("10.123.26.254")), Some(1));
    let err = add_route(ifindex(name), &r, false).unwrap_err();
    assert!(err.contains("외부 연결"), "{err}");
    // 화면을 거치지 않고 바로 불러도 거부한다.
    let err = update_routes(&p.uuid, &[], std::slice::from_ref(&r), false).unwrap_err();
    assert!(err.contains("외부 연결"), "{err}");
    // 장치는 그대로다 (주소 유지, 외부 연결 유지).
    assert!(sh(&format!("ip -o -4 addr show dev {name}")).contains("10.123.26.1/24"));
    assert!(sh_ok(&format!(
        "nmcli -t dev | grep -q '^{name}:dummy:connected (externally):'"
    )));
    let _ = sh_ok(&format!("ip link del {name}"));
}

/// NM 이 자동으로 만든 "Wired connection N" (Flags = UNSAVED | NM_GENERATED, 소유자 데스크톱과 같은 경우).
/// 컨테이너에 dnsmasq 와 auto-default 설정이 있어야 한다 (t4-nm-rust.sh 가 준비). 없으면 SKIP.
#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn nm_generated_wired_connection() {
    guard!(root);
    if !sh_ok("command -v dnsmasq") || std::env::var("RW_NM_AUTODEFAULT").as_deref() != Ok("1") {
        eprintln!("SKIP: dnsmasq 또는 auto-default 설정이 없다");
        return;
    }
    let _ = sh_ok("ip link del rwgs; kill $(cat /run/rwg-dnsmasq.pid) 2>/dev/null");
    sh(
        "ip link add rwgs type veth peer name rwgc && nmcli dev set rwgs managed no \
        && ip addr add 10.123.27.1/24 dev rwgs && ip link set rwgs up && ip link set rwgc up",
    );
    sh(
        "dnsmasq --interface=rwgs --bind-interfaces --dhcp-range=10.123.27.50,10.123.27.99,255.255.255.0,1h \
        --port=0 --pid-file=/run/rwg-dnsmasq.pid --dhcp-leasefile=/run/rwg-dnsmasq.leases",
    );
    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = sh_ok(
                "kill $(cat /run/rwg-dnsmasq.pid); \
                 for c in $(nmcli -t -f UUID,DEVICE con show | awk -F: '$2==\"rwgc\"{print $1}'); do nmcli con delete $c; done; \
                 ip link del rwgs",
            );
        }
    }
    let _cleanup = Cleanup;
    wait_until("자동 유선 연결 활성화", || {
        sh_ok("nmcli -t dev | grep -q '^rwgc:ethernet:connected:'")
    });
    let snap = snapshot().unwrap();
    let plan = snap.plan_add(ifindex("rwgc")).unwrap();
    eprintln!(
        "자동 연결 '{}' flags={} filename={}",
        plan.profile.id, plan.profile.flags, plan.profile.filename
    );
    assert!(plan.profile.is_generated() && plan.profile.unsaved);
    assert!(plan.creates_file);

    let r = NmRoute::new(ip("10.207.0.0"), 16, Some(ip("10.123.27.1")), Some(33));
    let out = add_route(ifindex("rwgc"), &r, false).unwrap();
    assert!(out.created_file);
    wait_until("커널 라우트", || {
        static_routes("rwgc", false).contains("10.207.0.0/16 via 10.123.27.1")
    });
    let p = profile(&plan.profile.uuid);
    assert_eq!((p.unsaved, p.flags), (false, 0));
    assert!(
        matches!(p.storage, ProfileStorage::Netplan { yaml: Some(_), .. }),
        "{:?}",
        p.storage
    );
    // 장치는 끊기지 않고 DHCP 주소와 기본 라우트를 유지한다.
    assert!(sh_ok("nmcli -t dev | grep -q '^rwgc:ethernet:connected:'"));
    assert!(sh("ip -o -4 route show dev rwgc").contains("default via 10.123.27.1 proto dhcp"));
}

/// 일반 사용자(tester)로 돈다. `RW_NM_EXPECT=denied`: polkit 규칙 없음 → 권한 오류 문구.
/// `RW_NM_EXPECT=allowed`: 시험용 polkit 규칙으로 허용 → 저장·적용 성공.
/// 프로필 `rwdeny`(장치 rwdeny, 10.123.28.1/24)는 t4-nm-rust.sh 가 root 로 미리 만든다.
#[test]
#[ignore = "시험 컨테이너 전용 (t4-nm-rust.sh)"]
fn nm_nonroot_user() {
    guard!(user);
    let expect = std::env::var("RW_NM_EXPECT").unwrap_or_default();
    // 읽기는 권한 없이 된다.
    let snap = snapshot().unwrap();
    let plan = snap.plan_add(ifindex("rwdeny")).unwrap();
    let before = plan.profile.routes.clone();
    let spec = RouteSpec {
        dest: ip("10.208.0.0"),
        prefix_len: 16,
        gateway: Some(ip("10.123.28.254")),
        if_index: ifindex("rwdeny"),
        metric: 7,
    };
    let result = super::super::persistent_add(&spec);
    eprintln!("일반 사용자 결과: {result:?}");
    match expect.as_str() {
        "denied" => {
            let err = result.unwrap_err();
            assert!(
                err.starts_with("영구 라우트 저장 실패 · 권한이 없습니다"),
                "{err}"
            );
            assert_eq!(
                profile(&plan.profile.uuid).routes,
                before,
                "프로필이 바뀌면 안 된다"
            );
        }
        "allowed" => {
            result.unwrap();
            assert!(profile(&plan.profile.uuid).routes.contains(&NmRoute::new(
                spec.dest,
                16,
                spec.gateway,
                Some(7)
            )));
        }
        other => panic!("RW_NM_EXPECT 가 denied/allowed 가 아님: {other:?}"),
    }
}
