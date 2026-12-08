//! NetworkManager 영구 라우트 (docs/LINUX.md 6절).
//!
//! 화면 프로세스가 시스템 버스의 NM D-Bus 를 `zbus` 동기 API 로 직접 부른다(도우미를 거치지 않는다).
//! - 읽기(장치·프로필·`route-data`)는 권한이 필요 없다.
//! - 쓰기는 `Settings.Connection.Update2(TO_DISK)` 뒤 활성 장치에 `Device.Reapply`. 권한은 NM 자신의 polkit
//!   (`settings.modify.system`, `network-control`)이 묻는다.
//! - `Update2` 는 설정 전체를 바꾼다. 그래서 `GetSettings` 결과를 그대로 두고 `route-data` 만 고친다.
//!   구식 키(`routes`, `address-data` 가 있을 때의 `addresses`)는 뺀다. 둘 다 보내면 NM 은 구식 키를 쓰고
//!   새 키의 속성(table 등)을 버린다(컨테이너 실측, NM 1.46).

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::blocking::fdo::{DBusProxy, PropertiesProxy};
use zbus::names::{BusName, InterfaceName};
use zbus::proxy::{CacheProperties, MethodFlags};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Str, Value};

use crate::i18n::{t, tf};
use crate::model::{PersistentRoute, prefix_to_mask_v4};
use crate::platform::Error;
use crate::text;

const NM_BUS: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_IFACE: &str = "org.freedesktop.NetworkManager";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const SETTINGS_IFACE: &str = "org.freedesktop.NetworkManager.Settings";
const CONN_IFACE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const DEVICE_IFACE: &str = "org.freedesktop.NetworkManager.Device";
const ACTIVE_IFACE: &str = "org.freedesktop.NetworkManager.Connection.Active";

/// `Update2` 플래그 (`NMSettingsUpdate2Flags`).
const UPDATE2_TO_DISK: u32 = 0x1;
const UPDATE2_IN_MEMORY: u32 = 0x2;

/// `Settings.Connection.Flags` (`NMSettingsConnectionFlags`). 화면은 `FLAG_EXTERNAL` 만 쓰고 나머지는 시험이 쓴다.
#[allow(dead_code)]
pub const FLAG_UNSAVED: u32 = 0x1;
#[allow(dead_code)]
pub const FLAG_NM_GENERATED: u32 = 0x2;
#[allow(dead_code)]
pub const FLAG_VOLATILE: u32 = 0x4;
pub const FLAG_EXTERNAL: u32 = 0x8;

/// `Device.State` (`NMDeviceState`). 시험이 쓴다.
#[allow(dead_code)]
pub const DEVICE_STATE_UNMANAGED: u32 = 10;
#[allow(dead_code)]
pub const DEVICE_STATE_ACTIVATED: u32 = 100;

/// 읽기 호출의 제한 시간. NM 이 멈춰 있어도 화면이 오래 굳지 않게 한다.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// 쓰기 호출의 제한 시간. polkit 인증 창에서 암호를 입력하는 시간까지 기다린다.
const WRITE_TIMEOUT: Duration = Duration::from_secs(180);

/// Ubuntu 의 netplan 통합: NM 이 읽는 생성 파일이 여기 `netplan-*.nmconnection` 으로 놓인다.
const NETPLAN_GENERATED_DIR: &str = "/run/NetworkManager/system-connections";
/// keyfile 플러그인이 저장하는 곳 (netplan 통합이 없는 배포판).
const KEYFILE_DIR: &str = "/etc/NetworkManager/system-connections";

/// `GetSettings` / `Update2` 의 설정 사전 (`a{sa{sv}}`).
pub type Settings = HashMap<String, HashMap<String, OwnedValue>>;

/// `route-data` 의 한 항목 (`a{sv}`). 값은 variant 를 벗긴 상태로 든다.
type RawEntry = HashMap<String, OwnedValue>;

// ---------------------------------------------------------------------------
// 모델
// ---------------------------------------------------------------------------

/// NM 프로필의 라우트 한 항목 (`ipv4.route-data` / `ipv6.route-data`).
///
/// Windows 의 영구 라우트(IPv4 + 게이트웨이 + 넷마스크)보다 넓다. IPv6 와 on-link(게이트웨이 없음),
/// 메트릭 생략(연결의 `route-metric` 을 따름), 테이블, 그 밖의 속성이 있다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NmRoute {
    pub dest: IpAddr,
    pub prefix: u8,
    /// `None` 이면 on-link (게이트웨이 없음).
    pub next_hop: Option<IpAddr>,
    /// `None` 이면 연결의 기본 메트릭(`ipv4.route-metric`, 보통 장치 종류에 따른 값)을 쓴다.
    pub metric: Option<u32>,
    /// `None` 이면 연결의 `route-table`(기본은 main).
    pub table: Option<u32>,
    /// 그 밖의 속성(`onlink`, `src`, `mtu`, `type` 등)을 `(이름, 값 문자열)`로, 이름순. 보기와 정확한 삭제에 쓴다.
    pub attrs: Vec<(String, String)>,
}

impl NmRoute {
    /// RouteWorker 가 추가하는 모양(속성 없음).
    pub fn new(dest: IpAddr, prefix: u8, next_hop: Option<IpAddr>, metric: Option<u32>) -> Self {
        Self {
            dest,
            prefix,
            next_hop: next_hop.filter(|ip| !ip.is_unspecified()),
            metric,
            table: None,
            attrs: Vec::new(),
        }
    }

    pub fn is_ipv4(&self) -> bool {
        self.dest.is_ipv4()
    }

    /// `10.0.0.0/8` 형식.
    pub fn dest_text(&self) -> String {
        format!("{}/{}", self.dest, self.prefix)
    }

    /// 게이트웨이 칸에 보일 문구.
    pub fn next_hop_text(&self) -> String {
        self.next_hop
            .map_or_else(|| text::ON_LINK_LOWER.to_owned(), |ip| ip.to_string())
    }

    /// 메트릭 칸에 보일 문구.
    pub fn metric_text(&self) -> String {
        self.metric.map_or_else(
            || t("persistent.metric_default_inline").to_owned(),
            |m| m.to_string(),
        )
    }

    /// 대상·다음 홉·테이블이 같은가 (Windows 영구 라우트의 "같은 항목이면 교체" 규칙. 메트릭·속성은 보지 않는다).
    fn same_target(&self, other: &NmRoute) -> bool {
        self.dest == other.dest
            && self.prefix == other.prefix
            && self.next_hop == other.next_hop
            && self.table.unwrap_or(0) == other.table.unwrap_or(0)
    }

    /// 대상·다음 홉·메트릭·테이블까지 같은가 (중복 추가 판정).
    fn same_key(&self, other: &NmRoute) -> bool {
        self.same_target(other) && self.metric == other.metric
    }

    /// 항목을 한 줄로 나타낸 식별 문자열 ([`PersistentRoute::value_name`] 에 들어간다).
    pub fn identity(&self) -> String {
        let opt = |v: Option<String>| v.unwrap_or_else(|| "-".to_owned());
        let attrs: Vec<String> = self.attrs.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!(
            "{}|{}|{}|{}|{}",
            self.dest_text(),
            opt(self.next_hop.map(|ip| ip.to_string())),
            opt(self.metric.map(|m| m.to_string())),
            opt(self.table.map(|t| t.to_string())),
            attrs.join(";"),
        )
    }

    /// `route-data` 항목을 해석한다. 대상이나 프리픽스가 없거나 틀리면 `None`.
    fn from_raw(raw: &RawEntry) -> Option<Self> {
        let dest: IpAddr = str_of(raw.get("dest")?)?.parse().ok()?;
        let prefix = u32_of(raw.get("prefix")?)?;
        let max = if dest.is_ipv4() { 32 } else { 128 };
        if prefix > max {
            return None;
        }
        let next_hop = match raw.get("next-hop") {
            Some(v) => Some(str_of(v)?.parse::<IpAddr>().ok()?).filter(|ip| !ip.is_unspecified()),
            None => None,
        };
        let metric = raw.get("metric").and_then(|v| u32_of(v));
        let table = raw.get("table").and_then(|v| u32_of(v));
        let mut attrs: Vec<(String, String)> = raw
            .iter()
            .filter(|(k, _)| {
                !matches!(
                    k.as_str(),
                    "dest" | "prefix" | "next-hop" | "metric" | "table"
                )
            })
            .map(|(k, v)| (k.clone(), value_text(v)))
            .collect();
        attrs.sort();
        Some(Self {
            dest,
            prefix: prefix as u8,
            next_hop,
            metric,
            table,
            attrs,
        })
    }

