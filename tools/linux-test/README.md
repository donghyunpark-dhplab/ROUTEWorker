# RouteWorker Linux 시험 환경 (Docker)

Linux 판의 라우트·NetworkManager·pkexec 시험은 **전부 이 컨테이너 안에서** 한다. 컨테이너는 자기만의 네트워크 네임스페이스를 가지므로
이 PC 의 라우팅 테이블과 네트워크 설정은 바뀌지 않는다. 설계는 `docs/LINUX.md` 5~7절.

## 사용법

```bash
tools/linux-test/run.sh build              # 이미지 routeworker-test:24.04 (약 2.2 GB, 처음 2~3분)
tools/linux-test/run.sh up                 # 컨테이너 routeworker-test 시작 (이미 있으면 시작만)
tools/linux-test/run.sh exec <명령...>     # 컨테이너 안에서 root 로 실행 (작업 디렉터리 /src)
tools/linux-test/run.sh user <명령...>     # 일반 사용자 tester 로 실행
tools/linux-test/run.sh shell              # 컨테이너 안 bash
tools/linux-test/run.sh cargo build        # cargo (target 은 볼륨 /cache/target)
tools/linux-test/run.sh down               # 컨테이너 삭제 (볼륨·이미지는 남김)
tools/linux-test/run.sh purge              # routeworker-* 네트워크·볼륨·이미지까지 삭제
tools/linux-test/run.sh host-snapshot      # 호스트 라우트·NM 프로필 읽기 전용 스냅샷 (전후 diff 용)
```

서비스(system dbus, polkitd, NetworkManager, Xvfb :99)는 systemd 없이 직접 띄운다. 컨테이너를 만들 때마다 한 번:

```bash
tools/linux-test/run.sh exec /src/tools/linux-test/start-services.sh
```

시험 스크립트는 `tests/` 에 있다(컨테이너 안에서 `bash /src/tools/linux-test/tests/<이름>` 로 실행):

| 파일 | 내용 |
| --- | --- |
| `t1-routes.sh` | dummy 장치와 eth0 게이트웨이 대역에서 IPv4/IPv6 라우트 추가·교체·삭제, 오류 코드 |
| `t2-nm.sh` | NM 프로필 + 정적 라우트 → `reapply` → 커널 확인 → 제거 |
| `t2b-foreign.sh` | **netlink 로 넣은 외부 라우트를 NM 이 지우는가** (reapply·재활성화·링크·시간 경과) |
| `t2c-isolation.sh` | 비관리 장치·다른 테이블의 외부 라우트는 영향받지 않는가 |
| `t2d-dbus.sh`, `nm_dbus.py` | D-Bus `Update2(TO_DISK)` + `Reapply` 흐름 (LINUX.md 6절 그대로) |
| `t3-polkit.sh` | polkit 정책 + pkexec (root, 일반 사용자 거부, 규칙으로 허용 흉내) |
| `../fixtures/` | 샘플 `.policy`, 가짜 도우미, 시험용 polkit 규칙 |

## 안전 장치

- 만드는 것은 모두 이름이 `routeworker-` 로 시작한다(컨테이너, 볼륨 `routeworker-cache`, 네트워크 `routeworker-net`, 이미지). 다른 컨테이너·이미지·볼륨은 건드리지 않는다.
- `--privileged`, `--network host`, 호스트 PID/IPC 공유, 호스트 `/run/dbus`·`/sys` 마운트를 **쓰지 않는다**. 추가 capability 는 `NET_ADMIN` 하나다.
- 저장소는 `/src` 에 **읽기 전용**으로 마운트한다. 빌드 결과와 cargo 캐시는 볼륨 `/cache` 에 둔다(저장소의 `target/` 은 쓰지 않는다).
- 컨테이너는 전용 브리지 네트워크(`172.30.57.0/24`, IPv6 `fd57:52:57::/64`)에 붙는다. 컨테이너 안의 NM 은 컨테이너의 dbus 에 붙으므로 호스트 NM 과 무관하다.
- 시험 전후에 `run.sh host-snapshot` 을 저장해 비교한다.

## 호스트에서 보이는 것 (Docker 자신의 부수 효과)

네트워크를 만들면 호스트에 Docker 브리지(`br-…`)와 그 대역 라우트, 컨테이너 veth 의 `fe80::/64` 라우트가 생기고, 호스트 NM 이 그 브리지를 메모리 전용 연결로 잡는다. 컨테이너 안에서 하는 라우트 변경은 호스트에 나타나지 않는다. `run.sh purge` 로 네트워크를 지우면 모두 사라진다.

## 되는 것

- 컨테이너 안 라우트 추가·삭제(IPv4/IPv6), dummy 장치, netlink 오류 코드 확인
- NM(`NetworkManager --no-daemon`)이 dummy 장치를 관리하고, 프로필 정적 라우트가 커널에 반영·제거됨 (nmcli 와 D-Bus 모두)
- polkitd + 샘플 정책 검증(`pkaction`), root 의 pkexec, 일반 사용자의 거부, 규칙으로 허용했을 때 도우미가 root 로 실행됨
- Xvfb :99, `xdpyinfo`, 스크린샷(`import -window root`, `xwd`), llvmpipe GL(glow), 한글 글꼴(Noto CJK)
- `cargo build`/`clippy`, 앱 실행과 화면 캡처(`DISPLAY=:99`)

## 안 되는 것 / 주의

- **인증 에이전트 경로는 확인하지 못한다.** 컨테이너에는 systemd-logind 세션이 없어서 polkit 이 에이전트(`pkttyagent` 포함)에 인증을 맡기지 못하고 곧바로 `Not authorized` 로 거부한다. 인증 창 → 비밀번호 → 5분 유지(`auth_admin_keep`)는 **실제 데스크톱에서 소유자가 확인**해야 한다.
- 컨테이너의 NM 은 DHCP·Wi-Fi·실제 링크 이벤트가 없다. DHCP 갱신 때 외부 라우트가 지워지는지는 확인하지 못했다.
- 호스트의 NM 이 아닌 컨테이너의 NM(Ubuntu 24.04, 1.46)이므로, 배포판별 차이(22.04, Debian)는 `ubuntu:22.04` 컨테이너로 따로 본다.
- Ubuntu 의 NM 은 프로필을 netplan 을 거쳐 `/etc/netplan/90-NM-<uuid>.yaml` 로 저장한다(`Update2` TO_DISK). 컨테이너에서는 이 경로가 그대로 확인된다.
- 컨테이너의 `/proc/sys` 는 읽기 전용이라 NM 이 sysctl 을 바꾸지 못한다. 시험에는 영향이 없었다.
- 시험용 계정(`tester`, 비밀번호 `routeworker-test`)은 이 이미지 안에서만 쓰는 고정값이다.
