//! 도우미 바이너리(`routeworker-helper`)를 밖에서 돌려 보는 시험 (Linux, **시험 컨테이너 안에서 root 로만**).
//!
//! 모두 `#[ignore]` 이고, `ROUTEWORKER_CONTAINER_TESTS=1`, `/.dockerenv`, 호스트 이름 `routeworker-test`,
//! root 가 모두 맞을 때만 무엇이든 한다 (아니면 SKIP 으로 통과). 실행은 `tools/linux-test/tests/t4-step2.sh`.
//! 장치는 이 시험이 만드는 `rwi*` dummy 뿐이다.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::process::{Command, Stdio};

const HELPER: &str = env!("CARGO_BIN_EXE_routeworker-helper");
const INSTALLED: &str = "/usr/lib/routeworker/routeworker-helper";
const RULE_SRC: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tools/linux-test/fixtures/99-routeworker-test-allow.rules"
);
const RULE_DST: &str = "/etc/polkit-1/rules.d/99-routeworker-test-allow.rules";

fn in_test_container() -> bool {
    let env = std::env::var("ROUTEWORKER_CONTAINER_TESTS").is_ok_and(|v| v == "1");
    let docker = std::path::Path::new("/.dockerenv").exists();
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .is_ok_and(|h| h.trim() == "routeworker-test");
    let root = std::fs::read_to_string("/proc/self/status").is_ok_and(|s| {
        s.lines()
            .any(|l| l.starts_with("Uid:") && l.split_whitespace().nth(2) == Some("0"))
    });
    let ok = env && docker && host && root;
    if !ok {
        eprintln!("SKIP: 시험 컨테이너 밖 (env={env} docker={docker} host={host} root={root})");
    }
    ok
}