    /// 새 항목의 `a{sv}`. 속성은 쓰지 않는다 (추가할 때는 [`NmRoute::new`] 모양만 받는다).
    fn to_raw(&self) -> RawEntry {
        let mut raw = RawEntry::new();
        raw.insert(
            "dest".to_owned(),
            OwnedValue::from(Str::from(self.dest.to_string())),
        );
        raw.insert(
            "prefix".to_owned(),
            OwnedValue::from(u32::from(self.prefix)),
        );
        if let Some(nh) = self.next_hop {
            raw.insert(
                "next-hop".to_owned(),
                OwnedValue::from(Str::from(nh.to_string())),
            );
        }
        if let Some(m) = self.metric {
            raw.insert("metric".to_owned(), OwnedValue::from(m));
        }
        if let Some(t) = self.table {
            raw.insert("table".to_owned(), OwnedValue::from(t));
        }
        raw
    }
}

/// 프로필이 어디에 저장되어 있는가.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileStorage {
    /// 메모리에만 있다 (`Unsaved`). 재부팅하면 사라진다. NM 이 자동으로 만든 "Wired connection 1" 이 흔한 예.
    Memory,
    /// Ubuntu 의 netplan 통합. 원본은 netplan YAML 이고, NM 이 읽는 것은 `/run/…/netplan-*.nmconnection` 이다.
    /// `yaml` 은 NM 이 쓰는 `/etc/netplan/90-NM-<uuid>.yaml` 이 실제로 있을 때만 채운다
    /// (없으면 사용자가 직접 쓴 `/etc/netplan/*.yaml` 에서 온 프로필이다).
    Netplan {
        yaml: Option<PathBuf>,
        generated: PathBuf,
    },
    /// keyfile 등 NM 이 직접 쓰는 파일 (`Filename`).
    File(PathBuf),
}

impl ProfileStorage {
    /// "저장 위치" 칸에 보일 문구.
    pub fn text(&self) -> String {
        match self {
            ProfileStorage::Memory => t("nm.storage_in_memory").to_owned(),
            ProfileStorage::Netplan {
                yaml: Some(yaml), ..
            } => format!("{} (netplan)", yaml.display()),
            ProfileStorage::Netplan {
                yaml: None,
                generated,
            } => tf(
                "nm.storage_netplan_dir",
                &[("file", &generated.display().to_string())],
            ),
            ProfileStorage::File(path) => path.display().to_string(),
        }
    }
}

/// 프로필의 저장 위치를 `Unsaved`·`Filename` 으로 정한다. `exists` 는 파일이 있는지 (시험에서 바꿔 끼운다).
fn storage_of(
    unsaved: bool,
    filename: &str,
    uuid: &str,
    exists: impl Fn(&Path) -> bool,
) -> ProfileStorage {
    if unsaved || filename.is_empty() {
        return ProfileStorage::Memory;
    }
    let path = Path::new(filename);
    let netplan = path.parent() == Some(Path::new(NETPLAN_GENERATED_DIR))
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("netplan-"));
    if netplan {
        let yaml = PathBuf::from(format!("/etc/netplan/90-NM-{uuid}.yaml"));
        ProfileStorage::Netplan {
            yaml: exists(&yaml).then_some(yaml),
            generated: path.to_path_buf(),
        }
    } else {
        ProfileStorage::File(path.to_path_buf())
    }
}

/// NM 연결 프로필 (`Settings.Connection`).
#[derive(Clone, Debug)]
pub struct NmProfile {
    /// D-Bus 객체 경로 (NM 을 다시 띄우면 바뀐다. 오래 들고 있을 식별자는 `uuid`).
    pub path: String,
    /// 프로필 이름 (`connection.id`).
    pub id: String,
    pub uuid: String,
    /// `connection.type` (예: `802-3-ethernet`, `dummy`). 진단·시험용.
    #[allow(dead_code)]
    pub kind: String,
    /// `Settings.Connection.Flags` (`FLAG_*`).
    pub flags: u32,
    pub unsaved: bool,
    /// NM 이 알려 준 파일 (`Filename`). 메모리 전용 프로필도 `/run/…` 경로가 있다. 진단·시험용
    /// (저장 위치는 `storage`).
    #[allow(dead_code)]
    pub filename: String,
    pub storage: ProfileStorage,
    /// IPv4 다음 IPv6, 프로필에 적힌 순서.
    pub routes: Vec<NmRoute>,
    /// 이 프로필이 지금 활성인 장치 이름.
    pub active_on: Vec<String>,
}

impl NmProfile {
    /// NM 밖에서 설정된 장치를 NM 이 표시만 하는 연결 (docker0 등). 저장하면 안 된다 (`plan_add` 참고).
    pub fn is_external(&self) -> bool {
        self.flags & FLAG_EXTERNAL != 0
    }

    /// NM 이 스스로 만든 연결 (예: "Wired connection 1"). 시험이 쓴다.
    #[allow(dead_code)]
    pub fn is_generated(&self) -> bool {
        self.flags & FLAG_NM_GENERATED != 0
    }
}

/// NM 이 아는 장치.
#[derive(Clone, Debug)]
pub struct NmDevice {
    pub path: String,
    /// IP 인터페이스 이름 (`IpInterface`, 없으면 `Interface`).
    pub iface: String,
    /// 커널 인터페이스 번호 (`/sys/class/net/<이름>/ifindex`). NM 1.46 의 Device 에는 ifindex 속성이 없다.
    pub ifindex: Option<u32>,
    /// `Device.Managed`. false 면 NM 이 손대지 않는다 (systemd-networkd, ifupdown, 또는 unmanaged 설정).
    pub managed: bool,
    /// `Device.State` (`DEVICE_STATE_*`). 진단·시험용.
    #[allow(dead_code)]
    pub state: u32,
    /// 활성 연결의 프로필 경로.
    pub active_profile: Option<String>,
    /// 이 장치에 쓸 수 있는 프로필 경로 (`AvailableConnections`). 진단·시험용.
    #[allow(dead_code)]
    pub available_profiles: Vec<String>,
}

/// 한 번에 읽은 NM 상태 (장치 + 프로필). 화면은 새로 고칠 때마다 하나 받는다.
#[derive(Clone, Debug, Default)]
pub struct NmSnapshot {
    pub devices: Vec<NmDevice>,
    pub profiles: Vec<NmProfile>,
    /// NM 이 netplan 으로 저장한 흔적(`/etc/netplan/90-NM-*.yaml`)이 있는가. 메모리 전용 프로필을 저장할 때
    /// 생길 위치를 고르는 데 쓴다 (Ubuntu 23.10+ 의 netplan 통합).
    pub netplan_nm_yaml: bool,
}

/// 영구 추가 전에 화면이 확인 창에 보일 내용 ([`NmSnapshot::plan_add`]).
#[derive(Clone, Debug)]
pub struct AddPlan {
    pub iface: String,
    pub profile: NmProfile,
    /// 메모리 전용 프로필이라 저장하면 디스크에 새 프로필 파일이 생긴다. 확인 창에서 먼저 알린다.
    pub creates_file: bool,
    /// 저장한 뒤의 위치 (메모리 전용이면 예상 위치).
    pub storage_after: String,
}

/// 쓰기 결과.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditOutcome {
    /// 디스크에 저장했는가 (`TO_DISK`). 메모리 전용 프로필에서 지우기만 했으면 false.
    pub saved_to_disk: bool,
    /// 메모리 전용이던 프로필이 이번에 디스크에 저장되었는가.
    pub created_file: bool,
    /// 바로 적용(Reapply)한 장치 이름.
    pub reapplied: Vec<String>,
}

impl NmSnapshot {
    pub fn device_by_ifindex(&self, ifindex: u32) -> Option<&NmDevice> {
        self.devices.iter().find(|d| d.ifindex == Some(ifindex))
    }

    pub fn profile_by_path(&self, path: &str) -> Option<&NmProfile> {
        self.profiles.iter().find(|p| p.path == path)
    }

    pub fn profile_by_uuid(&self, uuid: &str) -> Option<&NmProfile> {
        self.profiles.iter().find(|p| p.uuid == uuid)
    }

