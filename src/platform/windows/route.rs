//! Windows IP Helper API 래퍼: 라우팅 테이블 조회/추가/수정/삭제.
//!
//! `route.exe` 출력을 파싱하지 않고 `GetIpForwardTable2` 계열 API를 직접 호출한다.
//! 메트릭 주의: API의 `Metric`은 "라우트 메트릭"이고, `route print`에 보이는 값은
//! 여기에 인터페이스 메트릭을 더한 값이다.

use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_NOT_FOUND,
    ERROR_OBJECT_ALREADY_EXISTS, WIN32_ERROR,
};
use windows::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceLuidToAlias, CreateIpForwardEntry2, DeleteIpForwardEntry2, FreeMibTable,
    GetIpForwardTable2, GetIpInterfaceTable, GetUnicastIpAddressTable, InitializeIpForwardEntry,
    MIB_IPFORWARD_ROW2, MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW, MIB_IPINTERFACE_TABLE,
    MIB_UNICASTIPADDRESS_ROW, MIB_UNICASTIPADDRESS_TABLE, SetIpForwardEntry2,
};
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, MIB_IPPROTO_NETMGMT, SOCKADDR_INET,
};

use crate::i18n::{t, tf};
use crate::model::{Interface, Route, RouteKind, RouteSpec};
use crate::platform::Error;

// ---------------------------------------------------------------------------
// 조회
// ---------------------------------------------------------------------------

/// `FreeMibTable`로 해제해야 하는 테이블 포인터의 RAII 가드.
struct MibTable<T>(*mut T);

impl<T> Drop for MibTable<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { FreeMibTable(self.0 as *const c_void) };
        }
    }
}

/// 활성 라우팅 테이블 전체(IPv4 + IPv6)를 읽는다.
pub fn list_routes() -> Result<Vec<Route>, Error> {
    let mut table = MibTable::<MIB_IPFORWARD_TABLE2>(std::ptr::null_mut());
    check(
        unsafe { GetIpForwardTable2(AF_UNSPEC, &mut table.0) },
        "op.read_routes",
    )?;

    // SAFETY: 성공 시 table.0은 NumEntries개의 행이 뒤따르는 유효한 테이블을 가리킨다.
    let rows = unsafe {
        let first = std::ptr::addr_of!((*table.0).Table) as *const MIB_IPFORWARD_ROW2;
        std::slice::from_raw_parts(first, (*table.0).NumEntries as usize)
    };

    Ok(rows
        .iter()
        .filter_map(|row| {
            let dest = sockaddr_to_ip(&row.DestinationPrefix.Prefix)?;
            let next_hop = sockaddr_to_ip(&row.NextHop).unwrap_or(unspecified_like(dest));
            Some(Route {
                dest,
                prefix_len: row.DestinationPrefix.PrefixLength,
                next_hop,
                if_index: row.InterfaceIndex,
                metric: row.Metric,
                kind: route_kind(row.Origin.0, row.Protocol.0),
                raw: *row,
            })
        })
        .collect())
}

