//! 도우미 실행과 대화 (docs/LINUX.md 5절): `pkexec /usr/lib/routeworker/routeworker-helper` 를 자식으로 띄우고
//! 표준 입출력으로 한 줄 JSON 을 주고받는다.
//!
//! 여러 명령(다중 삭제, 편집의 "추가 → 삭제")은 [`batch`] 안에서 부르면 도우미 한 번 실행에 차례로 보낸다.
//! 그러면 polkit 인증도 한 번이다. 배치 밖의 명령은 명령마다 도우미를 띄운다.
//!
//! # 시험용 덮어쓰기 (일반 사용에서는 무시된다)
//!
//! - `ROUTEWORKER_TEST_HELPER=<도우미 경로>`: pkexec 없이 그 파일을 직접 실행한다.
//!   **디버그 빌드이면서 root 로 실행할 때만** 받는다 (컨테이너 시험용, `tools/linux-test/README.md`).
//!   릴리스 빌드와 일반 사용자 실행에서는 읽지도 않는다.
//!
//! # AppImage 판은 언제나 보기 전용 (docs/LINUX.md 1·9절)
//!
//! AppImage 로 실행하면 이 PC 에 .deb 의 도우미가 설치되어 있어도 쓰지 않는다 (판이 다르면 도우미 명령 형식이
//! 어긋날 수 있다). AppImage 실행은 두 가지로 알아본다 (하나라도 맞으면 AppImage):
//!
//! - AppImage 런타임이 넣는 `APPIMAGE` 환경 변수 (FUSE 로 연 경우와 `--appimage-extract-and-run`·
//!   `APPIMAGE_EXTRACT_AND_RUN=1` 모두 넣는다).
//! - 실행 파일이 AppDir 모양(`<폴더>/usr/bin/routeworker` 옆에 `<폴더>/AppRun`)인 곳에 있음.
//!   `--appimage-extract` 로 푼 `squashfs-root/` 를 직접 실행해 환경 변수가 없는 경우를 막는다.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::OnceLock;

use super::proto::{self, Request, Response};
use crate::i18n::{t, tf};
use crate::platform::Error;

/// .deb 가 도우미를 설치하는 고정 경로 (polkit 정책의 `exec.path` 와 같아야 한다).
pub const HELPER_PATH: &str = "/usr/lib/routeworker/routeworker-helper";
/// pkexec 를 찾는 고정 경로 (`PATH` 에 기대지 않는다).
const PKEXEC_PATHS: [&str; 2] = ["/usr/bin/pkexec", "/bin/pkexec"];
/// 시험용 덮어쓰기 (모듈 설명 참조).
pub const TEST_HELPER_ENV: &str = "ROUTEWORKER_TEST_HELPER";

/// 도우미를 띄우는 방법.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// `pkexec <HELPER_PATH>` (일반 사용).
    Pkexec { pkexec: PathBuf, helper: PathBuf },
    /// 도우미를 직접 실행 (시험용 덮어쓰기, root 일 때만).
    Direct(PathBuf),
}

fn is_file(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file())
}

fn is_root() -> bool {
    // SAFETY: geteuid 는 실패하지 않고 부작용이 없다.
    unsafe { libc::geteuid() == 0 }
}

/// 시험용 덮어쓰기. 디버그 빌드 + root + 변수가 있고 파일이 있을 때만.
fn test_override() -> Option<PathBuf> {
    if !cfg!(debug_assertions) || !is_root() {
        return None;
    }
    let path = PathBuf::from(std::env::var_os(TEST_HELPER_ENV)?);
    is_file(&path).then_some(path)
}

/// AppImage 런타임이 넣는 환경 변수 (AppImage 파일의 경로).
const APPIMAGE_ENV: &str = "APPIMAGE";

/// AppImage 판 판정 (모듈 설명 참조). `exe` 는 지금 실행 파일의 실제 경로.
fn appimage_run(appimage_env: Option<&OsStr>, exe: Option<&Path>) -> bool {
    if appimage_env.is_some_and(|v| !v.is_empty()) {
        return true;
    }
    exe.and_then(appdir_of)
        .is_some_and(|dir| is_file(&dir.join("AppRun")))
}

