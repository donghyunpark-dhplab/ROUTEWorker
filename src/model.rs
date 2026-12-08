//! OS 와 무관한 라우트 모델: 라우트·인터페이스·키·종류, 주소 파서와 검증 (순수 함수) + 테스트.
//!
//! OS 별 원본 데이터는 [`platform::RawRoute`], 키의 OS 별 부분은 [`platform::KeyPart`] 로만 들고 있다.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::i18n::{t, tf};
use crate::platform;
use crate::text;

/// 라우트를 식별하는 키 (대상 프리픽스 + 다음 홉 + 인터페이스 + OS 별 부분).
///
/// Windows 는 OS 별 부분이 비어 있다 (메트릭은 키가 아니다). Linux 는 메트릭과 테이블이 키의 일부다
/// (같은 대상·게이트웨이·장치에 메트릭만 다른 라우트가 함께 있을 수 있다).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RouteKey {
    pub dest: IpAddr,
    pub prefix_len: u8,
    pub next_hop: IpAddr,
    pub if_index: u32,
    pub platform: platform::KeyPart,
}

/// 라우트가 어디서 왔는지. 백엔드가 OS 의 값(Windows: 프로토콜·origin, Linux: `rtm_protocol`)을 여기로 바꾼다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    /// 라우터 광고 (IPv6 RA).
    RouterAdvert,
    Dhcp,
    /// OS 가 스스로 만든 라우트 (Windows: local).
    System,
    /// 사용자가 수동으로 추가한 정적 라우트.
    Static,
    /// Linux `proto boot`: `ip route add` 의 기본값. 사람이 손으로 넣은 라우트다.
    // Windows 백엔드는 만들지 않는다.
    #[cfg_attr(windows, allow(dead_code))]
    Manual,
    /// ICMP 리디렉트.
    Icmp,
    /// 그 밖의 값. OS 의 원래 프로토콜 번호를 함께 보인다.
    Other(i32),
}

impl RouteKind {
    pub fn text(self) -> String {
        match self {
            RouteKind::RouterAdvert => text::KIND_RA.to_owned(),
            RouteKind::Dhcp => text::KIND_DHCP.to_owned(),
            RouteKind::System => t("kind.system").to_owned(),
            RouteKind::Static => t("kind.static").to_owned(),
            RouteKind::Manual => t("kind.manual").to_owned(),
            RouteKind::Icmp => text::KIND_ICMP.to_owned(),
            RouteKind::Other(p) => tf("kind.other", &[("code", &p.to_string())]),
        }
    }
}

/// 활성 라우팅 테이블의 한 항목.
#[derive(Clone)]
pub struct Route {
    pub dest: IpAddr,
    pub prefix_len: u8,
    /// 다음 홉. on-link 라우트는 `0.0.0.0` / `::`.
    pub next_hop: IpAddr,
    pub if_index: u32,
    /// 라우트 메트릭 (Windows: 인터페이스 메트릭 미포함).
    pub metric: u32,
    pub kind: RouteKind,
    /// 수정/삭제 시 백엔드가 그대로 OS 에 돌려주기 위한 원본.
    pub(crate) raw: platform::RawRoute,
}

impl Route {
    pub fn key(&self) -> RouteKey {
        RouteKey {
            dest: self.dest,
            prefix_len: self.prefix_len,
            next_hop: self.next_hop,
            if_index: self.if_index,
            platform: platform::route_key_part(self),
        }
    }

    pub fn is_ipv4(&self) -> bool {
        self.dest.is_ipv4()
    }

    pub fn is_on_link(&self) -> bool {
        self.next_hop.is_unspecified()
    }

    pub fn is_default(&self) -> bool {
        self.prefix_len == 0
    }

    /// 사용자가 수동으로 추가한 정적 라우트인지 (`kind_text`의 "정적"·"수동"과 같은 조건).
    /// "수동"(Linux `proto boot`)은 Windows 에서 만들어지지 않으므로 Windows 의 판정은 그대로다.
    pub fn is_static(&self) -> bool {
        matches!(self.kind, RouteKind::Static | RouteKind::Manual)
    }

    /// `10.0.0.0/8` 형식.
    pub fn dest_text(&self) -> String {
        format!("{}/{}", self.dest, self.prefix_len)
    }