/// 인터페이스 목록 (별칭, 메트릭, 주소 포함).
pub fn list_interfaces() -> Result<Vec<Interface>, Error> {
    let mut out: Vec<Interface> = Vec::new();

    {
        let mut table = MibTable::<MIB_IPINTERFACE_TABLE>(std::ptr::null_mut());
        check(
            unsafe { GetIpInterfaceTable(AF_UNSPEC, &mut table.0) },
            "op.read_interfaces",
        )?;
        // SAFETY: 위와 동일.
        let rows = unsafe {
            let first = std::ptr::addr_of!((*table.0).Table) as *const MIB_IPINTERFACE_ROW;
            std::slice::from_raw_parts(first, (*table.0).NumEntries as usize)
        };

        for row in rows {
            let pos = match out.iter().position(|i| i.index == row.InterfaceIndex) {
                Some(pos) => pos,
                None => {
                    out.push(Interface {
                        index: row.InterfaceIndex,
                        alias: interface_alias(&row.InterfaceLuid).unwrap_or_else(|| {
                            tf(
                                "windows.interface_fallback_name",
                                &[("index", &row.InterfaceIndex.to_string())],
                            )
                        }),
                        ..Default::default()
                    });
                    out.len() - 1
                }
            };
            let iface = &mut out[pos];
            if row.Family == AF_INET {
                iface.metric_v4 = Some(row.Metric);
            } else if row.Family == AF_INET6 {
                iface.metric_v6 = Some(row.Metric);
            }
            iface.connected |= row.Connected;
        }
    }

    {
        let mut table = MibTable::<MIB_UNICASTIPADDRESS_TABLE>(std::ptr::null_mut());
        check(
            unsafe { GetUnicastIpAddressTable(AF_UNSPEC, &mut table.0) },
            "op.read_addresses",
        )?;
        // SAFETY: 위와 동일.
        let rows = unsafe {
            let first = std::ptr::addr_of!((*table.0).Table) as *const MIB_UNICASTIPADDRESS_ROW;
            std::slice::from_raw_parts(first, (*table.0).NumEntries as usize)
        };
        for row in rows {
            if let (Some(ip), Some(iface)) = (
                sockaddr_to_ip(&row.Address),
                out.iter_mut().find(|i| i.index == row.InterfaceIndex),
            ) {
                iface.addrs.push((ip, row.OnLinkPrefixLength));
            }
        }
    }

    out.sort_by_key(|i| i.index);
    Ok(out)
}

fn interface_alias(luid: &NET_LUID_LH) -> Option<String> {
    let mut buf = [0u16; 257];
    let rc = unsafe { ConvertInterfaceLuidToAlias(luid, &mut buf) };
    if rc.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

// ---------------------------------------------------------------------------
// 변경
// ---------------------------------------------------------------------------

/// 활성 라우팅 테이블에 라우트를 추가한다 (재부팅 시 사라짐).
pub fn add_route(spec: &RouteSpec) -> Result<(), Error> {
    let mut row = MIB_IPFORWARD_ROW2::default();
    unsafe { InitializeIpForwardEntry(&mut row) };
    row.InterfaceIndex = spec.if_index;
    row.DestinationPrefix.Prefix = SOCKADDR_INET::from(SocketAddr::new(spec.dest, 0));
    row.DestinationPrefix.PrefixLength = spec.prefix_len;
    row.NextHop = SOCKADDR_INET::from(SocketAddr::new(spec.next_hop(), 0));
    row.Metric = spec.metric;
    row.Protocol = MIB_IPPROTO_NETMGMT;
    check(unsafe { CreateIpForwardEntry2(&row) }, "op.add_route")
}

/// 활성 라우팅 테이블에서 라우트를 삭제한다.
pub fn delete_route(route: &Route) -> Result<(), Error> {
    delete_route_as(route, "op.delete_route")
}

/// [`delete_route`] 와 같고, 실패 문구의 작업 이름만 `op`(사전 키)다.
pub fn delete_route_as(route: &Route, op: &str) -> Result<(), Error> {
    check(unsafe { DeleteIpForwardEntry2(&route.raw) }, op)
}

/// 기존 라우트의 메트릭만 바꾼다 (대상/게이트웨이/인터페이스는 그대로).
pub fn set_metric(route: &Route, metric: u32) -> Result<(), Error> {
    let mut row = route.raw;
    row.Metric = metric;
    check(unsafe { SetIpForwardEntry2(&row) }, "op.change_metric")
}

/// `rc` 가 실패면 "{작업} 실패 · {안내} (오류 N)" (`op` 는 작업 이름의 사전 키). 아는 코드는 사전 문구,
/// 그 밖에는 OS 문구(OS 언어)를 쓴다.
fn check(rc: WIN32_ERROR, op: &str) -> Result<(), Error> {
    if rc.is_ok() {
        return Ok(());
    }
    let hint = if rc == ERROR_ACCESS_DENIED {
        t("windows.err_access_denied").to_owned()
    } else if rc == ERROR_OBJECT_ALREADY_EXISTS {
        t("windows.err_exists").to_owned()
    } else if rc == ERROR_NOT_FOUND || rc == ERROR_FILE_NOT_FOUND {
        t("windows.err_not_found").to_owned()
    } else if rc == ERROR_INVALID_PARAMETER {
        t("windows.err_invalid").to_owned()
    } else {
        windows::core::Error::from(rc.to_hresult()).message()
    };
    Err(Error::failed(tf(
        "error.op_failed_code",
        &[
            ("op", t(op)),
            ("reason", &hint),
            ("code", &rc.0.to_string()),
        ],
    )))
}

// ---------------------------------------------------------------------------
// 주소 변환
// ---------------------------------------------------------------------------

fn sockaddr_to_ip(sa: &SOCKADDR_INET) -> Option<IpAddr> {
    // SAFETY: si_family로 어느 union 멤버가 유효한지 판별한다.
    unsafe {
        if sa.si_family == AF_INET {
            Some(IpAddr::V4(Ipv4Addr::from(sa.Ipv4.sin_addr)))
        } else if sa.si_family == AF_INET6 {
            Some(IpAddr::V6(Ipv6Addr::from(sa.Ipv6.sin6_addr)))
        } else {
            None
        }
    }
}

fn unspecified_like(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    }
}