    /// 장치를 NM 이 관리하는가. NM 이 모르는 장치면 `None`.
    pub fn managed(&self, ifindex: u32) -> Option<bool> {
        self.device_by_ifindex(ifindex).map(|d| d.managed)
    }

    /// 장치 `ifindex` 에 영구 라우트를 넣을 때 어느 프로필에 들어가는지와, 확인 창에 알릴 것.
    /// 넣을 수 없으면 그 이유(화면 문구).
    pub fn plan_add(&self, ifindex: u32) -> Result<AddPlan, String> {
        let dev = self
            .device_by_ifindex(ifindex)
            .ok_or_else(|| t("nm.unknown_device").to_owned())?;
        if !dev.managed {
            return Err(tf("nm.unmanaged_device", &[("interface", &dev.iface)]));
        }
        let profile = dev
            .active_profile
            .as_deref()
            .and_then(|p| self.profile_by_path(p))
            .ok_or_else(|| tf("nm.no_active_profile", &[("interface", &dev.iface)]))?;
        if profile.is_external() {
            return Err(tf(
                "nm.external_blocked",
                &[("interface", &dev.iface), ("connection", &profile.id)],
            ));
        }
        let creates_file = profile.unsaved;
        let storage_after = if creates_file {
            self.predicted_storage(&profile.uuid)
        } else {
            profile.storage.text()
        };
        Ok(AddPlan {
            iface: dev.iface.clone(),
            profile: profile.clone(),
            creates_file,
            storage_after,
        })
    }

    /// 메모리 전용 프로필을 저장하면 생길 위치.
    /// NM 이 netplan 으로 저장한 흔적이 있으면 netplan, keyfile 로 저장된 프로필만 있으면 keyfile, 둘 다 없으면 둘 다 적는다.
    fn predicted_storage(&self, uuid: &str) -> String {
        let netplan = format!("/etc/netplan/90-NM-{uuid}.yaml");
        let netplan_seen = self.netplan_nm_yaml
            || self
                .profiles
                .iter()
                .any(|p| matches!(p.storage, ProfileStorage::Netplan { yaml: Some(_), .. }));
        let keyfile_seen = self
            .profiles
            .iter()
            .any(|p| matches!(&p.storage, ProfileStorage::File(f) if f.starts_with(KEYFILE_DIR)));
        match (netplan_seen, keyfile_seen) {
            (true, _) => tf("nm.storage_netplan_predicted", &[("path", &netplan)]),
            (false, true) => tf("nm.storage_keyfile_predicted", &[("dir", KEYFILE_DIR)]),
            (false, false) => tf(
                "nm.storage_predicted_either",
                &[("netplan", &netplan), ("keyfile_dir", KEYFILE_DIR)],
            ),
        }
    }

    /// 공통 모델의 영구 라우트 목록 (Windows 모양: IPv4 + 게이트웨이).
    ///
    /// 디스크에 저장된 프로필만 넣는다 (메모리 전용·외부 연결의 라우트는 재부팅 뒤 남지 않는다).
    /// IPv6 와 on-link 라우트는 이 모양에 담을 수 없으므로 빠진다. 전부 보려면 `profiles` 를 쓴다.
    pub fn persistent_routes(&self) -> Vec<PersistentRoute> {
        let mut out: Vec<PersistentRoute> = self
            .profiles
            .iter()
            .filter(|p| !p.unsaved && !p.is_external())
            .flat_map(|p| p.routes.iter().filter_map(|r| to_persistent(p, r)))
            .collect();
        out.sort_by_key(|r| (r.dest, r.mask, r.gateway));
        out
    }

    /// [`PersistentRoute::value_name`] 이 가리키는 프로필과 항목.
    pub fn resolve(&self, value_name: &str) -> Option<(&NmProfile, &NmRoute)> {
        let (uuid, identity) = parse_value_name(value_name)?;
        let profile = self.profile_by_uuid(uuid)?;
        let route = profile.routes.iter().find(|r| r.identity() == identity)?;
        Some((profile, route))
    }
}

/// `nm|<uuid>|<identity>`
pub fn value_name(profile: &NmProfile, route: &NmRoute) -> String {
    format!("nm|{}|{}", profile.uuid, route.identity())
}

fn parse_value_name(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix("nm|")?.split_once('|')
}

/// NM 항목을 공통 모델로 바꾼다. IPv4 + 게이트웨이가 아니면 `None`.
fn to_persistent(profile: &NmProfile, route: &NmRoute) -> Option<PersistentRoute> {
    let (IpAddr::V4(dest), Some(IpAddr::V4(gateway))) = (route.dest, route.next_hop) else {
        return None;
    };
    Some(PersistentRoute {
        dest,
        mask: prefix_to_mask_v4(route.prefix),
        gateway,
        // Windows 의 -1 처럼 "기본값". u32 가 i32 를 넘는 일은 실제로 없지만 넘으면 기본값으로 보인다.
        metric: route
            .metric
            .and_then(|m| i32::try_from(m).ok())
            .unwrap_or(-1),
        value_name: value_name(profile, route),
    })
}

// ---------------------------------------------------------------------------
// 설정 사전 변환 (순수 함수)
// ---------------------------------------------------------------------------

fn section_name(ipv4: bool) -> &'static str {
    if ipv4 { "ipv4" } else { "ipv6" }
}

fn family_text(ipv4: bool) -> &'static str {
    if ipv4 { text::IPV4 } else { text::IPV6 }
}

/// variant 안의 variant 를 벗긴다.
fn unwrap_variant<'a, 'v>(v: &'a Value<'v>) -> &'a Value<'v> {
    match v {
        Value::Value(inner) => unwrap_variant(inner),
        other => other,
    }
}

fn str_of(v: &Value) -> Option<String> {
    match unwrap_variant(v) {
        Value::Str(s) => Some(s.as_str().to_owned()),
        _ => None,
    }
}

fn u32_of(v: &Value) -> Option<u32> {
    match unwrap_variant(v) {
        Value::U32(n) => Some(*n),
        Value::U8(n) => Some(u32::from(*n)),
        Value::U16(n) => Some(u32::from(*n)),
        Value::I32(n) => u32::try_from(*n).ok(),
        Value::U64(n) => u32::try_from(*n).ok(),
        Value::I64(n) => u32::try_from(*n).ok(),
        _ => None,
    }
}

