//! 두 OS 공통: `common.*`, `about.*`, `settings.*`, 상태 표시줄(`status.*`, `result.*`, `error.*`), 작업 이름(`op.*`).
//!
//! 상태 표시줄에 나오는 값은 RULES STS-1을 지킨다: 항목은 " · "로 잇고, 쌍점과 끝 마침표가 없다.
//! 실패는 `error.op_failed` 의 틀 "{op} 실패 · {reason}" / "Could not {op} · {reason}"로 묶는다
//! (영어 `op.*` 는 동사구). 일부를 적용한 뒤의 실패는 "{한 일} · {오류}" 두 항목으로 나눈다.

use super::Area;

pub const AREA: Area = Area {
    name: "common",
    prefixes: &[
        "common.",
        "about.",
        "settings.",
        "status.",
        "result.",
        "error.",
        "op.",
    ],
    ko: KO,
    en: EN,
};

const KO: &[(&str, &str)] = &[
    // common
    ("common.btn_edit", "편집"),
    ("common.btn_delete", "삭제"),
    ("common.btn_cancel", "취소"),
    ("common.btn_close", "닫기"),
    ("common.shortcut_tip", "{action} ({key})"),
    ("common.target_error", "{target}: {error}"),
    // about
    ("about.title", "{app} 정보"),
    ("about.version", "버전 {version}"),
    (
        "about.description",
        "{os} 라우팅 테이블을 조회하고, 라우트와 영구 라우트를 추가·편집·삭제하는 도구",
    ),
    ("about.name_license", "라이선스"),
    ("about.name_copyright", "저작권"),
    ("about.name_links", "링크"),
    ("about.third_party", "서드파티 라이선스"),
    ("about.btn_open_notices", "열기"),
    (
        "about.notices_missing",
        "{file} 파일이 실행 파일 옆에 없습니다.",
    ),
    ("about.product_page", "{app} 제품 페이지"),
    ("about.product_url", "https://dhplab.com/ko/routeworker/"),
    ("about.repository", "GitHub 저장소"),
    // settings
    ("settings.title", "설정"),
    ("settings.lang", "언어"),
    ("settings.lang_system", "시스템 설정 따름"),
    // status
    ("status.ready", "준비"),
    ("status.applying", "적용 중…"),
    (
        "status.auth_waiting",
        "인증 대기 중… ({seconds}초) · 인증 창이 떠 있으면 암호를 입력하세요",
    ),
    ("status.refreshed", "새로 고침됨"),
    ("status.shown", "{total}개 중 {shown}개 표시"),
    ("status.selected", "선택 {count}개"),
    ("status.persistent", "영구 {count}개"),
    ("status.priv_admin", "관리자"),
    (
        "status.priv_admin_tip",
        "관리자 권한으로 실행 중이라 라우트를 바꿀 수 있습니다",
    ),
    ("status.priv_standard", "일반 권한"),
    ("status.edit_auth", "편집 가능(인증 필요)"),
    (
        "status.edit_auth_tip",
        "라우트를 바꿀 때마다 polkit 인증 창이 뜹니다",
    ),
    ("status.read_only", "읽기 전용"),
    ("status.read_only_appimage", "읽기 전용(AppImage)"),
    (
        "status.copied_commands",
        "명령 {count}개를 클립보드에 복사했습니다",
    ),
    (
        "status.copied_commands_one",
        "명령 {count}개를 클립보드에 복사했습니다",
    ),
    // result
    ("result.route_added", "라우트 {target} 추가됨"),
    ("result.route_changed", "라우트 {target} 변경됨"),
    ("result.persistent_suffix", "{message} (영구 라우트로 저장)"),
    ("result.route_deleted", "라우트 {target} 삭제됨"),
    ("result.routes_deleted", "라우트 {count}개 삭제됨"),
    ("result.routes_deleted_one", "라우트 {count}개 삭제됨"),
    ("result.persistent_deleted", "영구 라우트 {target} 삭제됨"),
    // error
    ("error.op_failed", "{op} 실패 · {reason}"),
    ("error.op_failed_code", "{op} 실패 · {reason} (오류 {code})"),
    (
        "error.auth_canceled",
        "인증을 취소해 라우트를 바꾸지 않았습니다",
    ),
    (
        "error.delete_partial_canceled",
        "라우트 {deleted}개를 삭제했습니다 · 인증을 취소해 나머지 {canceled}개는 바꾸지 않았습니다",
    ),
    (
        "error.delete_partial",
        "{deleted}개 삭제, {failed}개 실패 · {first_error}",
    ),
    (
        "error.delete_partial_failed_canceled",
        "{deleted}개 삭제, {failed}개 실패 · {first_error} (인증 취소로 {canceled}개는 바꾸지 않음)",
    ),
    (
        "error.active_changed_but",
        "활성 라우트를 변경했습니다 · {error}",
    ),
    (
        "error.active_applied_but",
        "활성 라우트를 적용했습니다 · {error}",
    ),
    (
        "error.active_deleted_but",
        "활성 라우트를 삭제했습니다 · {error}",
    ),
    (
        "error.persistent_removed_but",
        "영구 라우트를 삭제했습니다 · {error}",
    ),
    (
        "error.persistent_removed_canceled",
        "영구 라우트를 삭제했습니다 · 인증을 취소해 지금 쓸 라우트는 추가하지 않았습니다",
    ),
    (
        "error.persistent_saved_canceled",
        "영구 라우트로 저장했습니다 · 인증을 취소해 기존 라우트는 삭제하지 않았습니다",
    ),
    (
        "error.persistent_saved_delete_failed",
        "영구 라우트로 저장했습니다 · {error}",
    ),
    (
        "error.new_added_delete_failed",
        "새 라우트를 추가했습니다 · {error}",
    ),
    (
        "error.new_added_canceled",
        "새 라우트를 추가했습니다 · 인증을 취소해 기존 라우트는 삭제하지 않았습니다",
    ),
    (
        "error.job_thread_died",
        "작업 스레드가 비정상 종료했습니다. 새로 고친 뒤 상태를 확인하세요",
    ),
    // op (오류 틀 안의 작업 이름)
    ("op.add_route", "라우트 추가"),
    ("op.delete_route", "라우트 삭제"),
    ("op.delete_old_route", "기존 라우트 삭제"),
    ("op.change_route", "라우트 변경"),
    ("op.change_metric", "메트릭 변경"),
    ("op.read_routes", "라우팅 테이블 조회"),
    ("op.read_interfaces", "인터페이스 조회"),
    ("op.read_addresses", "주소 조회"),
    ("op.persistent_read", "영구 라우트 조회"),
    ("op.persistent_save", "영구 라우트 저장"),
    ("op.persistent_delete", "영구 라우트 삭제"),
    ("op.restart_admin", "관리자로 다시 시작"),
    ("op.find_exe", "실행 파일 경로 확인"),
    ("op.start_job", "작업 스레드 만들기"),
    ("op.open_notices", "{file} 열기"),
    ("op.save_settings", "설정 저장"),
    ("op.netlink_open", "netlink 소켓 열기"),
    ("op.dbus_connect", "시스템 D-Bus 연결"),
    ("op.nm_read", "NetworkManager 조회"),
    ("op.nm_read_devices", "NetworkManager 인터페이스 조회"),
    ("op.nm_read_profiles", "NetworkManager 연결 프로필 조회"),
    ("op.apply_now", "{interface}에 바로 적용"),
];

