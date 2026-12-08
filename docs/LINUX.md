# RouteWorker Linux 판 설계 (2026-11-29)

Windows 판의 화면과 규칙은 그대로 두고, 라우팅을 다루는 부분만 OS 별로 나눈다.
조사 근거는 2026-11-29 Ubuntu PC 세션의 조사 결과이고, 이 문서의 결정은 소유자 확인을 받았다.

## 1. 소유자 결정 (2026-11-29)

- 1차부터 **NetworkManager 영구 라우트**를 넣는다. NM 이 관리하지 않는 장치·배포판에서는 영구 기능을 숨기고 이유를 안내한다.
- 권한은 **작은 도우미 + pkexec**(polkit `auth_admin_keep`, 한 번 인증하면 약 5분 유지)로 얻는다. 화면은 일반 권한으로 돈다.
- 배포는 **.deb + AppImage**다. 도우미는 .deb 에만 설치되므로, AppImage 는 **보기 전용**이다(화면에 안내).

## 2. 범위 (1차)

- Linux x86_64(목표 Ubuntu 22.04+ / Debian 12+, glibc 2.35 기준 빌드 — PDFWorker 와 같음).
- 지금 라우트: main 테이블의 IPv4·IPv6 보기·추가·편집(메트릭·게이트웨이)·삭제, 다중 선택 삭제.
- 표시하지만 편집하지 않는 것:
  - blackhole / unreachable / prohibit 라우트
  - 다중 경로·nhid 라우트(보기와 통째 삭제만)
  - `local` 등 다른 테이블(필터로 보기)
  - `ip rule`(넣지 않음)
- 영구 라우트: NetworkManager 연결 프로필의 `ipv4.routes` / `ipv6.routes` 보기·추가·삭제.

## 3. 구조

- `src/model.rs`(공통): `Route`, `Interface`, `RouteKey`, `RouteKind`(정규화한 종류), 주소 파서·검증, 순수 테스트. `route.rs` 의 공통 부분이 여기로 온다.
- `src/platform/mod.rs`: OS 별 구현을 고르는 경계와 `PlatformCaps`(화면이 숨기거나 바꿀 것).
  - `interface_metric`: Windows 만 true. 합산 메트릭 열·폼 안내가 이 값에 따른다.
  - `persistent`: Windows 레지스트리 / Linux NM 사용 가능 여부.
  - `edit_mode`: Windows 는 관리자 재실행, Linux 는 도우미(.deb) 또는 보기 전용(AppImage).
  - `command_style`: 명령 복사 모양(`route ADD`·`netsh` / `ip route add`).
- `src/platform/windows.rs`: 지금의 IP Helper·레지스트리·UAC 코드를 옮긴다. **동작은 바꾸지 않는다.**
- `src/platform/linux/`:
  - `routes.rs`: netlink 읽기(일반 권한).
  - `helper_client.rs`: 쓰기는 도우미를 거친다.
  - `nm.rs`: NetworkManager D-Bus.
- `src/bin/routeworker-helper.rs`(Linux 전용): 라우트를 바꾸는 도우미.
- `RouteKey` 는 Linux 에서 **메트릭(과 테이블)을 포함**한다. 같은 목적지·게이트웨이·장치에 메트릭만 다른 라우트가 함께 있을 수 있다.

## 4. 커널 API