    /// IPv4는 점 표기 넷마스크, IPv6는 프리픽스 길이.
    pub fn mask_text(&self) -> String {
        match self.dest {
            IpAddr::V4(_) => prefix_to_mask_v4(self.prefix_len).to_string(),
            IpAddr::V6(_) => format!("/{}", self.prefix_len),
        }
    }

    /// 라우트가 어디서 왔는지 (정적/시스템/DHCP/RA ...).
    pub fn kind_text(&self) -> String {
        self.kind.text()
    }
}

/// 네트워크 인터페이스 (IPv4/IPv6 정보를 인덱스 기준으로 합친 것).
#[derive(Clone, Debug, Default)]
pub struct Interface {
    pub index: u32,
    pub alias: String,
    /// 인터페이스 메트릭 (Windows 만 있다. Linux 는 `None`).
    pub metric_v4: Option<u32>,
    pub metric_v6: Option<u32>,
    pub connected: bool,
    /// (주소, on-link 프리픽스 길이)
    pub addrs: Vec<(IpAddr, u8)>,
}

impl Interface {
    pub fn metric_for(&self, ipv4: bool) -> Option<u32> {
        if ipv4 { self.metric_v4 } else { self.metric_v6 }
    }

    pub fn first_ipv4(&self) -> Option<Ipv4Addr> {
        self.addrs.iter().find_map(|(a, _)| match a {
            IpAddr::V4(v4) => Some(*v4),
            IpAddr::V6(_) => None,
        })
    }

    /// 콤보박스 등에 쓰는 표시 이름: "{별칭} · {IPv4} [#{번호}]" (두 언어 같음).
    pub fn label(&self) -> String {
        match self.first_ipv4() {
            Some(ip) => format!("{}{}{} [#{}]", self.alias, text::SEP, ip, self.index),
            None => format!("{} [#{}]", self.alias, self.index),
        }
    }
}

/// 새로 만들 라우트의 사양.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteSpec {
    pub dest: IpAddr,
    pub prefix_len: u8,
    /// `None`이면 on-link (게이트웨이 없음).
    pub gateway: Option<IpAddr>,
    pub if_index: u32,
    pub metric: u32,
}

impl RouteSpec {
    pub fn next_hop(&self) -> IpAddr {
        self.gateway.unwrap_or(match self.dest {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        })
    }

    pub fn key(&self) -> RouteKey {
        RouteKey {
            dest: self.dest,
            prefix_len: self.prefix_len,
            next_hop: self.next_hop(),
            if_index: self.if_index,
            platform: platform::spec_key_part(self),
        }
    }
}

/// 영구(재부팅 후에도 유지되는) IPv4 라우트 항목.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersistentRoute {
    pub dest: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub gateway: Ipv4Addr,
    /// 음수는 "기본값" (Windows 레지스트리의 -1).
    pub metric: i32,
    /// 백엔드가 삭제할 때 쓰는 식별자 (Windows: 레지스트리 값 이름 원문).
    pub value_name: String,
}

impl PersistentRoute {
    pub fn matches(&self, dest: Ipv4Addr, mask: Ipv4Addr, gateway: Ipv4Addr) -> bool {
        self.dest == dest && self.mask == mask && self.gateway == gateway
    }
}

// ---------------------------------------------------------------------------
// 주소 유틸리티 (순수 함수)
// ---------------------------------------------------------------------------

pub fn prefix_to_mask_v4(prefix_len: u8) -> Ipv4Addr {
    let bits = match prefix_len {
        0 => 0,
        n if n >= 32 => u32::MAX,
        n => u32::MAX << (32 - n),
    };
    Ipv4Addr::from(bits)
}

/// 연속된 1비트로 이루어진 넷마스크만 허용한다.
pub fn mask_to_prefix_v4(mask: Ipv4Addr) -> Option<u8> {
    let bits = u32::from(mask);
    let ones = bits.leading_ones();
    (bits.checked_shl(ones).unwrap_or(0) == 0).then_some(ones as u8)
}