/// `<폴더>/usr/bin/<실행 파일>` 이면 `<폴더>` (AppDir 후보). `/usr/bin/routeworker`(.deb) 는 `/` 가 나온다.
fn appdir_of(exe: &Path) -> Option<&Path> {
    let bin = exe.parent()?;
    let usr = bin.parent()?;
    (bin.file_name()? == "bin" && usr.file_name()? == "usr").then_some(usr.parent()?)
}

/// AppImage 로 실행 중인지 (처음 한 번 보고 기억한다).
pub fn is_appimage() -> bool {
    static APPIMAGE: OnceLock<bool> = OnceLock::new();
    *APPIMAGE.get_or_init(|| {
        let env = std::env::var_os(APPIMAGE_ENV);
        let exe = std::env::current_exe().ok();
        appimage_run(env.as_deref(), exe.as_deref())
    })
}

/// 쓸 수 있는 도우미. `None` 이면 보기 전용이다 (AppImage, 또는 도우미·pkexec 가 없음).
pub fn launch() -> Option<Launch> {
    if is_appimage() {
        return None;
    }
    if let Some(path) = test_override() {
        return Some(Launch::Direct(path));
    }
    let helper = PathBuf::from(HELPER_PATH);
    let pkexec = PKEXEC_PATHS
        .iter()
        .map(PathBuf::from)
        .find(|p| is_file(p))?;
    is_file(&helper).then_some(Launch::Pkexec { pkexec, helper })
}

/// 도우미 쪽 실패: 커널·도우미가 준 errno 와 문구, 또는 도우미를 띄우지 못함.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperError {
    /// 도우미가 명령을 거부하거나 커널이 실패를 돌려줌.
    Errno { errno: i32, message: String },
    /// 도우미를 띄우지 못했거나 응답 없이 끝남 (인증 거부·도우미 없음 등). 화면에 그대로 보일 문구.
    Launch(String),
    /// 사용자가 인증 창을 닫았다 (pkexec 종료 코드 126). 오류가 아니라 사용자가 한 일이다.
    Canceled,
}

/// 도우미 한 번 실행.
pub struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    /// 응답 없이 끝난 뒤의 오류 (다시 보내지 않는다).
    dead: Option<HelperError>,
}

impl Session {
    pub fn start(launch: &Launch) -> Result<Self, HelperError> {
        let mut command = match launch {
            Launch::Pkexec { pkexec, helper } => {
                let mut c = Command::new(pkexec);
                c.arg(helper);
                c
            }
            Launch::Direct(helper) => Command::new(helper),
        };
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                HelperError::Launch(tf("helper.launch_failed", &[("error", &e.to_string())]))
            })?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().map(BufReader::new);
        match stdout {
            Some(stdout) => Ok(Self {
                child,
                stdin,
                stdout,
                dead: None,
            }),
            None => Err(HelperError::Launch(t("helper.stdout_failed").to_owned())),
        }
    }

    /// 명령 하나를 보내고 응답 한 줄을 받는다.
    pub fn call(&mut self, request: &Request) -> Result<(), HelperError> {
        if let Some(reason) = &self.dead {
            return Err(reason.clone());
        }
        let line = serde_json::to_string(request).map_err(|e| {
            HelperError::Launch(tf("helper.request_failed", &[("error", &e.to_string())]))
        })?;
        let sent = match self.stdin.as_mut() {
            Some(stdin) => writeln!(stdin, "{line}")
                .and_then(|()| stdin.flush())
                .is_ok(),
            None => false,
        };
        let mut reply = String::new();
        let read = if sent {
            self.stdout.read_line(&mut reply).unwrap_or(0)
        } else {
            0
        };
        if read == 0 {
            // 응답 없이 끝났다: pkexec 가 인증을 받지 못했거나 도우미가 죽었다.
            let reason = self.exit_reason();
            self.dead = Some(reason.clone());
            return Err(reason);
        }
        let response: Response = serde_json::from_str(reply.trim_end()).map_err(|e| {
            HelperError::Launch(tf(
                "helper.reply_parse_failed",
                &[("error", &e.to_string())],
            ))
        })?;
        if response.ok {
            Ok(())
        } else {
            Err(HelperError::Errno {
                errno: response.errno,
                message: response.message,
            })
        }
    }

    /// 표준 입력을 닫고 끝날 때까지 기다린 뒤, 끝난 이유를 오류로 만든다.
    fn exit_reason(&mut self) -> HelperError {
        self.stdin = None;
        let status = self.child.wait();
        let mut stderr = String::new();
        if let Some(mut err) = self.child.stderr.take() {
            let _ = err.by_ref().take(4096).read_to_string(&mut stderr);
        }
        let detail = stderr.trim();
        let detail = if detail.is_empty() {
            String::new()
        } else {
            format!(" ({detail})")
        };
        match status.ok().and_then(|s| s.code()) {
            // pkexec(1): 126 = 인증 창을 닫음, 127 = 인증 실패·권한 없음·에이전트 없음.
            Some(126) => HelperError::Canceled,
            Some(127) => HelperError::Launch(tf("helper.auth_failed", &[("detail", &detail)])),
            Some(code) => HelperError::Launch(tf(
                "helper.exited_code",
                &[("code", &code.to_string()), ("detail", &detail)],
            )),
            None => HelperError::Launch(tf("helper.exited", &[("detail", &detail)])),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // 표준 입력을 닫으면 도우미는 끝난다.
        self.stdin = None;
        let _ = self.child.wait();
    }
}