- `netlink-packet-route` `=0.34.0` + `netlink-sys` 0.9 동기 소켓. tokio 없음, 의존성 13개, 모두 MIT·Apache·BSD.
- 1.0 정식이 나오면 옮긴다(지금은 1.0.0-rc2).
- 오류 매핑(실측): EEXIST(17) 이미 있음, ESRCH(3) 없음, ENETUNREACH(101) 게이트웨이가 서브넷 밖, EPERM(1) 권한 없음. 화면 문구는 이 넷을 따로 안내한다.
- 의미 차이(실측):
  - 메트릭은 `RTA_PRIORITY` 하나다. 인터페이스 메트릭이 없으므로 합산 열을 없앤다. IPv6 에서 0 은 1024 로 저장된다.
  - **메트릭은 라우트 키의 일부다.**
    - 같은 키에 게이트웨이만 바꿀 때: 그 라우트가 하나뿐이면 `NLM_F_REPLACE`(원자적).
    - 메트릭이나 키가 바뀔 때: "추가(EXCL) → 옛 라우트를 메트릭·테이블까지 정확히 지정해 삭제".
    - 같은 키 라우트가 여럿이면 편집을 막는다.
  - 캐리어만 끊긴 장치의 라우트는 `linkdown` 으로 남는다. Windows 의 "연결 끊긴 인터페이스" 처럼 기본 숨김, 보이면 흐리게 표시한다. 관리상 down 된 장치의 라우트는 커널이 지운다.
  - on-link 판정은 "게이트웨이 없음"이다. IPv6 연결 라우트는 scope universe 로 나온다.
  - 프로토콜 표시: kernel(시스템), boot(수동), static(정적), dhcp, ra. RouteWorker 가 추가하는 라우트는 항상 `static` 이다.

## 5. 권한: 도우미

- 설치 경로: `/usr/lib/routeworker/routeworker-helper`(.deb).
- polkit 정책: `/usr/share/polkit-1/actions/com.dhplab.routeworker.policy`
  - action id `com.dhplab.routeworker.modify-routes`
  - `allow_active=auth_admin_keep`, `allow_inactive=auth_admin`, `allow_any=no`
  - `org.freedesktop.policykit.exec.path` 를 위 경로로 둔다.
- 실행: 화면이 `pkexec /usr/lib/routeworker/routeworker-helper` 를 띄우고, 표준 입력으로 **한 줄에 하나의 JSON 명령**을 보낸다. 응답도 한 줄 JSON 이다.
  - 다중 삭제처럼 여러 명령은 한 번 띄운 도우미에 차례로 보낸다(인증 한 번).
- 도우미가 받는 것은 다음뿐이고, 나머지는 모두 거부한다.
  - main 테이블의 unicast 라우트 추가·교체·삭제, 프로토콜 `static`.
  - 삭제는 목적지·접두사·게이트웨이·장치·메트릭·테이블을 모두 지정해야 한다.
- 도우미가 하지 않는 것: 셸 실행, 파일 경로를 받는 일, 환경 변수에 기대는 일.
- 도우미 쪽에서도 입력을 다시 검증한다.
- 오류는 errno 와 짧은 문구로 돌려준다.
- **구현된 규칙(2단계)**:
  - 추가·교체는 언제나 `proto static`, unicast, TOS 0 이다.
  - 교체는 `NLM_F_CREATE` 없이 보낸다. 도우미가 먼저 커널 표를 다시 읽어, 그 목적지·메트릭의 단일 경로 unicast 라우트가 정확히 하나일 때만 한다(없으면 ESRCH, 여럿이면 ENOTUNIQ).
  - **삭제는 정확히 일치하는 main 테이블 unicast 라우트면 프로토콜과 상관없이 허용한다.** DHCP·커널 라우트도 지울 수 있다(Windows 판과 같음, 2026-11-29 메인 세션 결정).
  - 삭제 형식은 세 가지다: 단일 경로, 다중 경로 전체(다음 홉 2~32개), nexthop 객체(`nhid`).
  - 커널이 "아무거나"로 해석하는 값(IPv6 메트릭 0, 프로토콜 0)은 거부한다. 지우기 전에 정확히 일치하는 라우트가 있는지 확인한다.
  - 한 줄은 4096 바이트, 한 번 실행에 명령 1024개까지다.
  - pkexec 종료 코드 126 은 "인증 취소", 127 은 "권한을 얻지 못함" 이다. 취소는 실패가 아니므로 화면에는 "실패" 접두어와 pkexec 원문 없이 "인증을 취소해 라우트를 바꾸지 않았습니다." 만 경고색 안내로 보인다 (일부가 이미 적용된 묶음 작업이면 그 사실도 함께 알린다).
- 코드 배치: `src/platform/linux/{netlink,proto}.rs` 를 앱과 도우미(`src/bin/routeworker-helper.rs`)가 `#[path]` 로 함께 쓴다.
- 시험 전용 환경 변수(일반 사용에서는 무시된다):
  - `ROUTEWORKER_TEST_HELPER`: debug 빌드에서 root 일 때만 pkexec 없이 도우미를 바로 부른다.
  - `ROUTEWORKER_CONTAINER_TESTS=1`: `/.dockerenv` 와 호스트 이름 `routeworker-test` 와 root 를 모두 만족할 때만 라우트를 바꾸는 시험을 켠다.