/// 호스트 비트를 0으로 만든 네트워크 주소.
pub fn network_addr(ip: IpAddr, prefix_len: u8) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(Ipv4Addr::from(
            u32::from(v4) & u32::from(prefix_to_mask_v4(prefix_len)),
        )),
        IpAddr::V6(v6) => {
            let mask = match prefix_len {
                0 => 0,
                n if n >= 128 => u128::MAX,
                n => u128::MAX << (128 - n),
            };
            IpAddr::V6(Ipv6Addr::from(u128::from(v6) & mask))
        }
    }
}

fn max_prefix(ip: IpAddr) -> u8 {
    if ip.is_ipv4() { 32 } else { 128 }
}

/// 사용자 입력(대상 + 넷마스크/프리픽스)을 정규화된 `(네트워크 주소, 프리픽스 길이)`로 바꾼다.
///
/// - 대상은 `10.0.0.0` 또는 `10.0.0.0/8` 형식.
/// - 마스크는 `255.0.0.0`(IPv4) 또는 `8` 형식. 비우면 호스트 라우트(/32, /128).
/// - 호스트 비트가 섞여 있으면 네트워크 주소로 잘라낸다.
pub fn parse_destination(dest: &str, mask: &str) -> Result<(IpAddr, u8), String> {
    let dest = dest.trim();
    let mask = mask.trim();
    if dest.is_empty() {
        return Err(t("form.err_destination_empty").to_owned());
    }

    let (addr_part, slash_prefix) = match dest.split_once('/') {
        Some((a, p)) => (a.trim(), Some(p.trim())),
        None => (dest, None),
    };
    let ip: IpAddr = addr_part
        .parse()
        .map_err(|_| tf("form.err_destination_invalid", &[("address", addr_part)]))?;

    let prefix_len = match (slash_prefix, mask.is_empty()) {
        (Some(_), false) => {
            return Err(t("form.err_prefix_with_mask").to_owned());
        }
        (Some(p), true) => parse_prefix_len(p, ip)?,
        (None, true) => max_prefix(ip),
        (None, false) => {
            if mask.chars().all(|c| c.is_ascii_digit()) {
                parse_prefix_len(mask, ip)?
            } else if ip.is_ipv4() {
                let m: Ipv4Addr = mask
                    .parse()
                    .map_err(|_| tf("form.err_netmask_invalid", &[("mask", mask)]))?;
                mask_to_prefix_v4(m)
                    .ok_or_else(|| tf("form.err_netmask_not_contiguous", &[("mask", mask)]))?
            } else {
                return Err(t("form.err_ipv6_prefix_only").to_owned());
            }
        }
    };

    Ok((network_addr(ip, prefix_len), prefix_len))
}

fn parse_prefix_len(text: &str, ip: IpAddr) -> Result<u8, String> {
    let max = max_prefix(ip);
    text.parse::<u8>()
        .ok()
        .filter(|n| *n <= max)
        .ok_or_else(|| tf("form.err_prefix_range", &[("max", &max.to_string())]))
}

/// 게이트웨이 입력을 해석한다. 비어 있거나 `0.0.0.0`/`::`이면 on-link(`None`).
pub fn parse_gateway(text: &str, dest: IpAddr) -> Result<Option<IpAddr>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let gw: IpAddr = text
        .parse()
        .map_err(|_| tf("form.err_gateway_invalid", &[("gateway", text)]))?;
    if gw.is_ipv4() != dest.is_ipv4() {
        return Err(t("form.err_family_mismatch").to_owned());
    }
    Ok((!gw.is_unspecified()).then_some(gw))
}

