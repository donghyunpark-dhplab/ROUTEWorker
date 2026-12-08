//! 주 창과 대화 창: 도구 줄(`toolbar.*`), 필터 줄(`filter.*`), 권한 띠(`banner.*`), 표(`table.*`, `kind.*`),
//! 행 메뉴(`menu.*`), 추가·편집 창(`form.*`), 삭제 확인(`confirm.*`), 영구 탭(`persistent.*`).
//!
//! 말은 GLOSSARY "RouteWorker 말"(G-73~G-109)을 따른다: 목적지 네트워크, 새 라우트, 읽기 전용, 인터페이스,
//! 새로 고침됨, 영구 라우트는 "저장"에 늘 자리를 함께 적는다.

use super::Area;

pub const AREA: Area = Area {
    name: "screen",
    prefixes: &[
        "toolbar.",
        "filter.",
        "banner.",
        "table.",
        "kind.",
        "menu.",
        "form.",
        "confirm.",
        "persistent.",
    ],
    ko: KO,
    en: EN,
};

const KO: &[(&str, &str)] = &[
    // toolbar
    ("toolbar.btn_refresh", "새로 고침"),
    ("toolbar.btn_new_route", "새 라우트"),
    ("toolbar.new_route_tip", "새 라우트를 추가합니다"),
    (
        "toolbar.edit_tip",
        "선택한 라우트를 편집합니다 (행을 두 번 클릭해도 됩니다)",
    ),
    ("toolbar.no_single_selection", "라우트를 하나만 선택하세요"),
    ("toolbar.btn_delete_count", "삭제 ({count})"),
    (
        "toolbar.no_selection",
        "라우트를 선택하세요 (Ctrl/Shift+클릭으로 여러 개)",
    ),
    ("toolbar.no_edit_busy", "다른 변경을 적용하는 중입니다"),
    ("toolbar.no_edit_needs_admin", "관리자 권한이 필요합니다"),
    ("toolbar.no_edit_read_only", "읽기 전용입니다"),
    ("toolbar.no_edit_appimage", "AppImage 판은 읽기 전용입니다"),
    ("toolbar.view_active", "활성 라우트"),
    ("toolbar.view_persistent", "영구 라우트 ({count})"),
    ("toolbar.btn_settings", "설정"),
    ("toolbar.settings_tip", "{app} 설정"),
    ("toolbar.btn_about", "정보"),
    ("toolbar.about_tip", "{app} 정보"),
    ("toolbar.btn_auto_refresh", "자동 새로 고침"),
    (
        "toolbar.auto_refresh_tip",
        "{seconds}초마다 라우팅 테이블을 다시 읽습니다",
    ),
    // filter
    ("filter.family_all", "전체"),
    ("filter.search_hint", "검색 (주소, 인터페이스)"),
    ("filter.btn_show_disconnected", "연결 끊긴 인터페이스 포함"),
    (
        "filter.show_disconnected_tip_windows",
        "route print 는 연결이 끊긴 인터페이스의 라우트를 보여 주지 않습니다",
    ),
    (
        "filter.show_disconnected_tip_linux",
        "케이블이 빠지는 등 링크가 내려간(linkdown) 인터페이스의 라우트는 기본으로 숨깁니다",
    ),
    ("filter.table_main", "main 테이블"),
    (
        "filter.table_main_tip",
        "main 라우팅 테이블만 봅니다 (ip route 와 같음)",
    ),
    ("filter.table_all", "모든 테이블"),
    (
        "filter.table_all_tip",
        "local·default 등 다른 테이블의 라우트도 봅니다 (읽기 전용)",
    ),
    ("filter.btn_hide_link_local", "fe80::/64 숨김"),
    (
        "filter.hide_link_local_tip",
        "커널이 인터페이스마다 만드는 IPv6 링크 로컬 라우트를 숨깁니다",
    ),
    // banner
    ("banner.btn_restart_admin", "관리자로 다시 시작"),
    (
        "banner.restart_admin_tip",
        "Windows 의 확인 창(UAC)을 거쳐 관리자 권한으로 다시 실행합니다",
    ),
    (
        "banner.read_only_windows",
        "읽기 전용. 라우트를 추가/편집/삭제하려면 관리자 권한이 필요합니다.",
    ),
    (
        "banner.read_only_helper_failed",
        "읽기 전용. 편집 도우미를 실행할 수 없습니다.",
    ),
    (
        "banner.read_only_no_helper",
        "읽기 전용. 편집 도우미가 설치되어 있지 않아 라우트를 추가/편집/삭제할 수 없습니다 \
         (.deb 패키지로 설치하면 편집할 수 있습니다).",
    ),
    (
        "banner.read_only_appimage",
        "읽기 전용(AppImage). AppImage 판은 라우트를 바꾸지 않습니다. 편집하려면 .deb 패키지를 설치하세요.",
    ),
    // table
    ("table.col_destination", "목적지 네트워크"),
    ("table.col_netmask", "넷마스크"),
    ("table.col_gateway", "게이트웨이"),
    ("table.col_interface", "인터페이스"),
    ("table.col_metric", "메트릭"),
    ("table.col_type", "유형"),
    ("table.col_persistent", "영구"),
    ("table.persistent_yes", "영구"),
    ("table.multipath", "다중 경로 ({count})"),
    (
        "table.on_link_tip",
        "게이트웨이 없이 인터페이스에서 직접 도달하는 목적지입니다",
    ),
    ("table.disconnected", "{name} (연결 끊김)"),
    (
        "table.metric_tip",
        "라우트 메트릭 {route} + 인터페이스 메트릭 {interface}",
    ),
    ("table.table_name", "테이블 {table}"),
    ("table.hop_weight", "가중치 {weight}"),
    ("table.hop_link_down", "링크 내려감"),
    ("table.ip_route_note", "ip route 의 원문 표기입니다"),
    // kind
    ("kind.system", "시스템"),
    ("kind.static", "정적"),
    ("kind.manual", "수동"),
    ("kind.other", "기타({code})"),
    // menu
    ("menu.btn_delete_selected", "선택한 {count}개 삭제"),
    ("menu.btn_copy_selected", "선택한 {count}개를 명령으로 복사"),
    ("menu.btn_copy_command", "명령으로 복사"),
    // form
    ("form.title_new", "새 라우트"),
    ("form.title_edit", "라우트 편집"),
    ("form.destination", "목적지 네트워크"),
    ("form.destination_hint", "예: 10.0.0.0 또는 10.0.0.0/8"),
    ("form.netmask", "넷마스크 / 프리픽스"),
    (
        "form.netmask_tip",
        "목적지 네트워크의 크기입니다. IPv4 는 넷마스크(255.255.255.0)나 프리픽스 길이(24), \
         IPv6 는 프리픽스 길이(64)로 적습니다.",
    ),
    (
        "form.netmask_hint",
        "예: 255.0.0.0 또는 8 (비우면 호스트 라우트)",
    ),
    ("form.gateway", "게이트웨이"),
    (
        "form.gateway_tip",
        "이 목적지로 가는 패킷을 넘겨받을 라우터의 주소입니다. 비우면 게이트웨이 없이 인터페이스에서 \
         바로 닿는 on-link 라우트가 됩니다.",
    ),
    ("form.gateway_hint", "예: 192.168.0.1 (비우면 on-link)"),
    ("form.interface", "인터페이스"),
    ("form.interface_auto", "자동 (게이트웨이 기준)"),
    ("form.metric", "메트릭"),
    (
        "form.metric_tip",
        "같은 목적지로 가는 라우트가 여럿이면 메트릭이 작은 라우트를 먼저 씁니다.",
    ),
    (
        "form.metric_effective_note",
        "실제 값 = 이 값 + 인터페이스 메트릭",
    ),
    ("form.persistent", "영구 라우트"),
    (
        "form.persistent_check_registry",
        "재부팅 후에도 유지 (IPv4, 게이트웨이 필수)",
    ),
    (
        "form.persistent_check_nm",
        "재부팅 후에도 유지 (NetworkManager 프로필에 저장)",
    ),
    (
        "form.preview",
        "적용 내용: {target} → {gateway} · {interface}",
    ),
    (
        "form.ipv6_metric_zero",
        "IPv6 메트릭 0 은 커널이 1024 로 저장합니다.",
    ),
    ("form.btn_add", "추가"),
    ("form.btn_apply", "변경 적용"),
    (
        "form.err_no_interface_for_gateway",
        "게이트웨이 {gateway}와 같은 서브넷에 있는 인터페이스를 찾지 못했습니다. 인터페이스를 직접 선택하세요.",
    ),
    (
        "form.err_on_link_needs_interface",
        "게이트웨이가 없는(on-link) 라우트는 인터페이스를 선택해야 합니다.",
    ),
    (
        "form.err_destination_empty",
        "목적지 네트워크를 입력하세요.",
    ),
    (
        "form.err_destination_invalid",
        "목적지 주소 '{address}'의 형식이 올바르지 않습니다.",
    ),
    (
        "form.err_prefix_with_mask",
        "목적지에 /프리픽스를 썼다면 넷마스크 칸은 비워 두세요.",
    ),
    (
        "form.err_netmask_invalid",
        "넷마스크 '{mask}'의 형식이 올바르지 않습니다.",
    ),
    (
        "form.err_netmask_not_contiguous",
        "넷마스크 '{mask}'는 연속된 비트 마스크가 아닙니다.",
    ),
    (
        "form.err_ipv6_prefix_only",
        "IPv6는 프리픽스 길이(0~128)로 입력하세요.",
    ),
    (
        "form.err_prefix_range",
        "프리픽스 길이는 0~{max} 사이여야 합니다.",
    ),
    (
        "form.err_gateway_invalid",
        "게이트웨이 '{gateway}'의 형식이 올바르지 않습니다.",
    ),
    (
        "form.err_family_mismatch",
        "목적지와 게이트웨이의 IP 버전(IPv4/IPv6)이 다릅니다.",
    ),
    (
        "form.err_persistent_ipv4_gateway",
        "영구 라우트는 게이트웨이가 있는 IPv4 라우트만 지원합니다.",
    ),
    // confirm
    ("confirm.delete_title", "라우트 삭제"),
    ("confirm.delete_question", "다음 라우트를 삭제할까요?"),
    ("confirm.delete_many_title", "라우트 {count}개 삭제"),
    (
        "confirm.delete_many_question",
        "선택한 라우트 {count}개를 삭제할까요?",
    ),
    (
        "confirm.also_registry",
        "영구 라우트 항목 {count}개도 함께 삭제됩니다.",
    ),
    (
        "confirm.also_registry_one",
        "영구 라우트 항목 {count}개도 함께 삭제됩니다.",
    ),
    (
        "confirm.also_profile",
        "NetworkManager 프로필에 저장된 라우트 {count}개는 프로필에서도 지웁니다 (그 인터페이스에 다시 적용합니다).",
    ),
    (
        "confirm.also_profile_one",
        "NetworkManager 프로필에 저장된 라우트 {count}개는 프로필에서도 지웁니다 (그 인터페이스에 다시 적용합니다).",
    ),
    (
        "confirm.default_route_warning",
        "기본 경로가 포함되어 있습니다. 삭제하면 외부 네트워크 연결이 끊길 수 있습니다.",
    ),
    (
        "confirm.automatic_warning",
        "시스템이 자동으로 만든 라우트 {count}개가 포함되어 있습니다. 삭제해도 다시 생길 수 있습니다.",
    ),
    (
        "confirm.automatic_warning_one",
        "시스템이 자동으로 만든 라우트 {count}개가 포함되어 있습니다. 삭제해도 다시 생길 수 있습니다.",
    ),
    (
        "confirm.comeback_kernel",
        "주소에서 생긴 라우트(proto kernel) {count}개는 그 주소나 인터페이스를 다시 설정하면 다시 생깁니다.",
    ),
    (
        "confirm.comeback_kernel_one",
        "주소에서 생긴 라우트(proto kernel) {count}개는 그 주소나 인터페이스를 다시 설정하면 다시 생깁니다.",
    ),
    (
        "confirm.comeback_leased",
        "DHCP·RA 라우트 {count}개는 임대 갱신이나 라우터 광고 때 다시 생길 수 있습니다.",
    ),
    (
        "confirm.comeback_leased_one",
        "DHCP·RA 라우트 {count}개는 임대 갱신이나 라우터 광고 때 다시 생길 수 있습니다.",
    ),
    (
        "confirm.comeback_other",
        "그 밖의 라우트 {count}개는 그것을 만든 프로그램이 다시 만들 수 있습니다.",
    ),
    (
        "confirm.comeback_other_one",
        "그 밖의 라우트 {count}개는 그것을 만든 프로그램이 다시 만들 수 있습니다.",
    ),
    (
        "confirm.comeback_manual",
        "정적·수동 라우트 {count}개는 NetworkManager 프로필에 없으므로 다시 생기지 않습니다 \
         (프로필의 라우트는 영구 라우트 탭에서 봅니다).",
    ),
    (
        "confirm.comeback_manual_one",
        "정적·수동 라우트 {count}개는 NetworkManager 프로필에 없으므로 다시 생기지 않습니다 \
         (프로필의 라우트는 영구 라우트 탭에서 봅니다).",
    ),
    ("confirm.persistent_delete_title", "영구 라우트 삭제"),
    (
        "confirm.registry_delete_question",
        "다음 영구 라우트 항목을 삭제할까요?",
    ),
    (
        "confirm.registry_delete_note",
        "현재 활성 라우트는 유지되며, 다음 부팅부터 적용되지 않습니다.",
    ),
    (
        "confirm.profile_delete_question",
        "NetworkManager 프로필 '{profile}' 에서 다음 항목을 삭제할까요?",
    ),
    (
        "confirm.profile_delete_inactive",
        "이 프로필이 활성인 인터페이스가 없어 지금의 활성 라우트는 바뀌지 않습니다. 다음 연결부터 적용되지 않습니다.",
    ),
    (
        "confirm.profile_delete_active",
        "NetworkManager 프로필에 저장한 뒤 그 인터페이스에 바로 다시 적용하므로, 이 라우트는 활성 라우트에서도 지워집니다.",
    ),
    (
        "confirm.profile_summary",
        "{target}  →  {gateway}  ·  메트릭 {metric}",
    ),
    // persistent
    (
        "persistent.registry_intro",
        "재부팅 후에도 유지되는 IPv4 라우트입니다 (route -p 와 같은 레지스트리 저장소). \
         여기서 삭제해도 현재 활성 라우트는 그대로 남습니다.",
    ),
    ("persistent.registry_empty", "영구 라우트가 없습니다."),
    ("persistent.col_status", "현재 상태"),
    ("persistent.state_active", "활성"),
    ("persistent.state_inactive", "비활성"),
    ("persistent.metric_default", "기본값"),
    (
        "persistent.metric_default_tip",
        "연결의 기본 메트릭(route-metric)을 따릅니다",
    ),
    ("persistent.metric_default_inline", "기본값"),
    ("persistent.col_table_attrs", "테이블·속성"),
    (
        "persistent.nm_attrs_note",
        "NetworkManager route-data 의 원문 표기입니다",
    ),
    (
        "persistent.nm_intro",
        "NetworkManager 연결 프로필에 저장된 라우트입니다 (재부팅 후에도 유지). \
         프로필에 저장하거나 삭제하면 NetworkManager 가 그 인터페이스에 바로 다시 적용하므로, \
         여기서 삭제하면 활성 라우트도 함께 지워집니다.",
    ),
    (
        "persistent.nm_empty",
        "NetworkManager 프로필에 저장된 라우트가 없습니다.",
    ),
    ("persistent.nm_loading", "NetworkManager 정보를 읽는 중…"),
    (
        "persistent.nm_read_thread_died",
        "조회 스레드가 비정상 종료했습니다",
    ),
    (
        "persistent.group_no_interface",
        "활성 인터페이스 없음 (연결되면 적용)",
    ),
    ("persistent.storage", "저장 위치"),
];