- Windows 빌드에도 빈 `routeworker-helper.exe` 가 생긴다. Windows 릴리스 zip 에는 넣지 않는다.
- 도우미가 없으면 Linux 판은 보기 전용으로 돈다. AppImage 이거나 설치되지 않은 경우다. 상단 안내 띠로 알린다.

## 6. 영구 라우트: NetworkManager

- NM D-Bus(`zbus` blocking, tokio 없음)를 화면 프로세스에서 직접 부른다. 권한은 NM 자체 polkit(`settings.modify.system`)이 묻는다. **도우미를 거치지 않는다.**
- 장치를 관리하는 것이 NM 인지 확인한다. 아니면 그 장치의 영구 기능은 끄고 이유를 보인다(systemd-networkd, ifupdown 등).
- 보기: 연결 프로필(`Settings.Connection.GetSettings`)의 `ipv4.route-data` / `ipv6.route-data` 를 장치별로 보인다.
- 추가·삭제: `Update2`(`TO_DISK`)로 프로필을 고친 뒤 활성 장치에 `Reapply` 한다.
  - NM 이 자동으로 만든 메모리 전용 연결(Unsaved)에 저장하면 디스크에 새 프로필이 생긴다. 확인 창에서 이것을 알린다.
- Windows 의 `route -p`("지금 + 영구")와 같은 의미로 동작한다. "영구"로 추가하면 NM 프로필에 넣고 Reapply 하며, 이때 라우트는 NM 이 설치한다.
- **NM 과 "남의 라우트"(Docker 컨테이너 안 실측, NM 1.46)**:
  - NM 이 관리하는 장치에 netlink 로 직접 넣은 라우트(프로필에 없는 것)는 지워진다. 경우는 Reapply(프로필 변경이 있든 없든), 재연결, `con up`, `dev disconnect` 후 재연결이다.
  - 다음 라우트는 남는다: 가만히 둔 경우, NM 이 관리하지 않는 장치, main 이 아닌 테이블.
  - 프로필 라우트와 목적지·게이트웨이·메트릭이 같으면 NM 이 그 라우트를 자기 것으로 삼는다.
  - DHCP 갱신 때의 동작은 실기기 확인 항목이다.
  - 화면 대응:
    - NM 이 관리하는 장치에 "지금만" 추가하면 "NM 이 다시 적용하거나 재연결할 때 사라집니다 — 영구로 저장하려면 영구 추가를 쓰세요" 안내를 띄운다.
    - 영구 추가는 프로필에 넣고 Reapply 한다. 그러면 NM 이 라우트를 설치하고 지키므로 netlink 로 따로 넣지 않는다.