fn ip(args: &str) -> String {
    let out = Command::new("ip")
        .args(args.split_whitespace())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "ip {args}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// dummy 장치 (Drop 에서 지운다).
struct Dummy {
    name: &'static str,
    index: u32,
}

impl Dummy {
    fn new(name: &'static str, addrs: &[&str]) -> Self {
        let _ = Command::new("ip").args(["link", "del", name]).output();
        ip(&format!("link add {name} type dummy"));
        let _ = Command::new("nmcli")
            .args(["dev", "set", name, "managed", "no"])
            .output();
        for a in addrs {
            ip(&format!("addr add {a} dev {name}"));
        }
        ip(&format!("link set {name} up"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let index = std::fs::read_to_string(format!("/sys/class/net/{name}/ifindex"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        Self { name, index }
    }
}

impl Drop for Dummy {
    fn drop(&mut self) {
        let _ = Command::new("ip").args(["link", "del", self.name]).output();
    }
}

/// 명령을 띄우고 줄들을 보낸 뒤 (종료 코드, 응답 JSON 들).
fn run(mut cmd: Command, input: &[u8]) -> (Option<i32>, Vec<serde_json::Value>, String) {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let _ = stdin.write_all(input);
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    let replies = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("응답 {l:?}: {e}")))
        .collect();
    (
        out.status.code(),
        replies,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn lines(cmds: &[String]) -> Vec<u8> {
    let mut s = cmds.join("\n");
    s.push('\n');
    s.into_bytes()
}

fn errnos(replies: &[serde_json::Value]) -> Vec<i64> {
    replies
        .iter()
        .map(|r| r["errno"].as_i64().unwrap())
        .collect()
}

fn route_json(args: &str) -> Vec<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(&ip(&format!("-j {args}")))
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn add(dest: &str, prefix: u8, gw: &str, ifindex: u32, metric: u32) -> String {
    format!(
        r#"{{"op":"add","dest":"{dest}","prefix":{prefix},"gateway":{gw},"ifindex":{ifindex},"metric":{metric},"table":254}}"#
    )
}

fn replace(dest: &str, prefix: u8, gw: &str, ifindex: u32, metric: u32) -> String {
    add(dest, prefix, gw, ifindex, metric).replace(r#""op":"add""#, r#""op":"replace""#)
}

fn delete(dest: &str, prefix: u8, gw: &str, ifindex: u32, metric: u32) -> String {
    format!(
        r#"{{"op":"delete","dest":"{dest}","prefix":{prefix},"gateway":{gw},"ifindex":{ifindex},"metric":{metric},"table":254,"protocol":4,"tos":0}}"#
    )
}

#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn helper_direct_valid_and_invalid_commands() {
    if !in_test_container() {
        return;
    }
    let d = Dummy::new("rwi0", &["192.0.2.1/24", "2001:db8:a0::1/64 nodad"]);
    let i = d.index;
    let cmds = vec![
        /* 0 */ add("198.51.100.0", 24, r#""192.0.2.254""#, i, 100),
        /* 1 */ add("198.51.100.0", 24, r#""192.0.2.254""#, i, 100), // EEXIST
        /* 2 */ replace("198.51.100.0", 24, r#""192.0.2.253""#, i, 100),
        /* 3 */
        delete("198.51.100.0", 24, r#""192.0.2.254""#, i, 100), // 옛 게이트웨이: ESRCH
        /* 4 */
        delete("198.51.100.0", 24, r#""192.0.2.253""#, i, 999), // 메트릭 틀림: ESRCH
        /* 5 */ add("2001:db8:100::", 48, r#""2001:db8:a0::fe""#, i, 0),
        /* 6 */
        delete("2001:db8:100::", 48, r#""2001:db8:a0::fe""#, i, 0), // v6 메트릭 0: EINVAL
        /* 7 */ delete("2001:db8:100::", 48, r#""2001:db8:a0::fe""#, i, 1024),
        /* 8 */ add("203.0.113.0", 24, r#""10.255.0.1""#, i, 1), // ENETUNREACH
        /* 9 */ add("203.0.113.0", 24, "null", 999_999, 1), // ENODEV
        /* 10 */ replace("203.0.113.0", 24, "null", i, 1), // 바꿀 것 없음: ESRCH
        /* 11 */
        add("203.0.113.0", 24, "null", i, 1).replace("254", "100"), // 테이블: EINVAL
        /* 12 */ "not json".to_owned(),
        /* 13 */ r#"{"op":"flush"}"#.to_owned(),
        /* 14 */ add("203.0.113.0", 24, "null", i, 1).replace('}', r#","protocol":2}"#),
        /* 15 */ add("203.0.113.7", 24, "null", i, 1), // 호스트 비트
        /* 16 */ add("203.0.113.0", 24, r#""2001:db8::1""#, i, 1), // 패밀리
        /* 17 */ add("203.0.113.0", 24, "null", i, 1), // on-link 추가 OK
        /* 18 */ delete("203.0.113.0", 24, "null", i, 1),
        /* 19 */ delete("198.51.100.0", 24, r#""192.0.2.253""#, i, 100),
    ];
    let (code, replies, stderr) = run(Command::new(HELPER), &lines(&cmds));
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(replies.len(), cmds.len(), "명령마다 응답 한 줄");
    assert_eq!(
        errnos(&replies),
        vec![
            0, 17, 0, 3, 3, 0, 22, 0, 101, 19, 3, 22, 22, 22, 22, 22, 22, 0, 0, 0
        ]
    );
    for r in &replies {
        assert_eq!(r["ok"].as_bool().unwrap(), r["errno"] == 0);
    }
    // 커널: 시험 대역에 남은 것이 없다 (교체·삭제가 정확히 그 라우트에만).
    let left = route_json("route show dev rwi0 proto static");
    assert!(left.is_empty(), "{left:?}");
    let left6 = route_json("-6 route show dev rwi0 proto static");
    assert!(left6.is_empty(), "{left6:?}");

    // 교체는 같은 대상·메트릭이 둘이면 거부한다 (ENOTUNIQ), 커널은 그대로.
    ip("route add 198.51.101.0/24 via 192.0.2.254 dev rwi0 metric 8 proto static");
    ip("route append 198.51.101.0/24 via 192.0.2.253 dev rwi0 metric 8 proto static");
    let (_, replies, _) = run(
        Command::new(HELPER),
        &lines(&[replace("198.51.101.0", 24, r#""192.0.2.252""#, i, 8)]),
    );
    assert_eq!(errnos(&replies), vec![76]);
    assert_eq!(route_json("route show 198.51.101.0/24").len(), 2);

    // 줄이 너무 길면 거부하고 끝낸다. UTF-8 이 아니면 그 줄만 거부한다.
    let mut long = vec![b'{'; 5000];
    long.push(b'\n');
    let (code, replies, _) = run(Command::new(HELPER), &long);
    assert_eq!((code, errnos(&replies)), (Some(1), vec![22]));
    let (code, replies, _) = run(Command::new(HELPER), b"\xff\xfe\n{\"op\":\"flush\"}\n");
    assert_eq!((code, errnos(&replies)), (Some(0), vec![22, 22]));
    // 빈 입력: 응답 없이 끝난다.
    let (code, replies, _) = run(Command::new(HELPER), b"");
    assert_eq!((code, replies.len()), (Some(0), 0));
}

/// 도우미를 일반 사용자로 (pkexec 없이) 돌리면 커널이 EPERM 을 준다.
#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn helper_without_privilege_gets_eperm() {
    if !in_test_container() {
        return;
    }
    let d = Dummy::new("rwi1", &["192.0.2.1/24"]);
    let copy = "/tmp/rw-helper-eperm";
    std::fs::copy(HELPER, copy).unwrap();
    let mut cmd = Command::new("su");
    cmd.args(["tester", "-s", "/bin/sh", "-c", copy]);
    let (code, replies, stderr) = run(
        cmd,
        &lines(&[add("198.51.100.0", 24, r#""192.0.2.254""#, d.index, 1)]),
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(errnos(&replies), vec![1]);
    let _ = std::fs::remove_file(copy);
}

fn installed_is_current() {
    let built = std::fs::read(HELPER).unwrap();
    let installed = std::fs::read(INSTALLED).expect("t4-step2.sh 가 도우미를 설치한다");
    assert!(
        built == installed,
        "{INSTALLED} 가 방금 빌드한 도우미와 다르다"
    );
}

/// pkexec 로 띄운 도우미 (root): 여러 명령을 한 실행에 보낸다.
#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn pkexec_as_root() {
    if !in_test_container() {
        return;
    }
    installed_is_current();
    let d = Dummy::new("rwi2", &["192.0.2.1/24"]);
    let mut cmd = Command::new("/usr/bin/pkexec");
    cmd.arg(INSTALLED);
    let (code, replies, stderr) = run(
        cmd,
        &lines(&[
            add("198.51.100.0", 24, r#""192.0.2.254""#, d.index, 1),
            delete("198.51.100.0", 24, r#""192.0.2.254""#, d.index, 1),
        ]),
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(errnos(&replies), vec![0, 0]);
}

/// pkexec 로 띄운 도우미 (일반 사용자 tester). 인증 에이전트가 없으므로 규칙 없이는 거부(127),
/// 시험용 YES 규칙(인증 성공 흉내)이 있으면 도우미가 root 로 돌아 라우트를 바꾼다.
#[test]
#[ignore = "시험 컨테이너 전용 (t4-step2.sh)"]
fn pkexec_as_tester() {
    if !in_test_container() {
        return;
    }
    installed_is_current();
    let d = Dummy::new("rwi3", &["192.0.2.1/24"]);
    let tester = |input: &[String]| {
        let mut cmd = Command::new("su");
        cmd.args([
            "tester",
            "-s",
            "/bin/sh",
            "-c",
            &format!("/usr/bin/pkexec {INSTALLED}"),
        ]);
        run(cmd, &lines(input))
    };
    struct RemoveRule;
    impl Drop for RemoveRule {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(RULE_DST);
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
    }
    let _ = std::fs::remove_file(RULE_DST);
    std::thread::sleep(std::time::Duration::from_millis(1500));

    let cmds = [add("198.51.100.0", 24, r#""192.0.2.254""#, d.index, 2)];
    let (code, replies, stderr) = tester(&cmds);
    assert_eq!(
        (code, replies.len()),
        (Some(127), 0),
        "규칙 없이 거부: {stderr}"
    );
    assert!(route_json("route show 198.51.100.0/24").is_empty());

    std::fs::copy(RULE_SRC, RULE_DST).unwrap();
    let _remove = RemoveRule;
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let (code, replies, stderr) = tester(&[
        cmds[0].clone(),
        add("198.51.100.0", 24, r#""192.0.2.254""#, d.index, 2),
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(errnos(&replies), vec![0, 17]);
    let r = route_json("route show 198.51.100.0/24");
    assert_eq!(r.len(), 1);
    assert_eq!(r[0]["protocol"], "static");
    let (_, replies, _) = tester(&[delete("198.51.100.0", 24, r#""192.0.2.254""#, d.index, 2)]);
    assert_eq!(errnos(&replies), vec![0]);
    assert!(route_json("route show 198.51.100.0/24").is_empty());
}