const EN: &[(&str, &str)] = &[
    // common
    ("common.btn_edit", "Edit"),
    ("common.btn_delete", "Delete"),
    ("common.btn_cancel", "Cancel"),
    ("common.btn_close", "Close"),
    ("common.shortcut_tip", "{action} ({key})"),
    ("common.target_error", "{target}: {error}"),
    // about
    ("about.title", "About {app}"),
    ("about.version", "Version {version}"),
    (
        "about.description",
        "A tool to view the {os} routing table and to add, edit and delete routes and persistent routes",
    ),
    ("about.name_license", "License"),
    ("about.name_copyright", "Copyright"),
    ("about.name_links", "Links"),
    ("about.third_party", "Third-party licenses"),
    ("about.btn_open_notices", "Open"),
    (
        "about.notices_missing",
        "{file} is not next to the program.",
    ),
    ("about.product_page", "{app} product page"),
    ("about.product_url", "https://dhplab.com/routeworker/"),
    ("about.repository", "GitHub repository"),
    // settings
    ("settings.title", "Settings"),
    ("settings.lang", "Language"),
    ("settings.lang_system", "System"),
    // status
    ("status.ready", "Ready"),
    ("status.applying", "Applying…"),
    (
        "status.auth_waiting",
        "Waiting for authentication… ({seconds} s) · If an authentication window is open, enter your password",
    ),
    ("status.refreshed", "Refreshed"),
    ("status.shown", "Showing {shown} of {total}"),
    ("status.selected", "{count} selected"),
    ("status.persistent", "{count} persistent"),
    ("status.priv_admin", "Administrator"),
    (
        "status.priv_admin_tip",
        "Running as administrator, so routes can be changed",
    ),
    ("status.priv_standard", "Standard user"),
    ("status.edit_auth", "Editable (authentication required)"),
    (
        "status.edit_auth_tip",
        "Each change asks for authentication in a polkit window",
    ),
    ("status.read_only", "Read-only"),
    ("status.read_only_appimage", "Read-only (AppImage)"),
    (
        "status.copied_commands",
        "Copied {count} commands to the clipboard",
    ),
    (
        "status.copied_commands_one",
        "Copied {count} command to the clipboard",
    ),
    // result
    ("result.route_added", "Route {target} added"),
    ("result.route_changed", "Route {target} changed"),
    (
        "result.persistent_suffix",
        "{message} (saved as a persistent route)",
    ),
    ("result.route_deleted", "Route {target} deleted"),
    ("result.routes_deleted", "{count} routes deleted"),
    ("result.routes_deleted_one", "{count} route deleted"),
    (
        "result.persistent_deleted",
        "Persistent route {target} deleted",
    ),
    // error
    ("error.op_failed", "Could not {op} · {reason}"),
    (
        "error.op_failed_code",
        "Could not {op} · {reason} (error {code})",
    ),
    (
        "error.auth_canceled",
        "Authentication was canceled, so no route was changed",
    ),
    (
        "error.delete_partial_canceled",
        "{deleted} deleted · {canceled} not changed because authentication was canceled",
    ),
    (
        "error.delete_partial",
        "{deleted} deleted, {failed} failed · {first_error}",
    ),
    (
        "error.delete_partial_failed_canceled",
        "{deleted} deleted, {failed} failed · {first_error} ({canceled} not changed because authentication was canceled)",
    ),
    (
        "error.active_changed_but",
        "Changed the active route · {error}",
    ),
    (
        "error.active_applied_but",
        "Applied the active route · {error}",
    ),
    (
        "error.active_deleted_but",
        "Deleted the active route · {error}",
    ),
    (
        "error.persistent_removed_but",
        "Deleted the persistent route · {error}",
    ),
    (
        "error.persistent_removed_canceled",
        "Deleted the persistent route · Authentication was canceled, so the non-persistent route was not added",
    ),
    (
        "error.persistent_saved_canceled",
        "Saved as a persistent route · Authentication was canceled, so the old route was not deleted",
    ),
    (
        "error.persistent_saved_delete_failed",
        "Saved as a persistent route · {error}",
    ),
    (
        "error.new_added_delete_failed",
        "Added the new route · {error}",
    ),
    (
        "error.new_added_canceled",
        "Added the new route · Authentication was canceled, so the old route was not deleted",
    ),
    (
        "error.job_thread_died",
        "The worker thread stopped unexpectedly. Refresh and check the current state",
    ),
    // op (verb phrases inside the error template)
    ("op.add_route", "add the route"),
    ("op.delete_route", "delete the route"),
    ("op.delete_old_route", "delete the old route"),
    ("op.change_route", "change the route"),
    ("op.change_metric", "change the metric"),
    ("op.read_routes", "read the routing table"),
    ("op.read_interfaces", "read interfaces"),
    ("op.read_addresses", "read addresses"),
    ("op.persistent_read", "read persistent routes"),
    ("op.persistent_save", "save the persistent route"),
    ("op.persistent_delete", "delete the persistent route"),
    ("op.restart_admin", "restart as administrator"),
    ("op.find_exe", "find the program's path"),
    ("op.start_job", "start a worker thread"),
    ("op.open_notices", "open {file}"),
    ("op.save_settings", "save the settings"),
    ("op.netlink_open", "open the netlink socket"),
    ("op.dbus_connect", "connect to the system D-Bus"),
    ("op.nm_read", "read NetworkManager"),
    ("op.nm_read_devices", "read NetworkManager interfaces"),
    (
        "op.nm_read_profiles",
        "read NetworkManager connection profiles",
    ),
    ("op.apply_now", "apply to {interface} now"),
];