- **Ubuntu 의 저장 위치**: `Update2(TO_DISK)` 는 netplan 을 통해 `/etc/netplan/90-NM-<uuid>.yaml` 로 쓰인다. `/etc/NetworkManager/system-connections/` 가 아니다. 화면의 "저장 위치" 표시와 문서에 반영한다.
- `Update2` 는 설정 전체를 바꾼다. 일부만 보내면 MissingSetting 이 난다. 그래서 기존 설정을 읽어 그대로 두고 `route-data` 만 고친다(구식 `routes` 키는 뺀다).
- **추가 실측(3단계, NM 1.46 컨테이너)**:
  - **외부 연결(Flags=15, NM 이 만들지 않고 넘겨받은 연결)을 `TO_DISK` 로 저장하면 NM 이 장치를 꺼 버린다**(링크 DOWN, 주소·라우트 삭제, unmanaged). 이어지는 Reapply 는 NotActive 로 실패한다. 그래서 외부 연결은 영구 저장을 거부한다. 실제 PC 에서는 docker0·br-* 같은 장치가 여기에 해당한다.
  - `GetSettings` 는 구식 `routes`/`addresses` 키도 함께 돌려준다. 손대지 않은 주소 계열의 구식 `routes` 를 되돌려 보내면 NM 이 그것을 써서 `route-data` 속성(예: IPv6 `table=100`)이 사라진다. 그래서 두 주소 계열 모두에서 `routes` 를 빼고, `address-data` 가 있으면 `addresses` 도 뺀다.
  - 메모리 전용(Unsaved) 연결이나 NM 이 자동으로 만든 연결을 저장해도 장치는 연결된 채로 남고, 플래그는 0 이 된다. DHCP 임대와 기본 라우트도 유지된다.
  - Ubuntu 의 `Filename` 은 `/run/NetworkManager/system-connections/netplan-*.nmconnection` 을 가리킨다. 실제로 쓰이는 파일은 `/etc/netplan/90-NM-<uuid>.yaml` 이다. 저장 여부는 `Filename` 이 아니라 Unsaved 플래그로 판단한다.
  - 영구 삭제는 Reapply 로 **활성 라우트도 함께 지운다.** Windows 의 "현재 활성 라우트는 유지" 와 다르므로 문구를 OS 별로 둔다.
  - 권한 없는 사용자: Update2 는 `Settings.PermissionDenied`, Reapply 는 `network-control` 로 거부되고, NM 의 polkit 이 묻는다. 데스크톱에서 실제 인증 창은 소유자가 확인한다.
  - 쓰기 호출은 polkit 암호 입력을 기다리느라 오래 걸릴 수 있다(최대 180초). 그러므로 화면 스레드가 아니라 작업 스레드에서 부른다.
- **화면 규칙 (3단계 구현, `src/app.rs` 의 `profiles_apply` / `profiles_delete`)**:
  - 영구 추가를 막는 경우(폼의 적용 버튼이 꺼지고 이유가 보인다):
    - NM 정보를 아직 못 읽었을 때
    - NM 이 모르거나 관리하지 않는 장치
    - 활성 프로필이 없는 장치
    - 외부 연결
  - 영구 추가 폼에는 저장할 프로필과 저장 위치가 보이고, 두 가지 경고가 붙는다.
    - 메모리 전용 연결이면 "디스크에 새 프로필이 생긴다".
    - 언제나 "Reapply 가 이 장치에서 프로필에 없는 라우트를 지운다".
  - 활성 라우트와 프로필 항목을 짝짓는 기준: 목적지, 게이트웨이(없으면 on-link), 장치, 테이블, 메트릭. 항목에 메트릭이 없으면 메트릭은 보지 않는다. 항목에 테이블이 없으면 main 으로 본다. 짝이 있으면 활성 탭의 "영구" 열에 표시한다.
  - **순서**: Reapply 가 프로필에 없는 라우트를 지우므로, 도우미로 넣는 일은 언제나 NM 쓰기 **뒤에** 한다.
  - 편집은 네 경우로 나뉜다:
    - 영구 항목을 영구로 편집: 프로필 안에서 바꾼다. 새 항목을 먼저 넣고, 성공하면 옛 항목을 지운다.
    - 영구 항목을 "지금만"으로 편집: 프로필에서 지운다(NM 이 옛 라우트를 지운다). 그 뒤 도우미로 새 라우트를 넣는다.
    - "지금만" 라우트를 영구로 편집: 프로필에 넣고 Reapply 한다. 옛 라우트가 남아 있고 키가 다르면 도우미로 정확히 지운다.
    - "지금만" 라우트를 "지금만"으로 편집: 4절의 netlink 편집 그대로.
  - 여러 개를 함께 지울 때의 순서:
    1. 프로필에 없는 라우트를 도우미 한 번(인증 한 번)으로 먼저 지운다.
    2. 프로필 항목을 프로필마다 한 번 저장하고 Reapply 한다.
    3. 일부가 실패해도 나머지는 계속하고, 실패한 것을 모아 보인다.
  - 영구 탭에서 항목을 지우면 활성 라우트도 함께 지워진다(Reapply). 탭 위 안내와 확인 창에 이것을 적는다.
  - Linux 삭제 확인 창은 라우트를 만든 곳에 따라 "다시 생길 수 있음"을 안내한다.
    - proto kernel: 주소를 다시 설정하면 다시 생긴다.
    - DHCP·RA: 임대 갱신이나 라우터 광고 때 다시 생길 수 있다.
    - 그 밖의 라우트: 그것을 만든 프로그램이 다시 만들 수 있다.
  - 도우미와 NM 쓰기는 작업 스레드에서 돈다(`PlatformCaps::background_writes`, Windows 는 v0.2.1 처럼 화면 스레드).
    - 도는 동안 편집 버튼은 꺼진다.
    - 상태줄은 처음 1초 동안 "적용 중…", 그 뒤로 "인증 대기 중… (N초)" 이다. 실제 인증 창이 떴는지는 알 수 없어서 시간으로만 나눈다.
  - NM 상태는 자동 새로 고침(3초)과 별도로 백그라운드 스레드에서 최대 10초마다 다시 읽는다. 변경 직후와 "새로 고침" 버튼은 바로 읽는다.