/// 게이트웨이와 같은 서브넷에 주소가 있는 인터페이스를 고른다 (가장 긴 프리픽스 우선).
pub fn pick_interface(gateway: IpAddr, interfaces: &[Interface]) -> Option<u32> {
    interfaces
        .iter()
        .flat_map(|iface| {
            iface
                .addrs
                .iter()
                .filter(move |(addr, plen)| {
                    addr.is_ipv4() == gateway.is_ipv4()
                        && network_addr(*addr, *plen) == network_addr(gateway, *plen)
                })
                .map(move |(_, plen)| (iface.connected, *plen, iface.index))
        })
        .max_by_key(|(connected, plen, _)| (*connected, *plen))
        .map(|(_, _, index)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn mask_prefix_roundtrip() {
        for n in 0..=32u8 {
            assert_eq!(mask_to_prefix_v4(prefix_to_mask_v4(n)), Some(n));
        }
        assert_eq!(prefix_to_mask_v4(24), Ipv4Addr::new(255, 255, 255, 0));
        assert_eq!(mask_to_prefix_v4(Ipv4Addr::new(255, 0, 255, 0)), None);
        assert_eq!(mask_to_prefix_v4(Ipv4Addr::new(0, 255, 0, 0)), None);
    }

    #[test]
    fn parse_destination_forms() {
        assert_eq!(parse_destination("10.0.0.0/8", ""), Ok((v4("10.0.0.0"), 8)));
        assert_eq!(
            parse_destination("10.0.0.0", "255.0.0.0"),
            Ok((v4("10.0.0.0"), 8))
        );
        assert_eq!(
            parse_destination(" 10.0.0.0 ", "8"),
            Ok((v4("10.0.0.0"), 8))
        );
        // 마스크 생략 = 호스트 라우트
        assert_eq!(parse_destination("10.1.2.3", ""), Ok((v4("10.1.2.3"), 32)));
        // 호스트 비트는 잘라낸다
        assert_eq!(
            parse_destination("192.168.5.77/24", ""),
            Ok((v4("192.168.5.0"), 24))
        );
        assert_eq!(parse_destination("0.0.0.0/0", ""), Ok((v4("0.0.0.0"), 0)));
        assert_eq!(
            parse_destination("2001:db8::1/32", ""),
            Ok((v4("2001:db8::"), 32))
        );
        assert_eq!(parse_destination("fd00::", "64"), Ok((v4("fd00::"), 64)));
    }

    #[test]
    fn parse_destination_errors() {
        assert!(parse_destination("", "").is_err());
        assert!(parse_destination("10.0.0", "").is_err());
        assert!(parse_destination("10.0.0.0/33", "").is_err());
        assert!(parse_destination("10.0.0.0", "255.0.255.0").is_err());
        assert!(parse_destination("10.0.0.0/8", "255.0.0.0").is_err());
        assert!(parse_destination("fd00::", "ffff::").is_err());
        assert!(parse_destination("fd00::/129", "").is_err());
    }

    #[test]
    fn parse_gateway_forms() {
        let dest = v4("10.0.0.0");
        assert_eq!(parse_gateway("", dest), Ok(None));
        assert_eq!(parse_gateway("0.0.0.0", dest), Ok(None));
        assert_eq!(
            parse_gateway("192.168.0.1", dest),
            Ok(Some(v4("192.168.0.1")))
        );
        assert!(parse_gateway("fe80::1", dest).is_err());
        assert!(parse_gateway("abc", dest).is_err());
    }

    #[test]
    fn pick_interface_prefers_longest_connected_prefix() {
        let iface = |index, addr: &str, plen, connected| Interface {
            index,
            connected,
            addrs: vec![(v4(addr), plen)],
            ..Default::default()
        };
        let list = [
            iface(1, "127.0.0.1", 8, true),
            iface(5, "192.168.0.10", 16, true),
            iface(7, "192.168.1.10", 24, true),
            iface(9, "192.168.1.20", 24, false),
        ];
        assert_eq!(pick_interface(v4("192.168.1.1"), &list), Some(7));
        assert_eq!(pick_interface(v4("192.168.200.1"), &list), Some(5));
        assert_eq!(pick_interface(v4("8.8.8.8"), &list), None);
    }

    #[test]
    fn route_kind_texts() {
        // Windows 판의 "유형" 열 문구. 바꾸면 Windows 화면이 바뀐다.
        assert_eq!(RouteKind::RouterAdvert.text(), "RA");
        assert_eq!(RouteKind::Dhcp.text(), "DHCP");
        assert_eq!(RouteKind::System.text(), "시스템");
        assert_eq!(RouteKind::Static.text(), "정적");
        assert_eq!(RouteKind::Icmp.text(), "ICMP");
        assert_eq!(RouteKind::Other(13).text(), "기타(13)");
        // Linux 전용 (proto boot).
        assert_eq!(RouteKind::Manual.text(), "수동");
    }
}