fn bool_of(v: &Value) -> Option<bool> {
    match unwrap_variant(v) {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

/// 속성 값을 보이는 문자열로.
fn value_text(v: &Value) -> String {
    match unwrap_variant(v) {
        Value::Str(s) => s.as_str().to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::U8(n) => n.to_string(),
        Value::U16(n) => n.to_string(),
        Value::U32(n) => n.to_string(),
        Value::U64(n) => n.to_string(),
        Value::I16(n) => n.to_string(),
        Value::I32(n) => n.to_string(),
        Value::I64(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// 섹션의 `route-data` 를 항목별 사전으로 꺼낸다 (없으면 빈 목록).
fn raw_route_data(section: &HashMap<String, OwnedValue>) -> Result<Vec<RawEntry>, String> {
    let Some(value) = section.get("route-data") else {
        return Ok(Vec::new());
    };
    let bad = || t("nm.route_data_invalid").to_owned();
    let Value::Array(array) = unwrap_variant(value) else {
        return Err(bad());
    };
    array
        .inner()
        .iter()
        .map(|element| {
            let Value::Dict(dict) = unwrap_variant(element) else {
                return Err(bad());
            };
            dict.iter()
                .map(|(k, v)| {
                    let key = str_of(k).ok_or_else(bad)?;
                    let value = unwrap_variant(v).try_clone().map_err(|_| bad())?;
                    Ok((key, OwnedValue::try_from(value).map_err(|_| bad())?))
                })
                .collect()
        })
        .collect()
}

fn raw_to_value(entries: Vec<RawEntry>) -> Result<OwnedValue, String> {
    OwnedValue::try_from(Value::from(entries))
        .map_err(|e| tf("nm.route_data_build_failed", &[("error", &e.to_string())]))
}

/// 프로필 설정의 라우트 (IPv4 다음 IPv6). 해석할 수 없는 항목은 건너뛴다.
pub fn routes_of(settings: &Settings) -> Vec<NmRoute> {
    [true, false]
        .into_iter()
        .filter_map(|ipv4| settings.get(section_name(ipv4)))
        .filter_map(|section| raw_route_data(section).ok())
        .flatten()
        .filter_map(|raw| NmRoute::from_raw(&raw))
        .collect()
}

/// `Update2` 에 보낼 설정을 만든다.
///
/// - `remove` 의 각 항목과 정확히 같은 항목(속성까지)을 하나씩 뺀다. 없으면 오류.
/// - `replace_same_target` 이면 `add` 와 대상·다음 홉·테이블이 같은 기존 항목을 모두 뺀다 (Windows 의 교체 규칙).
/// - `add` 를 끝에 붙인다. 대상·다음 홉·메트릭·테이블까지 같은 항목이 남아 있으면 오류.
/// - `route-data` 밖의 키는 그대로 둔다. 다만 두 계열 모두 구식 `routes` 를 빼고, `address-data` 가 있으면
///   구식 `addresses` 도 뺀다 (둘 다 보내면 NM 이 구식 키를 써서 새 키의 속성을 잃는다).
pub fn edit_route_data(
    mut settings: Settings,
    remove: &[NmRoute],
    add: &[NmRoute],
    replace_same_target: bool,
) -> Result<Settings, String> {
    if let Some(r) = add.iter().find(|r| !r.attrs.is_empty()) {
        return Err(tf("nm.attrs_not_addable", &[("target", &r.dest_text())]));
    }
    for ipv4 in [true, false] {
        let removes: Vec<&NmRoute> = remove.iter().filter(|r| r.is_ipv4() == ipv4).collect();
        let adds: Vec<&NmRoute> = add.iter().filter(|r| r.is_ipv4() == ipv4).collect();
        let Some(section) = settings.get_mut(section_name(ipv4)) else {
            if !removes.is_empty() || !adds.is_empty() {
                return Err(tf("nm.no_family_section", &[("family", family_text(ipv4))]));
            }
            continue;
        };
        drop_legacy_keys(section);
        if removes.is_empty() && adds.is_empty() {
            continue;
        }
        if !adds.is_empty() {
            let method = section.get("method").and_then(|v| str_of(v));
            if let Some(m @ ("disabled" | "ignore")) = method.as_deref() {
                return Err(tf(
                    "nm.family_disabled",
                    &[("family", family_text(ipv4)), ("method", m)],
                ));
            }
        }
        let mut entries = raw_route_data(section)?;
        for target in removes {
            let pos = entries
                .iter()
                .position(|raw| NmRoute::from_raw(raw).as_ref() == Some(target))
                .ok_or_else(|| {
                    tf(
                        "nm.remove_not_in_profile",
                        &[("target", &target.dest_text())],
                    )
                })?;
            entries.remove(pos);
        }
        for new in adds {
            if replace_same_target {
                entries.retain(|raw| !NmRoute::from_raw(raw).is_some_and(|r| r.same_target(new)));
            }
            if entries
                .iter()
                .any(|raw| NmRoute::from_raw(raw).is_some_and(|r| r.same_key(new)))
            {
                return Err(tf(
                    "nm.duplicate_in_profile",
                    &[
                        ("target", &new.dest_text()),
                        ("gateway", &new.next_hop_text()),
                        ("metric", &new.metric_text()),
                    ],
                ));
            }
            entries.push(new.to_raw());
        }
        section.insert("route-data".to_owned(), raw_to_value(entries)?);
    }
    Ok(settings)
}

fn drop_legacy_keys(section: &mut HashMap<String, OwnedValue>) {
    section.remove("routes");
    if section.contains_key("address-data") {
        section.remove("addresses");
    }
}

// ---------------------------------------------------------------------------
// 오류 문구
// ---------------------------------------------------------------------------

/// D-Bus 오류 이름(끝부분)과 NM 의 원문으로 화면 문구를 만든다 (순수 함수). `op` 는 작업 이름(이미 화면 언어).
///
/// 인증 거부(인증 창을 닫은 경우 포함)는 pkexec 취소와 같은 인증 취소 종류다 (경고색, PM 답 2).
pub fn error_text(op: &str, name: Option<&str>, detail: &str) -> Error {
    let short = name.map(|n| n.rsplit('.').next().unwrap_or(n));
    let mut canceled = false;
    let reason = match short {
        Some(
            "NotAuthorized" | "PermissionDenied" | "AccessDenied" | "AuthFailed" | "NotAllowed",
        ) => {
            canceled = true;
            t("nm.err_not_authorized").to_owned()
        }
        Some(
            "MissingSetting" | "MissingProperty" | "InvalidSetting" | "InvalidProperty"
            | "InvalidConnection" | "SettingNotFound" | "PropertyNotFound" | "InvalidArguments"
            | "InvalidArgument",
        ) => tf("nm.err_invalid_setting", &[("detail", detail)]),
        Some("ReadOnlyConnection") => t("nm.err_read_only").to_owned(),
        Some("VersionIdMismatch") => t("nm.err_version_mismatch").to_owned(),
        Some("UnknownConnection" | "UnknownObject" | "UnknownMethod" | "UnknownDevice") => {
            t("nm.err_unknown").to_owned()
        }
        Some("NotActive" | "ConnectionNotActive") => t("nm.err_not_active").to_owned(),
        Some("IncompatibleConnection") => tf("nm.err_incompatible", &[("detail", detail)]),
        Some("ServiceUnknown" | "NameHasNoOwner" | "Disconnected") => {
            t("nm.err_not_running").to_owned()
        }
        Some("NoReply" | "Timeout" | "TimedOut") => t("nm.err_no_reply").to_owned(),
        _ => match name {
            Some(n) => format!("{detail} ({n})"),
            None => detail.to_owned(),
        },
    };
    let message = tf("error.op_failed", &[("op", op), ("reason", &reason)]);
    if canceled {
        Error::canceled(message)
    } else {
        Error::failed(message)
    }
}

/// "{작업} 실패 · {이유}" (`op_key` 는 작업 이름의 사전 키).
fn op_failed(op_key: &str, reason: &str) -> Error {
    Error::failed(tf(
        "error.op_failed",
        &[("op", t(op_key)), ("reason", reason)],
    ))
}

fn dbus_error(op: &str, e: &zbus::Error) -> Error {
    use zbus::DBusError as _;
    match e {
        zbus::Error::MethodError(name, detail, _) => {
            error_text(op, Some(name.as_str()), detail.as_deref().unwrap_or(""))
        }
        zbus::Error::FDO(fdo) => error_text(
            op,
            Some(fdo.name().as_str()),
            fdo.description().unwrap_or(""),
        ),
        zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut => {
            error_text(op, Some("Timeout"), &io.to_string())
        }
        other => error_text(op, None, &other.to_string()),
    }
}

fn fdo_error(op: &str, e: zbus::fdo::Error) -> Error {
    dbus_error(op, &zbus::Error::FDO(Box::new(e)))
}

// ---------------------------------------------------------------------------
// D-Bus 호출
// ---------------------------------------------------------------------------

fn connect(timeout: Duration) -> Result<Connection, Error> {
    zbus::blocking::connection::Builder::system()
        .and_then(|b| b.method_timeout(timeout).build())
        .map_err(|e| dbus_error(t("op.dbus_connect"), &e))
}

fn nm_running(conn: &Connection) -> bool {
    let Ok(name) = BusName::try_from(NM_BUS) else {
        return false;
    };
    DBusProxy::new(conn)
        .and_then(|p| p.name_has_owner(name).map_err(zbus::Error::from))
        .unwrap_or(false)
}

fn proxy<'a>(
    conn: &Connection,
    path: &'a str,
    iface: &'a str,
) -> zbus::Result<zbus::blocking::Proxy<'a>> {
    zbus::blocking::proxy::Builder::new(conn)
        .destination(NM_BUS)?
        .path(path)?
        .interface(iface)?
        .cache_properties(CacheProperties::No)
        .build()
}

fn props(conn: &Connection, path: &str, iface: &str) -> Result<HashMap<String, OwnedValue>, Error> {
    let op = t("op.nm_read");
    let p = zbus::blocking::proxy::Builder::<PropertiesProxy>::new(conn)
        .destination(NM_BUS)
        .and_then(|b| b.path(path))
        .and_then(|b| b.cache_properties(CacheProperties::No).build())
        .map_err(|e| dbus_error(op, &e))?;
    let iface = InterfaceName::try_from(iface).map_err(|e| dbus_error(op, &e.into()))?;
    p.get_all(iface).map_err(|e| fdo_error(op, e))
}

fn path_of(v: Option<&OwnedValue>) -> Option<String> {
    match unwrap_variant(v?) {
        Value::ObjectPath(p) if p.as_str() != "/" => Some(p.as_str().to_owned()),
        _ => None,
    }
}

fn paths_of(v: Option<&OwnedValue>) -> Vec<String> {
    match v.map(|v| unwrap_variant(v)) {
        Some(Value::Array(a)) => a
            .inner()
            .iter()
            .filter_map(|e| match unwrap_variant(e) {
                Value::ObjectPath(p) => Some(p.as_str().to_owned()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `/sys/class/net/*/ifindex` 로 이름 → 번호.
fn ifindex_map() -> HashMap<String, u32> {
    let Ok(dir) = std::fs::read_dir("/sys/class/net") else {
        return HashMap::new();
    };
    dir.flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let index = std::fs::read_to_string(e.path().join("ifindex")).ok()?;
            Some((name, index.trim().parse().ok()?))
        })
        .collect()
}

/// NetworkManager 가 시스템 버스에서 돌고 있는가.
pub fn available() -> bool {
    connect(READ_TIMEOUT).is_ok_and(|c| nm_running(&c))
}

/// 장치를 NM 이 관리하는가 (D-Bus 를 바로 부른다). NM 이 없거나 NM 이 모르는 장치면 `None`.
/// 화면은 매 프레임 묻기 때문에 이것 대신 들고 있는 스냅숏의 [`NmSnapshot::managed`] 를 쓴다
/// (`super::device_managed_by_nm`). 이것은 컨테이너 시험이 쓴다.
#[allow(dead_code)]
pub fn device_managed_by_nm(ifindex: u32) -> Option<bool> {
    let conn = connect(READ_TIMEOUT).ok()?;
    if !nm_running(&conn) {
        return None;
    }
    load_devices(&conn)
        .ok()?
        .iter()
        .find(|d| d.ifindex == Some(ifindex))
        .map(|d| d.managed)
}

fn load_devices(conn: &Connection) -> Result<Vec<NmDevice>, Error> {
    let op = t("op.nm_read_devices");
    let paths: Vec<OwnedObjectPath> = proxy(conn, NM_PATH, NM_IFACE)
        .and_then(|p| p.call("GetDevices", &()))
        .map_err(|e| dbus_error(op, &e))?;
    let indexes = ifindex_map();
    let mut devices = Vec::new();
    for path in paths {
        // 그사이 사라진 장치는 건너뛴다.
        let Ok(p) = props(conn, path.as_str(), DEVICE_IFACE) else {
            continue;
        };
        let iface = p
            .get("IpInterface")
            .and_then(|v| str_of(v))
            .filter(|s| !s.is_empty())
            .or_else(|| p.get("Interface").and_then(|v| str_of(v)))
            .unwrap_or_default();
        let active_profile = match path_of(p.get("ActiveConnection")) {
            Some(ac) => props(conn, &ac, ACTIVE_IFACE)
                .ok()
                .and_then(|a| path_of(a.get("Connection"))),
            None => None,
        };
        devices.push(NmDevice {
            path: path.as_str().to_owned(),
            ifindex: indexes.get(&iface).copied(),
            managed: p.get("Managed").and_then(|v| bool_of(v)).unwrap_or(false),
            state: p.get("State").and_then(|v| u32_of(v)).unwrap_or(0),
            active_profile,
            available_profiles: paths_of(p.get("AvailableConnections")),
            iface,
        });
    }
    Ok(devices)
}

fn get_settings(conn: &Connection, path: &str) -> zbus::Result<Settings> {
    proxy(conn, path, CONN_IFACE)?.call("GetSettings", &())
}

fn load_profiles(conn: &Connection, devices: &[NmDevice]) -> Result<Vec<NmProfile>, Error> {
    let op = t("op.nm_read_profiles");
    let paths: Vec<OwnedObjectPath> = proxy(conn, SETTINGS_PATH, SETTINGS_IFACE)
        .and_then(|p| p.call("ListConnections", &()))
        .map_err(|e| dbus_error(op, &e))?;
    let mut profiles = Vec::new();
    for path in paths {
        let path = path.as_str();
        // 그사이 지워진 프로필은 건너뛴다.
        let (Ok(settings), Ok(p)) = (get_settings(conn, path), props(conn, path, CONN_IFACE))
        else {
            continue;
        };
        let conn_str = |key: &str| {
            settings
                .get("connection")
                .and_then(|c| c.get(key))
                .and_then(|v| str_of(v))
                .unwrap_or_default()
        };
        let uuid = conn_str("uuid");
        let unsaved = p.get("Unsaved").and_then(|v| bool_of(v)).unwrap_or(false);
        let filename = p
            .get("Filename")
            .and_then(|v| str_of(v))
            .unwrap_or_default();
        profiles.push(NmProfile {
            path: path.to_owned(),
            id: conn_str("id"),
            kind: conn_str("type"),
            flags: p.get("Flags").and_then(|v| u32_of(v)).unwrap_or(0),
            storage: storage_of(unsaved, &filename, &uuid, Path::exists),
            unsaved,
            filename,
            routes: routes_of(&settings),
            active_on: devices
                .iter()
                .filter(|d| d.active_profile.as_deref() == Some(path))
                .map(|d| d.iface.clone())
                .collect(),
            uuid,
        });
    }
    Ok(profiles)
}

/// `/etc/netplan/90-NM-*.yaml` 이 하나라도 있는가 (디렉터리는 일반 사용자도 읽을 수 있다. 파일 내용은 읽지 않는다).
fn netplan_nm_yaml_exists() -> bool {
    std::fs::read_dir("/etc/netplan").is_ok_and(|dir| {
        dir.flatten().any(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("90-NM-") && n.ends_with(".yaml"))
        })
    })
}

/// 장치와 프로필을 모두 읽는다 (권한 필요 없음).
pub fn snapshot() -> Result<NmSnapshot, Error> {
    let conn = connect(READ_TIMEOUT)?;
    if !nm_running(&conn) {
        return Err(op_failed("op.nm_read", t("nm.err_not_running")));
    }
    let devices = load_devices(&conn)?;
    let profiles = load_profiles(&conn, &devices)?;
    Ok(NmSnapshot {
        devices,
        profiles,
        netplan_nm_yaml: netplan_nm_yaml_exists(),
    })
}

/// 프로필 `uuid` 의 라우트를 고쳐 저장하고(`Update2`), 그 프로필이 활성인 장치에 바로 적용한다(`Reapply`).
///
/// - 디스크에 저장한다 (`TO_DISK`). 메모리 전용 프로필이면 이때 디스크에 새 프로필이 생긴다
///   (Ubuntu: `/etc/netplan/90-NM-<uuid>.yaml`). 단 메모리 전용 프로필에서 **지우기만** 할 때는
///   메모리에만 반영한다 (지우려고 파일을 만들지 않는다).
/// - 외부 연결(`FLAG_EXTERNAL`)은 거부한다: 저장하면 NM 이 장치를 내리고 주소·라우트를 지운다(실측).
/// - Reapply 는 그 장치에서 프로필에 없는 라우트(netlink 로 "지금만" 넣은 것)도 지운다 (docs/LINUX.md 6절).
pub fn update_routes(
    uuid: &str,
    remove: &[NmRoute],
    add: &[NmRoute],
    replace_same_target: bool,
) -> Result<EditOutcome, Error> {
    let op = t(if add.is_empty() {
        "op.persistent_delete"
    } else {
        "op.persistent_save"
    });
    let conn = connect(WRITE_TIMEOUT)?;
    let path: OwnedObjectPath = proxy(&conn, SETTINGS_PATH, SETTINGS_IFACE)
        .and_then(|p| p.call("GetConnectionByUuid", &(uuid,)))
        .map_err(|e| dbus_error(op, &e))?;
    let path = path.as_str().to_owned();
    let p = props(&conn, &path, CONN_IFACE)?;
    let flags = p.get("Flags").and_then(|v| u32_of(v)).unwrap_or(0);
    let unsaved = p.get("Unsaved").and_then(|v| bool_of(v)).unwrap_or(false);
    let failed =
        |reason: &str| Error::failed(tf("error.op_failed", &[("op", op), ("reason", reason)]));
    if flags & FLAG_EXTERNAL != 0 {
        return Err(failed(t("nm.external_refused")));
    }
    let settings = get_settings(&conn, &path).map_err(|e| dbus_error(op, &e))?;
    let new = edit_route_data(settings, remove, add, replace_same_target)
        .map_err(|e| failed(e.as_str()))?;
    let to_disk = !(unsaved && add.is_empty());
    let update_flags = if to_disk {
        UPDATE2_TO_DISK
    } else {
        UPDATE2_IN_MEMORY
    };
    let args: HashMap<&str, Value> = HashMap::new();
    proxy(&conn, &path, CONN_IFACE)
        .and_then(|p| {
            p.call_with_flags::<_, _, HashMap<String, OwnedValue>>(
                "Update2",
                MethodFlags::AllowInteractiveAuth.into(),
                &(new, update_flags, args),
            )
        })
        .map_err(|e| dbus_error(op, &e))?;

    let mut outcome = EditOutcome {
        saved_to_disk: to_disk,
        created_file: to_disk && unsaved,
        reapplied: Vec::new(),
    };
    // 프로필은 이미 저장했다: "NetworkManager 프로필에 저장했습니다 · {오류}".
    let saved_but = |e: Error| e.map(|m| tf("nm.profile_saved_but", &[("error", m)]));
    let devices = load_devices(&conn).map_err(saved_but)?;
    for dev in devices
        .iter()
        .filter(|d| d.active_profile.as_deref() == Some(path.as_str()))
    {
        let empty: Settings = HashMap::new();
        proxy(&conn, &dev.path, DEVICE_IFACE)
            .and_then(|p| {
                p.call_with_flags::<_, _, ()>(
                    "Reapply",
                    MethodFlags::AllowInteractiveAuth.into(),
                    &(empty, 0u64, 0u32),
                )
            })
            .map_err(|e| {
                saved_but(dbus_error(
                    &tf("op.apply_now", &[("interface", &dev.iface)]),
                    &e,
                ))
            })?;
        outcome.reapplied.push(dev.iface.clone());
    }
    Ok(outcome)
}

/// 장치 `ifindex` 의 활성 프로필에 라우트 하나를 넣는다 ([`NmSnapshot::plan_add`] 가 고르는 프로필).
/// `replace_same_target` 이면 대상·게이트웨이·테이블이 같은 기존 항목을 바꾼다.
pub fn add_route(
    ifindex: u32,
    route: &NmRoute,
    replace_same_target: bool,
) -> Result<EditOutcome, Error> {
    let plan = snapshot()?
        .plan_add(ifindex)
        .map_err(|e| op_failed("op.persistent_save", &e))?;
    update_routes(
        &plan.profile.uuid,
        &[],
        std::slice::from_ref(route),
        replace_same_target,
    )
}

/// 프로필 `uuid` 에서 정확히 그 항목 하나를 지운다.
pub fn delete_route(uuid: &str, route: &NmRoute) -> Result<EditOutcome, Error> {
    update_routes(uuid, std::slice::from_ref(route), &[], false)
}

#[cfg(test)]
mod container_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use zbus::zvariant::serialized::Context;
    use zbus::zvariant::{LE, to_bytes};

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn sv(entries: &[(&str, Value<'static>)]) -> HashMap<String, OwnedValue> {
        entries
            .iter()
            .map(|(k, v)| {
                (
                    (*k).to_owned(),
                    OwnedValue::try_from(v.try_clone().unwrap()).unwrap(),
                )
            })
            .collect()
    }

    fn rd_entry(
        dest: &str,
        prefix: u32,
        nh: Option<&str>,
        metric: Option<u32>,
        extra: &[(&str, Value<'static>)],
    ) -> HashMap<String, Value<'static>> {
        let mut m: HashMap<String, Value<'static>> = HashMap::new();
        m.insert("dest".into(), Value::from(dest.to_owned()));
        m.insert("prefix".into(), Value::from(prefix));
        if let Some(nh) = nh {
            m.insert("next-hop".into(), Value::from(nh.to_owned()));
        }
        if let Some(metric) = metric {
            m.insert("metric".into(), Value::from(metric));
        }
        for (k, v) in extra {
            m.insert((*k).to_owned(), v.try_clone().unwrap());
        }
        m
    }

    /// D-Bus 직렬화를 한 번 거친다. GetSettings 가 돌려주는 모양과 같아진다.
    fn wire(settings: &Settings) -> Settings {
        let ctxt = Context::new_dbus(LE, 0);
        let data = to_bytes(ctxt, settings).expect("serialize");
        data.deserialize::<Settings>().expect("deserialize").0
    }

    /// NM 1.46 의 GetSettings 와 같은 모양 (구식 addresses/routes 포함, ipv6 라우트에 table 속성).
    fn sample() -> Settings {
        let mut s = Settings::new();
        s.insert(
            "connection".into(),
            sv(&[
                ("id", Value::from("rwp1")),
                ("uuid", Value::from("956f7b87-809c-473f-bb51-a11be89bc615")),
                ("type", Value::from("dummy")),
                ("interface-name", Value::from("rwp1")),
                ("permissions", Value::from(Vec::<String>::new())),
                ("timestamp", Value::from(1_795_952_497u64)),
            ]),
        );
        s.insert(
            "ipv4".into(),
            sv(&[
                ("method", Value::from("manual")),
                ("gateway", Value::from("10.123.1.254")),
                (
                    "address-data",
                    Value::from(vec![HashMap::from([
                        ("address".to_owned(), Value::from("10.123.1.1".to_owned())),
                        ("prefix".to_owned(), Value::from(24u32)),
                    ])]),
                ),
                ("addresses", Value::from(vec![vec![16_939_786u32, 24, 0]])),
                (
                    "route-data",
                    Value::from(vec![rd_entry(
                        "10.200.1.0",
                        24,
                        Some("10.123.1.254"),
                        Some(77),
                        &[],
                    )]),
                ),
                (
                    "routes",
                    Value::from(vec![vec![116_746u32, 24, 4_261_509_898, 77]]),
                ),
            ]),
        );
        s.insert(
            "ipv6".into(),
            sv(&[
                ("method", Value::from("manual")),
                (
                    "route-data",
                    Value::from(vec![rd_entry(
                        "fd00:211::",
                        64,
                        Some("fd00:123:11::fe"),
                        Some(9),
                        &[
                            ("table", Value::from(100u32)),
                            ("onlink", Value::from(true)),
                        ],
                    )]),
                ),
                ("routes", Value::from(Vec::<u32>::new())),
            ]),
        );
        s.insert("proxy".into(), HashMap::new());
        wire(&s)
    }

    fn keys(s: &Settings, section: &str) -> Vec<String> {
        let mut k: Vec<String> = s[section].keys().cloned().collect();
        k.sort();
        k
    }

    #[test]
    fn parses_route_data() {
        let routes = routes_of(&sample());
        assert_eq!(routes.len(), 2);
        assert_eq!(
            routes[0],
            NmRoute {
                dest: ip("10.200.1.0"),
                prefix: 24,
                next_hop: Some(ip("10.123.1.254")),
                metric: Some(77),
                table: None,
                attrs: vec![],
            }
        );
        assert_eq!(routes[1].dest, ip("fd00:211::"));
        assert_eq!(routes[1].table, Some(100));
        assert_eq!(
            routes[1].attrs,
            vec![("onlink".to_owned(), "true".to_owned())]
        );
        assert_eq!(
            routes[1].identity(),
            "fd00:211::/64|fd00:123:11::fe|9|100|onlink=true"
        );
    }

    #[test]
    fn add_keeps_other_keys_and_drops_legacy() {
        let before = sample();
        let new = NmRoute::new(ip("10.201.0.0"), 16, Some(ip("10.123.1.253")), Some(55));
        let after =
            wire(&edit_route_data(before.clone(), &[], std::slice::from_ref(&new), false).unwrap());

        // 구식 키만 빠지고 나머지는 그대로.
        assert_eq!(
            keys(&after, "ipv4"),
            ["address-data", "gateway", "method", "route-data"]
        );
        assert_eq!(keys(&after, "ipv6"), ["method", "route-data"]);
        assert_eq!(keys(&after, "connection"), keys(&before, "connection"));
        assert!(after.contains_key("proxy"));
        for key in ["address-data", "gateway", "method"] {
            assert_eq!(after["ipv4"][key], before["ipv4"][key], "ipv4.{key}");
        }
        for key in [
            "id",
            "uuid",
            "type",
            "interface-name",
            "permissions",
            "timestamp",
        ] {
            assert_eq!(
                after["connection"][key], before["connection"][key],
                "connection.{key}"
            );
        }
        // 손대지 않은 계열(IPv6)의 route-data 는 속성까지 그대로.
        assert_eq!(after["ipv6"]["route-data"], before["ipv6"]["route-data"]);

        let routes = routes_of(&after);
        assert_eq!(routes.len(), 3);
        assert_eq!(routes[0].dest, ip("10.200.1.0"));
        assert_eq!(routes[1], new);
        assert_eq!(routes[2].table, Some(100));
    }

    #[test]
    fn wire_signature_is_a_sa_sv() {
        let new = NmRoute::new(ip("fd00:300::"), 64, None, None);
        let after = edit_route_data(sample(), &[], std::slice::from_ref(&new), false).unwrap();
        let ctxt = Context::new_dbus(LE, 0);
        let data = to_bytes(ctxt, &after).unwrap();
        // 직렬화 서명이 NM 이 받는 모양이어야 한다.
        use zbus::zvariant::Type as _;
        assert_eq!(Settings::SIGNATURE.to_string(), "a{sa{sv}}");
        // route-data 원소는 a{sv} 이고, 값이 variant 안에 variant 로 두 번 싸이지 않는다.
        let back = data.deserialize::<Settings>().unwrap().0;
        let Value::Array(a) = &*back["ipv6"]["route-data"] else {
            panic!("route-data 가 배열이 아님");
        };
        assert_eq!(a.element_signature().to_string(), "a{sv}");
        let last = raw_route_data(&back["ipv6"]).unwrap().pop().unwrap();
        assert!(matches!(&*last["dest"], Value::Str(_)));
        assert!(matches!(&*last["prefix"], Value::U32(64)));
        assert!(
            !last.contains_key("next-hop"),
            "on-link 은 next-hop 을 쓰지 않는다"
        );
        assert!(
            !last.contains_key("metric"),
            "메트릭 생략은 metric 을 쓰지 않는다"
        );
        assert_eq!(routes_of(&back).last(), Some(&new));
    }

    #[test]
    fn remove_exactly_one_entry() {
        let s = sample();
        let routes = routes_of(&s);
        // IPv6 항목(속성 있음)을 정확히 지운다.
        let after = wire(&edit_route_data(s, &[routes[1].clone()], &[], false).unwrap());
        let left = routes_of(&after);
        assert_eq!(left, vec![routes[0].clone()]);
        assert!(!after["ipv6"].contains_key("routes"));

        // 속성이 다르면 같은 항목이 아니다.
        let mut other = routes[1].clone();
        other.attrs.clear();
        assert!(edit_route_data(sample(), &[other], &[], false).is_err());

        // 같은 항목이 둘이면 하나만 지운다.
        let dup = NmRoute::new(ip("10.9.0.0"), 16, Some(ip("10.123.1.9")), Some(1));
        let mut s = sample();
        let section = s.get_mut("ipv4").unwrap();
        let mut raw = raw_route_data(section).unwrap();
        raw.push(dup.to_raw());
        raw.push(dup.to_raw());
        section.insert("route-data".into(), raw_to_value(raw).unwrap());
        let after = edit_route_data(wire(&s), std::slice::from_ref(&dup), &[], false).unwrap();
        assert_eq!(routes_of(&after).iter().filter(|r| **r == dup).count(), 1);
    }

    #[test]
    fn add_replace_and_duplicate_rules() {
        let same_target = NmRoute::new(ip("10.200.1.0"), 24, Some(ip("10.123.1.254")), Some(5));
        // 교체하지 않으면 메트릭만 다른 항목이 함께 남는다.
        let both =
            edit_route_data(sample(), &[], std::slice::from_ref(&same_target), false).unwrap();
        assert_eq!(routes_of(&both).iter().filter(|r| r.is_ipv4()).count(), 2);
        // 교체하면 대상·게이트웨이가 같은 기존 항목이 빠진다.
        let replaced =
            edit_route_data(sample(), &[], std::slice::from_ref(&same_target), true).unwrap();
        let v4: Vec<NmRoute> = routes_of(&replaced)
            .into_iter()
            .filter(|r| r.is_ipv4())
            .collect();
        assert_eq!(v4, vec![same_target]);
        // 완전히 같은 항목은 거부한다.
        let exact = NmRoute::new(ip("10.200.1.0"), 24, Some(ip("10.123.1.254")), Some(77));
        assert!(
            edit_route_data(sample(), &[], &[exact], false)
                .unwrap_err()
                .contains("이미")
        );
        // 속성이 있는 항목은 추가하지 않는다.
        let mut with_attr = NmRoute::new(ip("10.1.0.0"), 16, None, None);
        with_attr.attrs.push(("onlink".into(), "true".into()));
        assert!(edit_route_data(sample(), &[], &[with_attr], false).is_err());
    }

    #[test]
    fn add_refuses_disabled_family_and_missing_section() {
        let mut s = sample();
        s.get_mut("ipv6").unwrap().insert(
            "method".into(),
            OwnedValue::try_from(Value::from("disabled")).unwrap(),
        );
        let v6 = NmRoute::new(ip("fd00:1::"), 64, None, Some(1));
        let err = edit_route_data(s.clone(), &[], std::slice::from_ref(&v6), false).unwrap_err();
        assert!(err.contains("method=disabled"), "{err}");
        // IPv4 추가는 된다.
        let v4 = NmRoute::new(ip("10.1.0.0"), 16, None, Some(1));
        assert!(edit_route_data(s.clone(), &[], &[v4], false).is_ok());
        s.remove("ipv6");
        assert!(
            edit_route_data(s, &[], &[v6], false)
                .unwrap_err()
                .contains("IPv6 설정이 없습니다")
        );
    }

    #[test]
    fn no_route_data_key_yet() {
        // route-data 가 아예 없는 섹션에도 넣을 수 있다.
        let mut s = sample();
        s.get_mut("ipv4").unwrap().remove("route-data");
        let new = NmRoute::new(ip("10.5.0.0"), 16, Some(ip("10.123.1.5")), Some(3));
        let after = wire(&edit_route_data(s, &[], std::slice::from_ref(&new), false).unwrap());
        assert_eq!(routes_of(&after).first(), Some(&new));
    }

    #[test]
    fn storage_paths() {
        let uuid = "956f7b87-809c-473f-bb51-a11be89bc615";
        let yes = |_: &Path| true;
        let no = |_: &Path| false;
        assert_eq!(
            storage_of(
                true,
                "/run/NetworkManager/system-connections/rwp2.nmconnection",
                uuid,
                yes
            ),
            ProfileStorage::Memory
        );
        assert_eq!(storage_of(false, "", uuid, yes), ProfileStorage::Memory);
        let netplan = storage_of(
            false,
            "/run/NetworkManager/system-connections/netplan-rwp1.nmconnection",
            uuid,
            yes,
        );
        assert_eq!(
            netplan,
            ProfileStorage::Netplan {
                yaml: Some(PathBuf::from(format!("/etc/netplan/90-NM-{uuid}.yaml"))),
                generated: PathBuf::from(
                    "/run/NetworkManager/system-connections/netplan-rwp1.nmconnection"
                ),
            }
        );
        assert_eq!(
            netplan.text(),
            format!("/etc/netplan/90-NM-{uuid}.yaml (netplan)")
        );
        // 사용자가 쓴 netplan YAML 에서 온 프로필 (90-NM-<uuid>.yaml 이 없음).
        assert!(matches!(
            storage_of(
                false,
                "/run/NetworkManager/system-connections/netplan-enp1s0.nmconnection",
                uuid,
                no
            ),
            ProfileStorage::Netplan { yaml: None, .. }
        ));
        assert_eq!(
            storage_of(
                false,
                "/etc/NetworkManager/system-connections/office.nmconnection",
                uuid,
                yes
            ),
            ProfileStorage::File(PathBuf::from(
                "/etc/NetworkManager/system-connections/office.nmconnection"
            ))
        );
    }

    #[test]
    fn error_texts() {
        let denied = error_text(
            "영구 라우트 저장",
            Some("org.freedesktop.NetworkManager.Settings.PermissionDenied"),
            "Insufficient privileges",
        );
        assert!(
            denied.starts_with("영구 라우트 저장 실패 · 권한이 없습니다"),
            "{denied}"
        );
        // 인증 거부(인증 창 취소 포함)는 pkexec 취소와 같은 종류다 (경고색).
        assert!(denied.is_auth_canceled());
        assert_eq!(
            error_text(
                "x",
                Some("org.freedesktop.PolicyKit1.Error.NotAuthorized"),
                ""
            ),
            error_text(
                "x",
                Some("org.freedesktop.NetworkManager.PermissionDenied"),
                ""
            )
        );
        let missing = error_text(
            "영구 라우트 저장",
            Some("org.freedesktop.NetworkManager.Settings.Connection.MissingSetting"),
            "connection: setting required",
        );
        assert!(
            missing.contains("받아들이지 않았습니다")
                && missing.contains("connection: setting required"),
            "{missing}"
        );
        assert!(
            error_text(
                "x",
                Some("org.freedesktop.NetworkManager.Settings.Connection.InvalidProperty"),
                "ipv4.route-data: bad"
            )
            .contains("ipv4.route-data: bad")
        );
        assert!(
            error_text(
                "x",
                Some("org.freedesktop.NetworkManager.Device.NotActive"),
                ""
            )
            .contains("활성 연결이 없어")
        );
        assert!(
            error_text(
                "x",
                Some("org.freedesktop.NetworkManager.Device.IncompatibleConnection"),
                "Can't reapply"
            )
            .contains("다시 활성화")
        );
        assert!(
            error_text("x", Some("org.freedesktop.DBus.Error.ServiceUnknown"), "")
                .contains("실행 중이 아닙니다")
        );
        assert!(
            error_text(
                "x",
                Some("org.freedesktop.NetworkManager.Settings.VersionIdMismatch"),
                ""
            )
            .contains("동시에")
        );
        assert!(
            error_text(
                "x",
                Some("org.freedesktop.NetworkManager.Settings.ReadOnlyConnection"),
                ""
            )
            .contains("읽기 전용")
        );
        // 모르는 오류는 원문과 이름을 그대로 보인다.
        assert_eq!(
            error_text("x", Some("org.example.Weird"), "boom"),
            "x 실패 · boom (org.example.Weird)"
        );
        let other = error_text("x", None, "boom");
        assert_eq!(other, "x 실패 · boom");
        assert!(!other.is_auth_canceled());
    }

    fn profile(
        path: &str,
        uuid: &str,
        flags: u32,
        storage: ProfileStorage,
        routes: Vec<NmRoute>,
    ) -> NmProfile {
        NmProfile {
            path: path.into(),
            id: format!("id-{uuid}"),
            uuid: uuid.into(),
            kind: "dummy".into(),
            flags,
            unsaved: flags & FLAG_UNSAVED != 0,
            filename: String::new(),
            storage,
            routes,
            active_on: vec![],
        }
    }

    fn device(iface: &str, ifindex: u32, managed: bool, active: Option<&str>) -> NmDevice {
        NmDevice {
            path: format!("/dev/{iface}"),
            iface: iface.into(),
            ifindex: Some(ifindex),
            managed,
            state: if active.is_some() {
                DEVICE_STATE_ACTIVATED
            } else {
                DEVICE_STATE_UNMANAGED
            },
            active_profile: active.map(Into::into),
            available_profiles: vec![],
        }
    }

    fn snapshot_sample() -> NmSnapshot {
        let netplan = ProfileStorage::Netplan {
            yaml: Some("/etc/netplan/90-NM-a.yaml".into()),
            generated: "/run/x".into(),
        };
        let v4 = NmRoute::new(ip("10.200.1.0"), 24, Some(ip("10.123.1.254")), Some(77));
        let onlink = NmRoute::new(ip("10.201.0.0"), 16, None, Some(1));
        let v6 = NmRoute::new(ip("fd00:1::"), 64, Some(ip("fd00::1")), None);
        let nometric = NmRoute::new(ip("10.202.0.0"), 16, Some(ip("10.123.1.1")), None);
        NmSnapshot {
            devices: vec![
                device("eth0", 2, false, None),
                device("rwp1", 3, true, Some("/p/a")),
                device("enp1s0", 4, true, Some("/p/gen")),
                device("docker0", 5, true, Some("/p/ext")),
                device("rwidle", 6, true, None),
            ],
            profiles: vec![
                profile("/p/a", "a", 0, netplan, vec![v4, onlink, v6, nometric]),
                profile(
                    "/p/gen",
                    "gen",
                    FLAG_UNSAVED | FLAG_NM_GENERATED,
                    ProfileStorage::Memory,
                    vec![NmRoute::new(
                        ip("10.9.0.0"),
                        16,
                        Some(ip("10.0.0.1")),
                        Some(1),
                    )],
                ),
                profile(
                    "/p/ext",
                    "ext",
                    FLAG_UNSAVED | FLAG_NM_GENERATED | FLAG_VOLATILE | FLAG_EXTERNAL,
                    ProfileStorage::Memory,
                    vec![],
                ),
            ],
            netplan_nm_yaml: false,
        }
    }

    #[test]
    fn plan_add_rules() {
        let s = snapshot_sample();
        assert_eq!(s.managed(2), Some(false));
        assert_eq!(s.managed(3), Some(true));
        assert_eq!(s.managed(99), None);
        assert!(s.plan_add(2).unwrap_err().contains("관리하지 않는"));
        assert!(s.plan_add(99).unwrap_err().contains("모르는"));
        assert!(
            s.plan_add(6)
                .unwrap_err()
                .contains("활성 연결 프로필이 없습니다")
        );
        assert!(s.plan_add(5).unwrap_err().contains("외부 연결"));

        let saved = s.plan_add(3).unwrap();
        assert_eq!(saved.profile.uuid, "a");
        assert!(!saved.creates_file);
        assert_eq!(saved.storage_after, "/etc/netplan/90-NM-a.yaml (netplan)");

        let generated = s.plan_add(4).unwrap();
        assert!(generated.creates_file);
        assert_eq!(
            generated.storage_after,
            "/etc/netplan/90-NM-gen.yaml (netplan, 예상)"
        );
    }

    #[test]
    fn predicted_storage_needs_evidence() {
        let mut s = snapshot_sample();
        // 저장된 프로필이 netplan 이 아니고 흔적도 없으면 keyfile 로 본다.
        s.profiles[0].storage =
            ProfileStorage::File("/etc/NetworkManager/system-connections/a.nmconnection".into());
        assert_eq!(
            s.plan_add(4).unwrap().storage_after,
            "/etc/NetworkManager/system-connections/ (keyfile, 예상)"
        );
        // 아무 흔적이 없으면 두 곳을 다 적는다.
        s.profiles[0].storage = ProfileStorage::File("/run/other".into());
        let text = s.plan_add(4).unwrap().storage_after;
        assert!(
            text.contains("/etc/netplan/90-NM-gen.yaml")
                && text.contains("/etc/NetworkManager/system-connections/"),
            "{text}"
        );
        // /etc/netplan/90-NM-*.yaml 이 있으면 netplan.
        s.netplan_nm_yaml = true;
        assert_eq!(
            s.plan_add(4).unwrap().storage_after,
            "/etc/netplan/90-NM-gen.yaml (netplan, 예상)"
        );
    }

    #[test]
    fn persistent_routes_are_saved_ipv4_with_gateway() {
        let s = snapshot_sample();
        let list = s.persistent_routes();
        // 저장된 프로필의 IPv4 + 게이트웨이만 (on-link, IPv6, 메모리 전용 프로필은 빠진다).
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].dest, Ipv4Addr::new(10, 200, 1, 0));
        assert_eq!(list[0].mask, Ipv4Addr::new(255, 255, 255, 0));
        assert_eq!(list[0].gateway, Ipv4Addr::new(10, 123, 1, 254));
        assert_eq!(list[0].metric, 77);
        assert_eq!(list[1].metric, -1, "메트릭 생략은 기본값(-1)");
        assert_eq!(list[0].value_name, "nm|a|10.200.1.0/24|10.123.1.254|77|-|");

        let (p, r) = s.resolve(&list[0].value_name).unwrap();
        assert_eq!(p.uuid, "a");
        assert_eq!(r.metric, Some(77));
        assert!(s.resolve("nm|a|10.0.0.0/8|-|-|-|").is_none());
        assert!(s.resolve("10.0.0.0,255.0.0.0,1.2.3.4,1").is_none());
    }
}