## 7. 시험 (이 PC 의 실제 네트워크를 절대 바꾸지 않는다)

- **기본 시험 환경은 Docker 컨테이너**다(`tools/linux-test/`, 사용법은 그 폴더의 README).
  - 컨테이너는 `--cap-add NET_ADMIN` 만 받아 자기 네트워크 네임스페이스에서 돈다(`--privileged`·호스트 네트워크 없음).
  - 그 안에서 실제 netlink 라우트, 진짜 NetworkManager(dbus·polkitd 포함), pkexec·polkit 정책, Xvfb 를 시험한다.
  - 저장소는 읽기 전용으로 마운트하고, 빌드는 `routeworker-cache` 볼륨에서 한다.
  - 시험 전후로 `run.sh host-snapshot` 으로 호스트 라우트·NM 연결이 그대로인지 확인한다.
  - 기존 다른 컨테이너(`telit_sandbox_builder` 등)는 건드리지 않는다.
- 컨테이너에서 할 수 없는 것은 소유자 데스크톱에서 확인한다.
  - polkit 인증 창(암호 입력과 `auth_admin_keep`): 컨테이너에 logind 세션이 없어 인증 에이전트를 부르지 못한다.
  - DHCP 갱신
  - 실제 캐리어 끊김
- **소유자 데스크톱 확인 결과 (2026-11-30, Ubuntu 26.04 GNOME Wayland, .deb 0.2.1-1, 소유자 승인 아래 실제 PC)**:
  - .deb 설치와 실행이 됐다. Wayland 에서 바로 뜨고, 앱 목록에서 실행해도 뜬다(.desktop 의 app_id 가 맞는다).
  - 독 아이콘은 맞게 붙는다. 창 제목 줄에는 아이콘이 없는데, GNOME 은 제목 줄에 앱 아이콘을 그리지 않으므로 정상이다.
  - 처음 편집할 때 pkexec 인증 창이 뜬다. 같은 앱 안에서 이어서 한 편집과 삭제(약 30초 안)는 다시 묻지 않았다(`auth_admin_keep`).
  - **`auth_admin_keep` 은 앱 프로세스 단위다.** 앱을 다시 띄우면 5분이 안 지났어도 다시 묻는다. polkit 이 주체를 `unix-process`(앱 PID)로 기록하기 때문이다.
  - 인증 창에서 취소하면 pkexec 이 "Request dismissed" 로 끝나고 라우트는 바뀌지 않는다.
  - NM 영구 추가와 삭제(임시 dummy 연결)는 활성 로컬 세션에서 암호를 묻지 않았다(Ubuntu 기본 정책). Update2 + Reapply 로 커널 라우트가 생기고 지워졌다.
  - AppImage 를 FUSE 로 실행하면, .deb 가 설치된 PC 에서도 "보기 전용(AppImage)" 로 나온다.
  - 시험 전후로 호스트의 라우트, NM 연결, netplan 파일이 같다(임시 dummy 연결은 지웠다).
  - GNOME Wayland 는 XTEST 로 흉내 낸 클릭을 X 프로그램에 전달하지 않는다(원격 조작을 허용해도 그렇다). 그래서 실제 데스크톱 화면 조작은 소유자가 했다. 자동 화면 시험은 Xvfb 에서 한다.