/// IP Helper 의 origin(`NL_ROUTE_ORIGIN`)·프로토콜(`MIB_IPFORWARD_PROTO`) 값을 [`RouteKind`]로 바꾼다.
/// 순서가 중요하다: origin 이 RA(3)/DHCP(2) 이면 프로토콜보다 먼저 본다.
fn route_kind(origin: i32, protocol: i32) -> RouteKind {
    match (origin, protocol) {
        (3, _) => RouteKind::RouterAdvert,
        (2, _) | (_, 19) => RouteKind::Dhcp,
        (_, 2) => RouteKind::System,
        (_, 3) => RouteKind::Static,
        (_, 4) => RouteKind::Icmp,
        (_, p) => RouteKind::Other(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// 실제 시스템 라우팅 테이블을 읽는 스모크 테스트 (읽기 전용, 관리자 권한 불필요).
    #[test]
    fn reads_live_routing_table() {
        let routes = list_routes().expect("list_routes");
        let loopback = routes
            .iter()
            .find(|r| r.dest == v4("127.0.0.0") && r.prefix_len == 8)
            .expect("127.0.0.0/8 라우트가 있어야 함");
        assert!(loopback.is_on_link());

        let interfaces = list_interfaces().expect("list_interfaces");
        let lo = interfaces
            .iter()
            .find(|i| i.index == loopback.if_index)
            .expect("루프백 인터페이스");
        assert!(lo.addrs.iter().any(|(a, _)| *a == v4("127.0.0.1")));
        assert!(lo.metric_v4.is_some());
        assert!(!lo.alias.is_empty());
    }

    /// 옮기기 전 `Route::kind_text` / `Route::is_static` 원본 (v0.2.1).
    fn old_kind_text(origin: i32, protocol: i32) -> String {
        match (origin, protocol) {
            (3, _) => "RA".to_owned(),
            (2, _) | (_, 19) => "DHCP".to_owned(),
            (_, 2) => "시스템".to_owned(),
            (_, 3) => "정적".to_owned(),
            (_, 4) => "ICMP".to_owned(),
            (_, p) => format!("기타({p})"),
        }
    }

    fn old_is_static(origin: i32, protocol: i32) -> bool {
        origin != 2 && origin != 3 && protocol == 3
    }

    #[test]
    fn route_kind_matches_old_texts() {
        for origin in -1..=8 {
            for protocol in -1..=32 {
                let kind = route_kind(origin, protocol);
                assert_eq!(kind.text(), old_kind_text(origin, protocol));
                assert_eq!(kind == RouteKind::Static, old_is_static(origin, protocol));
            }
        }
    }
}