const EN: &[(&str, &str)] = &[
    // toolbar
    ("toolbar.btn_refresh", "Refresh"),
    ("toolbar.btn_new_route", "New route"),
    ("toolbar.new_route_tip", "Add a new route"),
    (
        "toolbar.edit_tip",
        "Edit the selected route (or double-click its row)",
    ),
    ("toolbar.no_single_selection", "Select exactly one route"),
    ("toolbar.btn_delete_count", "Delete ({count})"),
    (
        "toolbar.no_selection",
        "Select routes (Ctrl/Shift+click for several)",
    ),
    ("toolbar.no_edit_busy", "Another change is being applied"),
    ("toolbar.no_edit_needs_admin", "Needs administrator rights"),
    ("toolbar.no_edit_read_only", "Read-only"),
    (
        "toolbar.no_edit_appimage",
        "The AppImage build is read-only",
    ),
    ("toolbar.view_active", "Active routes"),
    ("toolbar.view_persistent", "Persistent routes ({count})"),
    ("toolbar.btn_settings", "Settings"),
    ("toolbar.settings_tip", "{app} settings"),
    ("toolbar.btn_about", "About"),
    ("toolbar.about_tip", "About {app}"),
    ("toolbar.btn_auto_refresh", "Auto-refresh"),
    (
        "toolbar.auto_refresh_tip",
        "Reads the routing table again every {seconds} s",
    ),
    // filter
    ("filter.family_all", "All"),
    ("filter.search_hint", "Search (address, interface)"),
    (
        "filter.btn_show_disconnected",
        "Include disconnected interfaces",
    ),
    (
        "filter.show_disconnected_tip_windows",
        "route print does not show routes on disconnected interfaces",
    ),
    (
        "filter.show_disconnected_tip_linux",
        "Routes on interfaces whose link is down (linkdown), such as an unplugged cable, are hidden by default",
    ),
    ("filter.table_main", "main table"),
    (
        "filter.table_main_tip",
        "Shows only the main routing table (same as ip route)",
    ),
    ("filter.table_all", "All tables"),
    (
        "filter.table_all_tip",
        "Also shows routes in other tables such as local and default (read-only)",
    ),
    ("filter.btn_hide_link_local", "Hide fe80::/64"),
    (
        "filter.hide_link_local_tip",
        "Hides the IPv6 link-local routes the kernel creates on every interface",
    ),
    // banner
    ("banner.btn_restart_admin", "Restart as administrator"),
    (
        "banner.restart_admin_tip",
        "Runs RouteWorker again as administrator, after the Windows confirmation (UAC)",
    ),
    (
        "banner.read_only_windows",
        "Read-only. Adding, editing or deleting routes needs administrator rights.",
    ),
    (
        "banner.read_only_helper_failed",
        "Read-only. The edit helper cannot be run.",
    ),
    (
        "banner.read_only_no_helper",
        "Read-only. The edit helper is not installed, so routes cannot be added, edited or deleted \
         (install the .deb package to edit).",
    ),
    (
        "banner.read_only_appimage",
        "Read-only (AppImage). The AppImage build does not change routes. Install the .deb package to edit.",
    ),
    // table
    ("table.col_destination", "Destination"),
    ("table.col_netmask", "Netmask"),
    ("table.col_gateway", "Gateway"),
    ("table.col_interface", "Interface"),
    ("table.col_metric", "Metric"),
    ("table.col_type", "Type"),
    ("table.col_persistent", "Persistent"),
    ("table.persistent_yes", "Persistent"),
    ("table.multipath", "Multipath ({count})"),
    (
        "table.on_link_tip",
        "Reached directly on the interface, without a gateway",
    ),
    ("table.disconnected", "{name} (disconnected)"),
    (
        "table.metric_tip",
        "Route metric {route} + interface metric {interface}",
    ),
    ("table.table_name", "table {table}"),
    ("table.hop_weight", "weight {weight}"),
    ("table.hop_link_down", "link down"),
    ("table.ip_route_note", "As written by ip route"),
    // kind
    ("kind.system", "System"),
    ("kind.static", "Static"),
    ("kind.manual", "Manual"),
    ("kind.other", "Other ({code})"),
    // menu
    ("menu.btn_delete_selected", "Delete {count} selected"),
    (
        "menu.btn_copy_selected",
        "Copy {count} selected as commands",
    ),
    ("menu.btn_copy_command", "Copy as command"),
    // form
    ("form.title_new", "New route"),
    ("form.title_edit", "Edit route"),
    ("form.destination", "Destination"),
    ("form.destination_hint", "e.g. 10.0.0.0 or 10.0.0.0/8"),
    ("form.netmask", "Netmask / Prefix length"),
    (
        "form.netmask_tip",
        "The size of the destination network: for IPv4 a netmask (255.255.255.0) or a prefix length (24), \
         for IPv6 a prefix length (64).",
    ),
    (
        "form.netmask_hint",
        "e.g. 255.0.0.0 or 8 (empty = host route)",
    ),
    ("form.gateway", "Gateway"),
    (
        "form.gateway_tip",
        "The router that takes the packets for this destination. Leave it empty for an on-link route, \
         reached directly on the interface without a gateway.",
    ),
    ("form.gateway_hint", "e.g. 192.168.0.1 (empty = on-link)"),
    ("form.interface", "Interface"),
    ("form.interface_auto", "Automatic (by gateway)"),
    ("form.metric", "Metric"),
    (
        "form.metric_tip",
        "When several routes lead to the same destination, the one with the lower metric is used first.",
    ),
    (
        "form.metric_effective_note",
        "Effective value = this value + interface metric",
    ),
    ("form.persistent", "Persistent route"),
    (
        "form.persistent_check_registry",
        "Keep after reboot (IPv4 with a gateway only)",
    ),
    (
        "form.persistent_check_nm",
        "Keep after reboot (saved in a NetworkManager profile)",
    ),
    (
        "form.preview",
        "Will apply: {target} → {gateway} · {interface}",
    ),
    (
        "form.ipv6_metric_zero",
        "The kernel stores IPv6 metric 0 as 1024.",
    ),
    ("form.btn_add", "Add"),
    ("form.btn_apply", "Apply changes"),
    (
        "form.err_no_interface_for_gateway",
        "No interface is on the same subnet as gateway {gateway}. Select an interface.",
    ),
    (
        "form.err_on_link_needs_interface",
        "An on-link route (no gateway) needs an interface.",
    ),
    ("form.err_destination_empty", "Enter a destination."),
    (
        "form.err_destination_invalid",
        "'{address}' is not a valid destination address.",
    ),
    (
        "form.err_prefix_with_mask",
        "If the destination has a /prefix, leave the netmask empty.",
    ),
    (
        "form.err_netmask_invalid",
        "'{mask}' is not a valid netmask.",
    ),
    (
        "form.err_netmask_not_contiguous",
        "Netmask '{mask}' is not a contiguous bit mask.",
    ),
    (
        "form.err_ipv6_prefix_only",
        "For IPv6, enter a prefix length from 0 to 128.",
    ),
    (
        "form.err_prefix_range",
        "Enter a prefix length from 0 to {max}.",
    ),
    (
        "form.err_gateway_invalid",
        "'{gateway}' is not a valid gateway address.",
    ),
    (
        "form.err_family_mismatch",
        "The destination and gateway use different IP versions (IPv4/IPv6).",
    ),
    (
        "form.err_persistent_ipv4_gateway",
        "Persistent routes must be IPv4 with a gateway.",
    ),
    // confirm
    ("confirm.delete_title", "Delete route"),
    ("confirm.delete_question", "Delete this route?"),
    ("confirm.delete_many_title", "Delete {count} routes"),
    (
        "confirm.delete_many_question",
        "Delete the {count} selected routes?",
    ),
    (
        "confirm.also_registry",
        "{count} persistent route entries will also be deleted.",
    ),
    (
        "confirm.also_registry_one",
        "{count} persistent route entry will also be deleted.",
    ),
    (
        "confirm.also_profile",
        "{count} routes saved in a NetworkManager profile will also be deleted from the profile \
         (it is reapplied to that interface).",
    ),
    (
        "confirm.also_profile_one",
        "{count} route saved in a NetworkManager profile will also be deleted from the profile \
         (it is reapplied to that interface).",
    ),
    (
        "confirm.default_route_warning",
        "This includes the default route. Deleting it may cut off connections to outside networks.",
    ),
    (
        "confirm.automatic_warning",
        "This includes {count} routes the system created automatically. They may come back after deletion.",
    ),
    (
        "confirm.automatic_warning_one",
        "This includes {count} route the system created automatically. It may come back after deletion.",
    ),
    (
        "confirm.comeback_kernel",
        "{count} routes created from addresses (proto kernel) come back when that address or interface is set up again.",
    ),
    (
        "confirm.comeback_kernel_one",
        "{count} route created from an address (proto kernel) comes back when that address or interface is set up again.",
    ),
    (
        "confirm.comeback_leased",
        "{count} DHCP or RA routes may come back on lease renewal or router advertisement.",
    ),
    (
        "confirm.comeback_leased_one",
        "{count} DHCP or RA route may come back on lease renewal or router advertisement.",
    ),
    (
        "confirm.comeback_other",
        "{count} other routes may be created again by the program that made them.",
    ),
    (
        "confirm.comeback_other_one",
        "{count} other route may be created again by the program that made it.",
    ),
    (
        "confirm.comeback_manual",
        "{count} static or manual routes are not in a NetworkManager profile, so they will not come back \
         (profile routes are under Persistent routes).",
    ),
    (
        "confirm.comeback_manual_one",
        "{count} static or manual route is not in a NetworkManager profile, so it will not come back \
         (profile routes are under Persistent routes).",
    ),
    ("confirm.persistent_delete_title", "Delete persistent route"),
    (
        "confirm.registry_delete_question",
        "Delete this persistent route entry?",
    ),
    (
        "confirm.registry_delete_note",
        "The active route stays. It will not be applied from the next boot.",
    ),
    (
        "confirm.profile_delete_question",
        "Delete this entry from NetworkManager profile '{profile}'?",
    ),
    (
        "confirm.profile_delete_inactive",
        "No interface is using this profile now, so active routes do not change. \
         It will not be applied from the next connection.",
    ),
    (
        "confirm.profile_delete_active",
        "The change is saved to the NetworkManager profile and reapplied to that interface right away, \
         so this route is also removed from active routes.",
    ),
    (
        "confirm.profile_summary",
        "{target}  →  {gateway}  ·  metric {metric}",
    ),
    // persistent
    (
        "persistent.registry_intro",
        "IPv4 routes kept after reboot (the registry store used by route -p). \
         Deleting one here leaves the active route in place.",
    ),
    ("persistent.registry_empty", "No persistent routes."),
    ("persistent.col_status", "Status"),
    ("persistent.state_active", "Active"),
    ("persistent.state_inactive", "Inactive"),
    ("persistent.metric_default", "Default"),
    (
        "persistent.metric_default_tip",
        "Uses the connection's default metric (route-metric)",
    ),
    ("persistent.metric_default_inline", "default"),
    ("persistent.col_table_attrs", "Table · attributes"),
    (
        "persistent.nm_attrs_note",
        "As written in NetworkManager route-data",
    ),
    (
        "persistent.nm_intro",
        "Routes saved in NetworkManager connection profiles (kept after reboot). \
         Saving to or deleting from a profile makes NetworkManager reapply it to that interface right away, \
         so deleting here also removes the active route.",
    ),
    (
        "persistent.nm_empty",
        "No routes saved in NetworkManager profiles.",
    ),
    ("persistent.nm_loading", "Reading NetworkManager…"),
    (
        "persistent.nm_read_thread_died",
        "The reading thread stopped unexpectedly",
    ),
    (
        "persistent.group_no_interface",
        "No active interface (applied when connected)",
    ),
    ("persistent.storage", "Storage"),
];