- 순수 테스트: 파서·검증·선택 규칙·도우미 명령 검증·NM 설정 변환.
- (보조) 컨테이너 밖에서 돌리는 netlink·도우미 시험은 시험 바이너리가 자신을 **user+net 네임스페이스 안에서 다시 실행**해서 그 안에서만 라우트를 바꾼다.
  - dummy 장치를 쓴다.
  - 안쪽에서는 netns 가 호스트와 다른지 먼저 확인하고, 같으면 아무것도 하지 않는다.
  - 네임스페이스를 만들 수 없으면 SKIP 으로 통과한다. 일반 터미널은 AppArmor 제한(`kernel.apparmor_restrict_unprivileged_userns=1`)으로 SKIP 이고, VS Code 터미널에서는 돈다.
- 도우미는 네임스페이스 안에서 pkexec 없이 직접 실행해 시험한다.
- NM 시험:
  - 단위 시험은 NM 설정 사전 변환과 스냅샷(가짜 프로필·장치 목록)으로 한다. 가짜 dbus-daemon 은 쓰지 않았다. 진짜 NM 을 컨테이너에서 쓸 수 있어서다.
  - 통합 시험은 **컨테이너 안의 진짜 NM** 으로 `dummy` 장치를 대상으로 한다(`tools/linux-test/tests/t4-nm-rust.sh`).
    - `nm::container_tests`: 읽기, 저장, Reapply, 외부 연결 거부, 메모리 전용 연결 저장
    - `app::container_tests`: 화면이 부르는 함수로 영구 추가·편집·한 번에 삭제를 하고, 프로필과 커널 표를 둘 다 확인한다.
  - 호스트 시스템 버스의 NM 은 읽기만 한다.
- Windows 회귀: Ubuntu 에서 `--target x86_64-pc-windows-msvc` clippy·테스트 컴파일. 화면은 소유자 Windows PC 에서 본다.
- 화면 확인: Xvfb 에서 Linux 판을 띄운다. 라우트 목록은 실제 호스트의 것을 읽기만 한다.

## 8. 화면 차이 (PlatformCaps)

- 메트릭: 합산 열, 폼의 "실제 값 = 이 값 + 인터페이스 메트릭" 안내, "route print" 비교 툴팁을 Linux 에서는 뺀다.
- 권한:
  - 상태줄 "관리자/일반 사용자" → Linux 는 "편집 가능(인증 필요)" / "보기 전용(AppImage)"
  - "관리자 권한으로 다시 시작" 버튼 → Linux 는 없음. 편집할 때 pkexec 인증 창이 뜬다.
- 명령 복사: `ip route add 10.0.0.0/8 via 192.168.0.1 dev eth0 metric 50 proto static`.
- 영구 탭(3단계 구현): NM 프로필별로 묶어 보인다.
  - 활성 프로필이 먼저, 그다음 이름순이다.
  - 묶음마다 장치, 저장 위치(netplan 파일, keyfile, 메모리 전용), 항목별 "현재 상태"(활성/비활성)를 표시한다.
  - 메모리 전용 프로필에는 재부팅하면 사라진다는 경고를 붙인다.
  - 편집은 활성 탭에서 하고, 영구 탭에는 삭제만 있다.
- 필터:
  - main 테이블(기본) / 모든 테이블
  - linkdown 숨김(기본)
  - IPv6 fe80::/64 숨김(기본, 끌 수 있음)
- 정보 창 문구: "Windows 라우팅 테이블" → OS 에 맞게 바꾼다.

## 9. 패키징

- PDFWorker `installer/build-linux.sh` 방식: cargo-zigbuild(glibc 2.35), cargo-deb, appimagetool.
- .deb 에 넣는 것:
  - `routeworker`, 도우미, polkit 정책
  - `.desktop`(`com.dhplab.routeworker`), 아이콘
  - `licenses/`(LICENSE, LICENSE-lucide, 서드파티 고지)
