//! Windows 전용 (`platform/windows/**`): IP Helper·UAC 오류와 별칭이 없는 인터페이스 이름.
//!
//! 오류 틀(`error.op_failed_code`)의 이유로 들어가 상태 표시줄에 보이므로 끝 마침표가 없다(STS-1).
//! 여기 없는 오류 코드는 OS 문구(`Error::message()`)가 OS 언어로 나온다.

use super::Area;

pub const AREA: Area = Area {
    name: "windows",
    prefixes: &["windows."],
    ko: KO,
    en: EN,
};

const KO: &[(&str, &str)] = &[
    (
        "windows.relaunch_failed",
        "관리자로 다시 시작하지 못했습니다 (UAC 취소 또는 거부)",
    ),
    (
        "windows.profiles_unsupported",
        "Windows 판은 레지스트리 영구 라우트만 씁니다",
    ),
    ("windows.interface_fallback_name", "인터페이스 {index}"),
    ("windows.err_access_denied", "관리자 권한이 필요합니다"),
    ("windows.err_exists", "같은 라우트가 이미 존재합니다"),
    (
        "windows.err_not_found",
        "해당 라우트(또는 인터페이스)를 찾을 수 없습니다",
    ),
    (
        "windows.err_invalid",
        "매개 변수가 올바르지 않습니다. 목적지/게이트웨이/인터페이스 조합을 확인하세요",
    ),
];

const EN: &[(&str, &str)] = &[
    (
        "windows.relaunch_failed",
        "Could not restart as administrator (UAC was canceled or denied)",
    ),
    (
        "windows.profiles_unsupported",
        "The Windows build uses registry persistent routes only",
    ),
    ("windows.interface_fallback_name", "Interface {index}"),
    (
        "windows.err_access_denied",
        "Administrator rights are required",
    ),
    ("windows.err_exists", "The same route already exists"),
    (
        "windows.err_not_found",
        "The route (or interface) was not found",
    ),
    (
        "windows.err_invalid",
        "Invalid parameters. Check the destination, gateway and interface",
    ),
];
