//! Linux 전용 (`platform/linux/**`): 막힌 이유·폼 안내(`linux.*`), 편집 도우미(`helper.*`),
//! NetworkManager(`nm.*`), 커널 라우트 종류(`type.*`).
//!
//! 도우미의 errno 는 여기 문구로 보이고, 도우미가 보낸 영어 원문은 툴팁에만 둔다(PM 답 14).
//! 오류 틀(`error.op_failed`)의 이유로 들어가 상태 표시줄에 보이는 값은 끝 마침표·쌍점이 없다(STS-1).

use super::Area;

pub const AREA: Area = Area {
    name: "linux",
    prefixes: &["linux.", "helper.", "nm.", "type."],
    ko: KO,
    en: EN,
};

const KO: &[(&str, &str)] = &[
    // linux: 막힌 이유 (툴팁, 상태 표시줄)
    (
        "linux.persistent_needs_nm",
        "NetworkManager가 없어 영구 라우트를 볼 수 없습니다",
    ),
    (
        "linux.no_edit_table",
        "main 이 아닌 테이블({table})의 라우트는 편집할 수 없습니다",
    ),
    ("linux.no_edit_type", "{type} 라우트는 편집할 수 없습니다"),
    (
        "linux.no_edit_multipath",
        "다중 경로 라우트는 편집할 수 없습니다 (통째 삭제만 할 수 있습니다)",
    ),
    (
        "linux.no_edit_nhid",
        "nexthop 객체(nhid {id})를 쓰는 라우트는 편집할 수 없습니다 (삭제만 할 수 있습니다)",
    ),
    (
        "linux.no_edit_tos",
        "TOS 가 지정된 라우트는 편집할 수 없습니다",
    ),
    (
        "linux.no_edit_duplicate",
        "같은 목적지·메트릭의 라우트가 {count}개 있어 편집할 수 없습니다. 삭제한 뒤 다시 추가하세요",
    ),
    (
        "linux.no_delete_table",
        "main 이 아닌 테이블({table})의 라우트는 지울 수 없습니다",
    ),
    ("linux.no_delete_type", "{type} 라우트는 지울 수 없습니다"),
    (
        "linux.no_delete_unspec",
        "프로토콜이 지정되지 않은 라우트는 정확히 지정해 지울 수 없습니다",
    ),
    ("linux.not_supported", "Linux 판에서는 지원하지 않습니다"),
    (
        "linux.persistent_entry_not_found",
        "항목을 NetworkManager 프로필에서 찾지 못했습니다 (그사이 바뀌었을 수 있습니다). 새로 고친 뒤 다시 시도하세요",
    ),
    (
        "linux.saved_new_profile_but",
        "새 프로필에 저장했습니다 · {error}",
    ),
    // linux: 폼·영구 탭 안내
    (
        "linux.nm_managed_warning",
        "NetworkManager 가 관리하는 인터페이스입니다. NM 이 다시 적용하거나 재연결할 때 이 라우트는 사라집니다. \
         남기려면 영구 라우트를 켜세요.",
    ),
    (
        "linux.group_in_memory_note",
        "메모리 전용 연결입니다. 재부팅하면 이 라우트는 사라집니다 \
         (여기에 영구 라우트를 추가하면 디스크에 새 프로필이 생깁니다).",
    ),
    (
        "linux.group_external_locked",
        "NetworkManager 밖에서 설정된 인터페이스의 외부 연결이라 바꿀 수 없습니다.",
    ),
    (
        "linux.nm_not_loaded",
        "NetworkManager 정보를 아직 읽지 못했습니다. 잠시 뒤 다시 시도하세요.",
    ),
    (
        "linux.creates_file_warning",
        "메모리 전용 연결이라 영구 라우트로 저장하면 디스크에 새 프로필이 생깁니다: {storage}",
    ),
    (
        "linux.reapply_warning",
        "프로필에 저장한 뒤 {interface} 에 다시 적용(Reapply)합니다. 이때 {interface} 의 라우트 가운데 \
         프로필에 없는 것(지금만 추가한 라우트 등)은 지워집니다.",
    ),
    (
        "linux.save_target_new",
        "저장할 곳: NetworkManager 프로필 '{profile}'",
    ),
    (
        "linux.save_target",
        "저장 위치: NetworkManager 프로필 '{profile}' · {storage}",
    ),
    // helper
    (
        "helper.launch_failed",
        "편집 도우미를 실행하지 못했습니다 · {error}",
    ),
    (
        "helper.stdout_failed",
        "편집 도우미의 출력을 열지 못했습니다",
    ),
    (
        "helper.request_failed",
        "명령을 만들지 못했습니다 · {error}",
    ),
    (
        "helper.reply_parse_failed",
        "편집 도우미의 응답을 해석하지 못했습니다 · {error}",
    ),
    (
        "helper.auth_failed",
        "권한을 얻지 못했습니다. 인증에 실패했거나 인증 에이전트를 찾지 못했습니다{detail}",
    ),
    (
        "helper.exited_code",
        "편집 도우미가 응답 없이 끝났습니다 (종료 코드 {code}){detail}",
    ),
    (
        "helper.exited",
        "편집 도우미가 응답 없이 끝났습니다{detail}",
    ),
    (
        "helper.appimage",
        "AppImage 판은 라우트를 바꾸지 않습니다 (읽기 전용). 편집하려면 .deb 패키지를 설치하세요",
    ),
    (
        "helper.not_installed",
        "편집 도우미({path})나 pkexec 가 없어 라우트를 바꿀 수 없습니다 (읽기 전용)",
    ),
    (
        "helper.errno_exists",
        "같은 목적지·메트릭의 라우트가 이미 있습니다",
    ),
    (
        "helper.errno_not_found",
        "해당 라우트를 찾을 수 없습니다. 이미 지워졌거나 바뀌었을 수 있습니다 (새로 고침 후 다시 시도하세요)",
    ),
    (
        "helper.errno_unreachable",
        "게이트웨이가 인터페이스의 서브넷 밖에 있어 도달할 수 없습니다. 게이트웨이와 인터페이스를 확인하세요",
    ),
    (
        "helper.errno_perm",
        "권한이 없습니다 (라우트를 바꾸려면 관리자 인증이 필요합니다)",
    ),
    (
        "helper.errno_noent",
        "바꿀 라우트를 찾을 수 없습니다 (새로 고침 후 다시 시도하세요)",
    ),
    ("helper.errno_nodev", "인터페이스를 찾을 수 없습니다"),
    (
        "helper.errno_notuniq",
        "같은 목적지·메트릭의 라우트가 여럿이라 바꿀 라우트를 정할 수 없습니다",
    ),
    (
        "helper.errno_inval",
        "매개 변수가 올바르지 않습니다. 목적지/게이트웨이/인터페이스 조합을 확인하세요",
    ),
    (
        "helper.errno_other",
        "편집 도우미가 요청을 처리하지 못했습니다",
    ),
    // type (유형 칸)
    ("type.blackhole", "차단(blackhole)"),
    ("type.unreachable", "도달 불가(unreachable)"),
    ("type.prohibit", "금지(prohibit)"),
    // nm: 저장 위치 칸
    ("nm.storage_in_memory", "메모리 전용 (저장 안 됨)"),
    (
        "nm.storage_netplan_dir",
        "netplan 설정 /etc/netplan/ ({file})",
    ),
    ("nm.storage_netplan_predicted", "{path} (netplan, 예상)"),
    ("nm.storage_keyfile_predicted", "{dir}/ (keyfile, 예상)"),
    (
        "nm.storage_predicted_either",
        "디스크의 새 프로필 파일 (Ubuntu 23.10 이후: {netplan}, 그 밖: {keyfile_dir}/)",
    ),
    // nm: 영구로 저장할 수 없는 이유 (폼, 상태 표시줄)
    (
        "nm.unknown_device",
        "NetworkManager 가 모르는 인터페이스입니다. 영구 라우트로 저장할 수 없습니다",
    ),
    (
        "nm.unmanaged_device",
        "{interface} 은(는) NetworkManager 가 관리하지 않는 인터페이스입니다 (systemd-networkd, ifupdown 등). \
         영구 라우트로 저장할 수 없습니다",
    ),
    (
        "nm.no_active_profile",
        "{interface} 에 활성 연결 프로필이 없습니다. 연결을 먼저 활성화하세요",
    ),
    (
        "nm.external_blocked",
        "{interface} 은(는) NetworkManager 밖에서 설정된 인터페이스입니다(외부 연결 '{connection}'). \
         이 연결을 저장하면 NetworkManager 가 인터페이스를 내리고 주소·라우트를 지우므로 영구 라우트로 저장하지 않습니다. \
         NetworkManager 프로필로 연결한 뒤 다시 시도하세요",
    ),
    (
        "nm.external_refused",
        "NetworkManager 밖에서 설정된 인터페이스의 외부 연결이라 프로필에 저장하지 않습니다 \
         (저장하면 NetworkManager 가 인터페이스를 내립니다)",
    ),
    (
        "nm.profile_saved_but",
        "NetworkManager 프로필에 저장했습니다 · {error}",
    ),
    // nm: route-data 고치기
    (
        "nm.route_data_invalid",
        "NetworkManager 설정의 route-data 형식이 올바르지 않습니다",
    ),
    (
        "nm.route_data_build_failed",
        "route-data 를 만들지 못했습니다 · {error}",
    ),
    (
        "nm.attrs_not_addable",
        "속성이 있는 라우트({target})는 추가할 수 없습니다",
    ),
    (
        "nm.no_family_section",
        "이 프로필에는 {family} 설정이 없습니다",
    ),
    (
        "nm.family_disabled",
        "이 프로필은 {family}를 쓰지 않습니다 (method={method}). {family} 라우트를 이 프로필에 저장할 수 없습니다",
    ),
    (
        "nm.remove_not_in_profile",
        "삭제할 라우트 {target} 가 프로필에 없습니다 (다른 곳에서 바뀌었을 수 있습니다). 새로 고친 뒤 다시 시도하세요",
    ),
    (
        "nm.duplicate_in_profile",
        "같은 라우트 {target} (게이트웨이 {gateway}, 메트릭 {metric})가 이미 프로필에 있습니다",
    ),
    // nm: D-Bus 오류
    (
        "nm.err_not_authorized",
        "권한이 없습니다. NetworkManager 가 관리자 인증을 거부했습니다 \
         (인증 창을 취소했거나, 이 사용자에게 네트워크 설정을 바꿀 권한이 없습니다)",
    ),
    (
        "nm.err_invalid_setting",
        "NetworkManager 가 연결 설정을 받아들이지 않았습니다 ({detail})",
    ),
    (
        "nm.err_read_only",
        "이 연결 프로필은 읽기 전용이라 바꿀 수 없습니다",
    ),
    (
        "nm.err_version_mismatch",
        "다른 프로그램이 같은 연결을 동시에 바꿨습니다. 새로 고친 뒤 다시 시도하세요",
    ),
    (
        "nm.err_unknown",
        "연결 프로필이나 인터페이스를 찾지 못했습니다 (그사이 지워졌을 수 있습니다). 새로 고친 뒤 다시 시도하세요",
    ),
    (
        "nm.err_not_active",
        "인터페이스에 활성 연결이 없어 바로 적용하지 못했습니다. 연결을 활성화하면 적용됩니다",
    ),
    (
        "nm.err_incompatible",
        "다시 적용(Reapply)할 수 없는 변경이 프로필에 있습니다. 연결을 다시 활성화하면 적용됩니다 ({detail})",
    ),
    ("nm.err_not_running", "NetworkManager 가 실행 중이 아닙니다"),
    (
        "nm.err_no_reply",
        "NetworkManager 가 응답하지 않습니다 (인증 창이 오래 열려 있었을 수 있습니다)",
    ),
];