- .deb 의존성: Depends `libfontconfig1`, Recommends `fonts-noto-cjk`.
- 렌더러: Linux 판은 glow(크기·호환). Windows 판의 렌더러는 바꾸지 않는다.
- **구현된 모양(4단계)**:
  - `installer/build-linux.sh`(인자 없으면 .deb + AppImage, `--deb` 면 .deb 만) → `dist/RouteWorker-<버전>-linux-x64.deb`, `dist/RouteWorker-<버전>-linux-x64.AppImage`. 두 바이너리 모두 glibc 2.35 이하 요구를 검사하고,
    `HELPER_PATH` 와 정책의 `exec.path` 가 같은지, .deb 안의 도우미가 root 소유 0755 인지 확인한다.
  - 빌드 PC 경로 가리기(0.4.0 부터): 스크립트가 `RUSTFLAGS`(`--remap-path-prefix`)·`CFLAGS`(`-ffile-prefix-map`)를 스스로 걸고, 바이너리·.deb·AppDir 에 계정 이름·`$HOME`·`/home/` 이 남으면 실패한다. 의존성은 `cargo fetch --locked` 로 한 번 받고 나머지 cargo 는 `--frozen`. 절차는 AGENTS.md "Linux 릴리스 만들기".
  - .deb: `/usr/bin/routeworker`, `/usr/lib/routeworker/routeworker-helper`, `/usr/share/polkit-1/actions/com.dhplab.routeworker.policy`,
    `com.dhplab.routeworker.desktop`·`.metainfo.xml`, hicolor 아이콘(256 PNG, SVG), `/usr/share/doc/routeworker/`(copyright, LICENSE,
    LICENSE-lucide.txt, THIRD-PARTY-NOTICES.txt; 고지는 저장소에 커밋한 파일이고 AppImage 의 `usr/share/doc/routeworker/` 에도 같이 들어간다). postinst 는 없다(polkitd 가 actions 폴더를 스스로 다시 읽는다, 22.04·24.04 에서 확인).
  - Depends: `$auto` + dlopen 하는 것(fontconfig, xkbcommon(-x11), X11·X11-xcb·Xcursor·Xi, wayland-client·cursor·egl, EGL, GL) + `pkexec | policykit-1`.
    Recommends `fonts-noto-cjk`. **NetworkManager 는 Suggests 에만** 둔다(Recommends 는 apt 가 기본 설치하므로 systemd-networkd PC 에서 NM 이 네트워크를 가져갈 수 있다).
  - X11 WM_CLASS 는 `"", "com.dhplab.routeworker"`(winit 이 app_id 를 class 로 넣음) → `.desktop` 의 `StartupWMClass=com.dhplab.routeworker`.
  - AppImage 는 앱과 `libxkbcommon-x11`·`libxcb-xkb` 만 넣는다. 앱은 런타임의 `APPIMAGE` 변수(FUSE·`--appimage-extract-and-run`·
    `APPIMAGE_EXTRACT_AND_RUN=1` 모두 설정됨) 또는 실행 파일이 AppDir 모양(`<폴더>/usr/bin/routeworker` + `<폴더>/AppRun`, 푼
    `squashfs-root` 직접 실행)이면 `EditMode::AppImage` 로, .deb 의 도우미가 있어도 쓰지 않는다. 상태줄 "보기 전용(AppImage)".

## 10. 단계

진행: 1단계 479f33e, 2단계 4c8d0d2, 3단계 39ac519, 4단계 13cd73e (모두 컨테이너 시험 통과, 호스트 네트워크 불변). 5단계 Linux 데스크톱 확인 끝(2026-11-30, 7절). 남은 것은 Windows 판 회귀 확인(소유자 Windows PC)과 DHCP·캐리어 끊김.

1. **구조 정리**(Windows 동작 불변): Cargo 의존성 OS 구분, `model.rs` / `platform/` 분리, `RouteKind`·`PlatformCaps` 도입, Linux 는 빈 백엔드로 빌드만 된다. Windows 대상 clippy 로 회귀 확인.
2. **Linux 지금 라우트**: netlink 읽기, 도우미와 polkit 정책, 화면 caps 분기, netns 시험.
3. **NM 영구 라우트**: zbus 클라이언트, 가짜 NM 시험, 영구 탭.
4. **패키징**: build-linux.sh, .deb, AppImage(보기 전용), 고지.
5. **확인**: Xvfb 화면, 소유자 실기기(도우미 인증·NM 저장은 소유자가 직접 해 본다), Windows 판 회귀(소유자 Windows PC).
