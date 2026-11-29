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
  - pkexec 종료 코드 126 은 "인증 취소", 127 은 "권한을 얻지 못함" 이다.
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

- 순수 테스트: 파서·검증·선택 규칙·도우미 명령 검증·NM 설정 변환.
- (보조) 컨테이너 밖에서 돌리는 netlink·도우미 시험은 시험 바이너리가 자신을 **user+net 네임스페이스 안에서 다시 실행**해서 그 안에서만 라우트를 바꾼다.
  - dummy 장치를 쓴다.
  - 안쪽에서는 netns 가 호스트와 다른지 먼저 확인하고, 같으면 아무것도 하지 않는다.
  - 네임스페이스를 만들 수 없으면 SKIP 으로 통과한다. 일반 터미널은 AppArmor 제한(`kernel.apparmor_restrict_unprivileged_userns=1`)으로 SKIP 이고, VS Code 터미널에서는 돈다.
- 도우미는 네임스페이스 안에서 pkexec 없이 직접 실행해 시험한다.
- NM 시험:
  - 단위 시험은 가짜 NM(비공개 dbus-daemon)으로 한다.
  - 통합 시험은 **컨테이너 안의 진짜 NM** 으로 `dummy` 장치를 대상으로 한다.
  - 호스트 시스템 버스의 NM 은 읽기만 한다.
- Windows 회귀: Ubuntu 에서 `--target x86_64-pc-windows-msvc` clippy·테스트 컴파일. 화면은 소유자 Windows PC 에서 본다.
- 화면 확인: Xvfb 에서 Linux 판을 띄운다. 라우트 목록은 실제 호스트의 것을 읽기만 한다.

## 8. 화면 차이 (PlatformCaps)

- 메트릭: 합산 열, 폼의 "실제 값 = 이 값 + 인터페이스 메트릭" 안내, "route print" 비교 툴팁을 Linux 에서는 뺀다.
- 권한:
  - 상태줄 "관리자/일반 사용자" → Linux 는 "편집 가능(인증 필요)" / "보기 전용(AppImage)"
  - "관리자 권한으로 다시 시작" 버튼 → Linux 는 없음. 편집할 때 pkexec 인증 창이 뜬다.
- 명령 복사: `ip route add 10.0.0.0/8 via 192.168.0.1 dev eth0 metric 50 proto static`.
- 영구 탭: NM 연결별로 묶어 보이고, 저장 위치(프로필 이름)를 함께 표시한다.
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

## 10. 단계

1. **구조 정리**(Windows 동작 불변): Cargo 의존성 OS 구분, `model.rs` / `platform/` 분리, `RouteKind`·`PlatformCaps` 도입, Linux 는 빈 백엔드로 빌드만 된다. Windows 대상 clippy 로 회귀 확인.
2. **Linux 지금 라우트**: netlink 읽기, 도우미와 polkit 정책, 화면 caps 분기, netns 시험.
3. **NM 영구 라우트**: zbus 클라이언트, 가짜 NM 시험, 영구 탭.
4. **패키징**: build-linux.sh, .deb, AppImage(보기 전용), 고지.
5. **확인**: Xvfb 화면, 소유자 실기기(도우미 인증·NM 저장은 소유자가 직접 해 본다), Windows 판 회귀(소유자 Windows PC).