const EN: &[(&str, &str)] = &[
    // linux
    (
        "linux.persistent_needs_nm",
        "Persistent routes need NetworkManager, which is not running",
    ),
    (
        "linux.no_edit_table",
        "Routes in a table other than main ({table}) cannot be edited",
    ),
    ("linux.no_edit_type", "{type} routes cannot be edited"),
    (
        "linux.no_edit_multipath",
        "Multipath routes cannot be edited (they can only be deleted as a whole)",
    ),
    (
        "linux.no_edit_nhid",
        "Routes that use a nexthop object (nhid {id}) cannot be edited (they can only be deleted)",
    ),
    (
        "linux.no_edit_tos",
        "Routes with a TOS value cannot be edited",
    ),
    (
        "linux.no_edit_duplicate",
        "There are {count} routes with the same destination and metric, so this one cannot be edited. \
         Delete it and add it again",
    ),
    (
        "linux.no_delete_table",
        "Routes in a table other than main ({table}) cannot be deleted",
    ),
    ("linux.no_delete_type", "{type} routes cannot be deleted"),
    (
        "linux.no_delete_unspec",
        "Routes with no protocol cannot be deleted precisely",
    ),
    ("linux.not_supported", "Not supported on Linux"),
    (
        "linux.persistent_entry_not_found",
        "The entry was not found in the NetworkManager profile (it may have changed). Refresh and try again",
    ),
    (
        "linux.saved_new_profile_but",
        "Saved to the new profile · {error}",
    ),
    (
        "linux.nm_managed_warning",
        "NetworkManager manages this interface. The route disappears when NM reapplies or reconnects. \
         To keep it, turn on Persistent route.",
    ),
    (
        "linux.group_in_memory_note",
        "This connection is in memory only. Its routes disappear on reboot \
         (adding a persistent route here creates a new profile on disk).",
    ),
    (
        "linux.group_external_locked",
        "This is an external connection on an interface set up outside NetworkManager, so it cannot be changed.",
    ),
    (
        "linux.nm_not_loaded",
        "NetworkManager has not been read yet. Try again in a moment.",
    ),
    (
        "linux.creates_file_warning",
        "This connection is in memory only, so saving a persistent route creates a new profile on disk: {storage}",
    ),
    (
        "linux.reapply_warning",
        "After saving to the profile, it is reapplied to {interface} (Reapply). \
         Routes on {interface} that are not in the profile (such as non-persistent routes) are removed.",
    ),
    (
        "linux.save_target_new",
        "Will save to: NetworkManager profile '{profile}'",
    ),
    (
        "linux.save_target",
        "Storage: NetworkManager profile '{profile}' · {storage}",
    ),
    // helper
    (
        "helper.launch_failed",
        "Could not start the edit helper · {error}",
    ),
    (
        "helper.stdout_failed",
        "Could not open the edit helper's output",
    ),
    (
        "helper.request_failed",
        "Could not build the request · {error}",
    ),
    (
        "helper.reply_parse_failed",
        "Could not parse the edit helper's reply · {error}",
    ),
    (
        "helper.auth_failed",
        "Could not get permission. Authentication failed or no authentication agent was found{detail}",
    ),
    (
        "helper.exited_code",
        "The edit helper exited without replying (exit code {code}){detail}",
    ),
    (
        "helper.exited",
        "The edit helper exited without replying{detail}",
    ),
    (
        "helper.appimage",
        "The AppImage build does not change routes (read-only). Install the .deb package to edit",
    ),
    (
        "helper.not_installed",
        "The edit helper ({path}) or pkexec is missing, so routes cannot be changed (read-only)",
    ),
    (
        "helper.errno_exists",
        "A route with the same destination and metric already exists",
    ),
    (
        "helper.errno_not_found",
        "The route was not found. It may have been deleted or changed (refresh and try again)",
    ),
    (
        "helper.errno_unreachable",
        "The gateway is outside the interface's subnet and cannot be reached. Check the gateway and interface",
    ),
    (
        "helper.errno_perm",
        "Permission denied (changing routes needs administrator authentication)",
    ),
    (
        "helper.errno_noent",
        "The route to change was not found (refresh and try again)",
    ),
    ("helper.errno_nodev", "The interface was not found"),
    (
        "helper.errno_notuniq",
        "Several routes share this destination and metric, so the route to change cannot be determined",
    ),
    (
        "helper.errno_inval",
        "Invalid parameters. Check the destination, gateway and interface",
    ),
    (
        "helper.errno_other",
        "The edit helper could not carry out the request",
    ),
    // type
    ("type.blackhole", "blackhole"),
    ("type.unreachable", "unreachable"),
    ("type.prohibit", "prohibit"),
    // nm: storage
    ("nm.storage_in_memory", "In-memory (not saved)"),
    (
        "nm.storage_netplan_dir",
        "netplan settings /etc/netplan/ ({file})",
    ),
    ("nm.storage_netplan_predicted", "{path} (netplan, expected)"),
    ("nm.storage_keyfile_predicted", "{dir}/ (keyfile, expected)"),
    (
        "nm.storage_predicted_either",
        "A new profile file on disk (Ubuntu 23.10 and later: {netplan}, otherwise: {keyfile_dir}/)",
    ),
    // nm: cannot save as persistent
    (
        "nm.unknown_device",
        "NetworkManager does not know this interface. It cannot be saved as a persistent route",
    ),
    (
        "nm.unmanaged_device",
        "NetworkManager does not manage {interface} (systemd-networkd, ifupdown, etc.). \
         It cannot be saved as a persistent route",
    ),
    (
        "nm.no_active_profile",
        "{interface} has no active connection profile. Activate a connection first",
    ),
    (
        "nm.external_blocked",
        "{interface} was set up outside NetworkManager (external connection '{connection}'). \
         Saving this connection would make NetworkManager take the interface down and remove its addresses and routes, \
         so it is not saved as a persistent route. Connect with a NetworkManager profile and try again",
    ),
    (
        "nm.external_refused",
        "This is an external connection on an interface set up outside NetworkManager, so it is not saved to the profile \
         (saving would make NetworkManager take the interface down)",
    ),
    (
        "nm.profile_saved_but",
        "Saved to the NetworkManager profile · {error}",
    ),
    // nm: route-data
    (
        "nm.route_data_invalid",
        "The route-data in the NetworkManager settings is not valid",
    ),
    (
        "nm.route_data_build_failed",
        "Could not build route-data · {error}",
    ),
    (
        "nm.attrs_not_addable",
        "Routes with attributes ({target}) cannot be added",
    ),
    (
        "nm.no_family_section",
        "This profile has no {family} settings",
    ),
    (
        "nm.family_disabled",
        "This profile does not use {family} (method={method}). {family} routes cannot be saved to this profile",
    ),
    (
        "nm.remove_not_in_profile",
        "The route to delete, {target}, is not in the profile (it may have been changed elsewhere). Refresh and try again",
    ),
    (
        "nm.duplicate_in_profile",
        "The same route {target} (gateway {gateway}, metric {metric}) is already in the profile",
    ),
    // nm: D-Bus errors
    (
        "nm.err_not_authorized",
        "Permission denied. NetworkManager refused administrator authentication \
         (the authentication window was canceled, or this user may not change network settings)",
    ),
    (
        "nm.err_invalid_setting",
        "NetworkManager rejected the connection settings ({detail})",
    ),
    (
        "nm.err_read_only",
        "This connection profile is read-only and cannot be changed",
    ),
    (
        "nm.err_version_mismatch",
        "Another program changed the same connection at the same time. Refresh and try again",
    ),
    (
        "nm.err_unknown",
        "The connection profile or interface was not found (it may have been deleted). Refresh and try again",
    ),
    (
        "nm.err_not_active",
        "The interface has no active connection, so the change was not applied now. \
         It is applied when the connection is activated",
    ),
    (
        "nm.err_incompatible",
        "The profile has changes that cannot be reapplied (Reapply). \
         They take effect when the connection is activated again ({detail})",
    ),
    ("nm.err_not_running", "NetworkManager is not running"),
    (
        "nm.err_no_reply",
        "NetworkManager is not responding (the authentication window may have been open too long)",
    ),
];