/// [`batch`] 안에서 쓰는 세션 (처음 명령 때 띄운다). 띄우기에 실패하면 그 오류를 기억해 다시 띄우지 않는다
/// (인증 창이 여러 번 뜨지 않게).
enum BatchState {
    NotStarted,
    Running(Session),
    Failed(HelperError),
}

thread_local! {
    static BATCH: RefCell<Option<BatchState>> = const { RefCell::new(None) };
}

/// `f` 안의 도우미 명령을 도우미 한 번 실행으로 보낸다 (안에서 다시 부르면 바깥 배치를 그대로 쓴다).
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    let outer = BATCH.with(|b| {
        let mut b = b.borrow_mut();
        if b.is_some() {
            true
        } else {
            *b = Some(BatchState::NotStarted);
            false
        }
    });
    if outer {
        return f();
    }
    // 끝날 때(패닉 포함) 세션을 닫는다.
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            let state = BATCH.with(|b| b.borrow_mut().take());
            drop(state);
        }
    }
    let _reset = Reset;
    f()
}

/// 명령 하나를 보낸다 (배치 안이면 배치의 세션, 밖이면 한 번 띄우고 닫는다).
pub fn call(request: &Request) -> Result<(), HelperError> {
    let in_batch = BATCH.with(|b| b.borrow().is_some());
    if !in_batch {
        let launch = launch().ok_or_else(not_installed)?;
        return Session::start(&launch)?.call(request);
    }
    BATCH.with(|b| {
        let mut b = b.borrow_mut();
        let state = b.as_mut().expect("batch state is set inside batch()");
        if matches!(state, BatchState::NotStarted) {
            *state = match launch()
                .ok_or_else(not_installed)
                .and_then(|l| Session::start(&l))
            {
                Ok(s) => BatchState::Running(s),
                Err(e) => BatchState::Failed(e),
            };
        }
        match state {
            BatchState::Running(session) => session.call(request),
            BatchState::Failed(e) => Err(e.clone()),
            BatchState::NotStarted => unreachable!(),
        }
    })
}

fn not_installed() -> HelperError {
    if is_appimage() {
        return HelperError::Launch(t("helper.appimage").to_owned());
    }
    HelperError::Launch(tf("helper.not_installed", &[("path", HELPER_PATH)]))
}

/// errno → 화면 문구 (docs/LINUX.md 4절의 실측 넷은 따로 안내한다). 도우미가 보낸 영어 원문은 여기에 넣지
/// 않는다(화면은 툴팁에만 보인다, [`error_text`]). 모르는 errno 는 뭉뚱그린 문구다.
pub fn errno_hint(errno: i32) -> String {
    let key = match errno {
        17 => "helper.errno_exists",
        3 => "helper.errno_not_found",
        101 => "helper.errno_unreachable",
        1 => "helper.errno_perm",
        2 => "helper.errno_noent",
        19 => "helper.errno_nodev",
        proto::ENOTUNIQ => "helper.errno_notuniq",
        proto::EINVAL => "helper.errno_inval",
        _ => "helper.errno_other",
    };
    t(key).to_owned()
}

