//! 두 언어에서 글자가 같은 화면 문자열 (사전 초안 PM 답 14). 사전(`crate::i18n`)에 넣지 않고 여기 한 곳에 둔다.
//!
//! 앱·OS·회사 이름, 주소 종류, 라우트 출처 줄임말, 원문 표기(via, nhid, 커널 종류·테이블 이름), 키 이름,
//! 빈 값과 구분 기호, 언어 이름이다. 언어 이름은 어느 화면에서나 그 언어의 글자로 보인다(SockWorker 와 같음).

/// 앱 이름 (창 제목, 정보 창 제목, 사전 문구의 `{app}`).
pub const APP_NAME: &str = "RouteWorker";
/// 정보 창의 저작권 (게시자 DHPLab Consulting 을 담는다).
pub const COPYRIGHT: &str = "Copyright (c) 2026 DHPLab Consulting";
/// 회사 사이트 링크의 글자.
pub const WEBSITE_LABEL: &str = "dhplab.com";

/// 정보 창의 OS 이름 (`PlatformCaps::os_name`, 사전 문구의 `{os}`).
#[cfg(windows)]
pub const OS_WINDOWS: &str = "Windows";
#[cfg(target_os = "linux")]
pub const OS_LINUX: &str = "Linux";

pub const IPV4: &str = "IPv4";
pub const IPV6: &str = "IPv6";
/// 게이트웨이 없이 닿는 라우트 (GLOSSARY G-79). 표·요약은 첫 글자 대문자, 문장·미리보기는 소문자.
pub const ON_LINK: &str = "On-link";
pub const ON_LINK_LOWER: &str = "on-link";

/// 라우트 출처 줄임말 (G-82). 나머지 출처는 사전 `kind.*`.
pub const KIND_RA: &str = "RA";
pub const KIND_DHCP: &str = "DHCP";
pub const KIND_ICMP: &str = "ICMP";

/// 다중 경로 nexthop 의 게이트웨이 앞말 (`ip route` 원문 표기).
pub const VIA: &str = "via";
/// nexthop 객체 번호의 앞말 (`ip route` 원문 표기).
pub const NHID: &str = "nhid";
/// Windows 영구 라우트 요약의 넷마스크 앞말 (`route` 명령의 낱말).
pub const MASK: &str = "mask";

/// 단축키 툴팁 `common.shortcut_tip` 의 키 이름.
pub const KEY_F5: &str = "F5";
pub const KEY_DELETE: &str = "Delete";

/// 해당 없는 칸의 빈 값 (GLOSSARY G-35, en dash). 공용 크레이트 worker-ui 0.2.0 에는 이 값이 없어 여기 둔다.
pub const EMPTY: &str = "\u{2013}";
/// 상태 표시줄·한 줄 요약의 항목 구분 (RULES STS-1): 공용 크레이트의 값.
pub const SEP: &str = worker_ui::status_bar::STATUS_SEPARATOR;
/// 정보 창의 라이선스 (`LICENSE`).
pub const LICENSE: &str = "MIT";

/// 언어 고르기의 이름. 어느 화면에서나 그 언어 자신의 글자로 보인다.
pub const LANG_NAME_KO: &str = "한국어";
pub const LANG_NAME_EN: &str = "English";

/// Linux 원문 표기: 커널 라우트 종류 이름과 기본 테이블 이름 (`ip route` 와 같은 낱말).
#[cfg(target_os = "linux")]
pub mod linux {
    pub const TYPE_UNICAST: &str = "unicast";
    pub const TYPE_LOCAL: &str = "local";
    pub const TYPE_BROADCAST: &str = "broadcast";
    pub const TYPE_ANYCAST: &str = "anycast";
    pub const TYPE_MULTICAST: &str = "multicast";
    pub const TYPE_BLACKHOLE: &str = "blackhole";
    pub const TYPE_UNREACHABLE: &str = "unreachable";
    pub const TYPE_PROHIBIT: &str = "prohibit";
    pub const TYPE_THROW: &str = "throw";
    /// 이름이 없는 종류: `type {k}`.
    pub const TYPE_NUMBERED: &str = "type";

    pub const TABLE_MAIN: &str = "main";
    pub const TABLE_LOCAL: &str = "local";
    pub const TABLE_DEFAULT: &str = "default";
}
