//! RouteWorker 권한 도우미 (Linux 전용, docs/LINUX.md 5절).
//!
//! 화면이 `pkexec /usr/lib/routeworker/routeworker-helper` 로 띄운다. 표준 입력에서 한 줄에 JSON 명령 하나를
//! 읽고, 명령마다 한 줄 JSON 응답을 표준 출력에 쓴다. 표준 입력이 닫히면 끝난다.
//!
//! 이 프로그램은 root 로 돈다. 그래서 일부러 작게 둔다:
//! - 받는 것은 main 테이블 unicast 라우트의 추가·교체·삭제뿐이다 (`proto.rs` 의 `validate`).
//! - 셸을 부르지 않고, 파일 경로를 받지 않고, 환경 변수와 명령줄 인자를 읽지 않는다.
//! - 커널과는 rtnetlink 소켓 하나로만 이야기한다 (`netlink.rs`).
//! - 줄 길이와 명령 수에 한도가 있다.

// 화면과 같은 코드를 쓴다 (형식이 어긋나지 않게). 도우미가 쓰지 않는 링크·주소 덤프 등은 그대로 둔다.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
#[path = "../platform/linux/netlink.rs"]
mod netlink;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
#[path = "../platform/linux/proto.rs"]
mod proto;

#[cfg(target_os = "linux")]
mod helper {
    use std::io::{self, BufRead, Read, Write};

    use super::netlink::{ChangeOp, Netlink};
    use super::proto::{self, MAX_COMMANDS, MAX_LINE, Response};

    fn execute(nl: &mut Netlink, line: &str) -> Response {
        let command = match proto::parse_line(line) {
            Ok(c) => c,
            Err((errno, message)) => return Response::error(errno, message),
        };
        // 교체·삭제는 지금 커널 상태와 다시 맞춰 본다 (정확히 그 라우트일 때만).
        if command.op != ChangeOp::Add {
            let routes = match nl.routes() {
                Ok(r) => r,
                Err(e) => return io_error(&e),
            };
            let check = if command.op == ChangeOp::Replace {
                proto::check_replace_target(&routes, &command.change)
            } else {
                proto::check_delete_target(&routes, &command.change)
            };
            if let Err((errno, message)) = check {
                return Response::error(errno, message);
            }
        }
        match nl.change(command.op, &command.change) {
            Ok(()) => Response::ok(),
            Err(e) => io_error(&e),
        }
    }

    fn io_error(e: &io::Error) -> Response {
        Response::error(e.raw_os_error().unwrap_or(proto::EINVAL), e.to_string())
    }

    fn reply(out: &mut impl Write, response: &Response) -> io::Result<()> {
        let line = serde_json::to_string(response).map_err(io::Error::other)?;
        writeln!(out, "{line}")?;
        out.flush()
    }

    pub fn main() -> std::process::ExitCode {
        let stdin = io::stdin();
        let mut input = stdin.lock();
        let stdout = io::stdout();
        let mut out = stdout.lock();

        // 소켓을 열지 못하면 명령마다 그 오류로 답한다 (응답은 언제나 명령 하나에 한 줄).
        let mut nl = Netlink::open().map_err(|e| io_error(&e));

        let mut buf = Vec::with_capacity(MAX_LINE + 1);
        for _ in 0..MAX_COMMANDS {
            buf.clear();
            // 한도 + 1 바이트까지만 읽는다. 줄바꿈 없이 한도를 넘으면 동기를 잃으므로 끝낸다.
            let n = match input
                .by_ref()
                .take(MAX_LINE as u64 + 1)
                .read_until(b'\n', &mut buf)
            {
                Ok(n) => n,
                Err(_) => return std::process::ExitCode::FAILURE,
            };
            if n == 0 {
                return std::process::ExitCode::SUCCESS;
            }
            if buf.last() == Some(&b'\n') {
                buf.pop();
            } else if buf.len() > MAX_LINE {
                let _ = reply(&mut out, &Response::error(proto::EINVAL, "line too long"));
                return std::process::ExitCode::FAILURE;
            }
            let response = match (std::str::from_utf8(&buf), nl.as_mut()) {
                (Err(_), _) => Response::error(proto::EINVAL, "line is not UTF-8"),
                (Ok(_), Err(open_error)) => open_error.clone(),
                (Ok(line), Ok(nl)) => execute(nl, line.trim_end_matches('\r')),
            };
            if reply(&mut out, &response).is_err() {
                return std::process::ExitCode::FAILURE;
            }
        }
        let _ = reply(
            &mut out,
            &Response::error(proto::EINVAL, "too many commands"),
        );
        std::process::ExitCode::FAILURE
    }
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    helper::main()
}

/// Windows 에서는 쓰지 않는다 (빌드만 된다).
#[cfg(not(target_os = "linux"))]
fn main() {}