/// 도우미 오류 → "{작업} 실패 · {안내} (오류 N)" (Windows 판 문구 모양과 같다). `op` 는 작업 이름의 사전 키.
/// errno 오류는 도우미의 영어 원문을 툴팁용 원문으로 단다.
/// 인증 취소는 실패가 아니므로 접두어 없이 `error.auth_canceled` 만, 인증 취소 종류로 돌려준다.
pub fn error_text(op: &str, error: &HelperError) -> Error {
    match error {
        HelperError::Errno { errno, message } => Error::failed(tf(
            "error.op_failed_code",
            &[
                ("op", t(op)),
                ("reason", &errno_hint(*errno)),
                ("code", &errno.to_string()),
            ],
        ))
        .with_detail(message.as_str()),
        HelperError::Launch(reason) => {
            Error::failed(tf("error.op_failed", &[("op", t(op)), ("reason", reason)]))
        }
        HelperError::Canceled => Error::canceled(t("error.auth_canceled")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_texts() {
        let e = |errno| HelperError::Errno {
            errno,
            message: "x".to_owned(),
        };
        assert_eq!(
            error_text("op.add_route", &e(17)),
            "라우트 추가 실패 · 같은 목적지·메트릭의 라우트가 이미 있습니다 (오류 17)"
        );
        assert!(error_text("op.delete_route", &e(3)).contains("찾을 수 없습니다"));
        assert!(error_text("op.add_route", &e(101)).contains("서브넷 밖"));
        assert!(error_text("op.add_route", &e(1)).contains("권한이 없습니다"));
        // 도우미의 영어 원문은 문구에 넣지 않고 툴팁용 원문으로만 둔다.
        let inval = error_text("op.add_route", &e(22));
        assert!(
            inval.contains("매개 변수") && !inval.contains("x)"),
            "{inval}"
        );
        assert_eq!(inval.detail(), Some("x"));
        assert!(error_text("op.add_route", &e(999)).contains("편집 도우미"));
        // 인증 취소: "실패" 접두어도 pkexec 원문도 없이 안내 문구만 (추가·삭제·변경 모두 같다), 종류로 가린다.
        for op in ["op.add_route", "op.delete_route", "op.change_route"] {
            let canceled = error_text(op, &HelperError::Canceled);
            assert_eq!(canceled, "인증을 취소해 라우트를 바꾸지 않았습니다");
            assert!(canceled.is_auth_canceled());
        }
        // 권한 없음(127)·그 밖의 오류는 그대로 실패로 보인다.
        let denied = error_text(
            "op.add_route",
            &HelperError::Launch("권한을 얻지 못했습니다".to_owned()),
        );
        assert_eq!(denied, "라우트 추가 실패 · 권한을 얻지 못했습니다");
        assert!(!denied.is_auth_canceled());
        // 영어 화면에서도 종류는 같다 (문구의 글자로 가리지 않는다).
        let _en = crate::i18n::test_lang(crate::i18n::Lang::En);
        let canceled = error_text("op.add_route", &HelperError::Canceled);
        assert_eq!(
            canceled,
            "Authentication was canceled, so no route was changed"
        );
        assert!(canceled.is_auth_canceled());
        assert_eq!(
            error_text("op.add_route", &e(17)),
            "Could not add the route · A route with the same destination and metric already exists (error 17)"
        );
    }

    /// pkexec 종료 코드 126 은 취소, 127 은 권한 없음으로 구분한다 (가짜 pkexec 대신 종료 코드만 내는 스크립트).
    ///
    /// 방금 쓴 스크립트를 직접 exec 하면 안 된다: 다른 시험 스레드가 그 사이 fork 하면 자식이 아직 열려 있는
    /// 쓰기 fd 를 물려받아, exec 가 ETXTBSY("Text file busy")로 가끔 실패한다. 그래서 스크립트는 실행 파일로
    /// 만들지 않고 `/bin/sh <스크립트>` 로 돌린다 (가짜 pkexec 자리에 sh). 종료 코드 해석은 실행 방식과 무관하다.
    #[test]
    fn pkexec_exit_codes() {
        let dir = std::env::temp_dir().join(format!("rw-pkexec-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let run = |code: i32| {
            let script = dir.join(format!("exit{code}.sh"));
            std::fs::write(
                &script,
                format!(
                    "#!/bin/sh\necho 'Error executing command as another user: x' >&2\nexit {code}\n"
                ),
            )
            .unwrap();
            let launch = Launch::Pkexec {
                pkexec: PathBuf::from("/bin/sh"),
                helper: script,
            };
            let mut s = Session::start(&launch).expect("start");
            let req = Request::Add {
                dest: "198.51.100.0".parse().unwrap(),
                prefix: 24,
                gateway: None,
                ifindex: 1,
                metric: 1,
                table: 254,
            };
            let first = s.call(&req).unwrap_err();
            // 두 번째 명령도 같은 오류 (배치 안에서 인증 창이 다시 뜨지 않는다).
            assert_eq!(s.call(&req).unwrap_err(), first);
            first
        };
        assert_eq!(run(126), HelperError::Canceled);
        let denied = run(127);
        assert!(
            matches!(&denied, HelperError::Launch(m) if m.contains("권한을 얻지 못했습니다")),
            "{denied:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// AppImage 판정: 런타임의 `APPIMAGE` 변수, 또는 AppDir 모양(옆에 `AppRun`)이면 보기 전용.
    #[test]
    fn appimage_detection() {
        let tmp = std::env::temp_dir().join(format!("rw-appimage-test-{}", std::process::id()));
        let bin = tmp.join("usr/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("routeworker");
        std::fs::write(&exe, b"").unwrap();

        // 환경 변수: 값이 있으면 AppImage, 비어 있으면 무시.
        assert!(appimage_run(
            Some(OsStr::new("/home/u/RouteWorker.AppImage")), // check-public: allow (test path)
            None
        ));
        assert!(!appimage_run(Some(OsStr::new("")), None));
        // .deb 설치 경로·개발 빌드는 AppImage 가 아니다.
        assert!(!appimage_run(None, Some(Path::new("/usr/bin/routeworker"))));
        assert!(!appimage_run(
            None,
            Some(Path::new("/src/target/debug/routeworker"))
        ));
        assert!(!appimage_run(None, None));
        // AppDir 모양이라도 AppRun 이 없으면 아니다.
        assert_eq!(appdir_of(&exe), Some(tmp.as_path()));
        assert!(!appimage_run(None, Some(&exe)));
        // 푼 AppImage(squashfs-root)를 직접 실행: 환경 변수 없이도 AppImage.
        std::fs::write(tmp.join("AppRun"), b"#!/bin/sh\n").unwrap();
        assert!(appimage_run(None, Some(&exe)));

        std::fs::remove_dir_all(&tmp).unwrap();
    }

    /// 시험용 덮어쓰기는 root 가 아니면 읽지 않는다 (호스트의 일반 사용자 `cargo test` 에서 확인된다).
    #[test]
    fn test_override_needs_root() {
        if !is_root() {
            assert_eq!(test_override(), None);
        }
    }

    /// 도우미가 아닌 것을 띄우면 응답 없이 끝난 이유를 돌려주고, 배치는 다시 띄우지 않는다.
    #[test]
    fn session_reports_exit_without_reply() {
        let launch = Launch::Direct(PathBuf::from("/bin/true"));
        let mut s = Session::start(&launch).expect("start /bin/true");
        let req = Request::Add {
            dest: "198.51.100.0".parse().unwrap(),
            prefix: 24,
            gateway: None,
            ifindex: 1,
            metric: 1,
            table: 254,
        };
        let err = s.call(&req).unwrap_err();
        assert!(
            matches!(&err, HelperError::Launch(m) if m.contains("응답 없이")),
            "{err:?}"
        );
        // 두 번째 명령도 같은 오류 (다시 띄우지 않음).
        assert_eq!(s.call(&req).unwrap_err(), err);
    }
}
