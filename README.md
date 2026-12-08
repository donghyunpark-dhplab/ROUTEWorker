# RouteWorker

Windows 라우팅 테이블을 GUI로 조회하고 추가·편집·삭제하는 프로그램입니다. Rust + [egui](https://github.com/emilk/egui)로 만들었습니다.

제품 페이지: [dhplab.com/ko/routeworker](https://dhplab.com/ko/routeworker/) ([English](https://dhplab.com/routeworker/)) ·
다운로드: [최신 릴리스](https://github.com/donghyunpark-dhplab/ROUTEWorker/releases/latest)

`route.exe`를 호출하지 않고 IP Helper API(`GetIpForwardTable2`, `CreateIpForwardEntry2`,
`SetIpForwardEntry2`, `DeleteIpForwardEntry2`)를 직접 사용하므로 로캘과 무관하게 동작합니다.

## 기능

- IPv4 / IPv6 라우팅 테이블 조회, 열 정렬, 필터
- 라우트 추가 / 편집 / 삭제
  - 게이트웨이에 맞는 인터페이스 자동 선택
  - 대상 주소의 호스트 비트 자동 정리와 "적용 내용" 미리 보기
- 다중 선택 (클릭, Ctrl+클릭, Shift+클릭, Ctrl+A, Esc)과 일괄 삭제 (Delete)
- 영구 라우트 (`route -p`와 같은 레지스트리 저장소, IPv4 + 게이트웨이 라우트)
- 선택한 라우트를 `route` 명령으로 복사
- 연결 끊긴 인터페이스의 라우트는 기본으로 숨김 (`route print`와 동일), 체크박스로 표시 가능

표의 메트릭은 `route print`와 같이 라우트 메트릭 + 인터페이스 메트릭의 합이며,
추가/편집 폼에서는 라우트 메트릭을 입력합니다.

## 권한

조회는 일반 권한으로 가능합니다. 라우트를 변경하려면 관리자 권한이 필요하며,
앱의 "관리자 권한으로 다시 시작" 버튼으로 UAC를 거쳐 다시 실행할 수 있습니다.

## Linux

Linux 판은 같은 화면으로 커널 라우팅 테이블(netlink)을 다룹니다. 설계는 [docs/LINUX.md](docs/LINUX.md)에 있습니다.

- 지원 범위: x86_64, glibc 2.35 이상 (Ubuntu 22.04+, Debian 12+).
- 설치 (.deb): `sudo apt install ./RouteWorker-<버전>-linux-x64.deb`
  - 앱(`/usr/bin/routeworker`), 편집 도우미(`/usr/lib/routeworker/routeworker-helper`), polkit 정책이 함께 설치됩니다.
  - 조회는 일반 권한으로 하고, 라우트를 추가·편집·삭제할 때 pkexec 인증 창이 뜹니다
    (관리자 인증, 한 번 인증하면 약 5분 유지).
  - 지우기: `sudo apt remove routeworker`
- NetworkManager가 있으면 "영구 라우트" 탭에서 연결 프로필에 저장된 라우트를 보고 추가·삭제합니다.
  NetworkManager는 필수가 아니며(패키지는 Suggests로만 둡니다), 없으면 영구 기능을 숨깁니다.
- AppImage(`RouteWorker-<버전>-linux-x64.AppImage`)는 **보기 전용**입니다. 도우미가 들어 있지 않고,
  .deb가 설치된 PC에서 실행해도 라우트를 바꾸지 않습니다. 편집하려면 .deb를 설치하세요.
  FUSE가 없으면 `--appimage-extract-and-run`을 붙여 실행합니다.
- 한글 화면에는 한글 글꼴이 필요합니다 (.deb는 `fonts-noto-cjk`를 권장 패키지로 설치합니다).

## 빌드

Rust stable (MSVC 툴체인, edition 2024)이 필요합니다.

```powershell
cargo build --release    # target\release\routeworker.exe
cargo test               # 관리자 권한 불필요
```

이 저장소는 공개 저장소라 commit·push 전에 `node tools/check-public.mjs`로 로컬 경로·계정 이름·로컬 의존성이 들어가지 않았는지 봅니다
("0 findings"여야 합니다).

Windows 릴리스 zip은 스크립트 하나로 만듭니다. 자세한 단계(사전 검사, 빌드 경로 가리기, 사용자 경로 검사)는 [AGENTS.md](AGENTS.md)에 있습니다.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1   # dist\RouteWorker-<버전>-windows-x64.zip + dist\SHA256SUMS.windows
```

서드파티 라이선스 고지 `THIRD-PARTY-NOTICES.txt`는 `node tools/gen-third-party-notices.mjs`가 만듭니다(Node와 cargo만 씀).
의존성을 바꾸면 다시 만들어 함께 커밋합니다. `--check`는 파일이 낡았는지만 보고, 릴리스 스크립트가 빌드 전에 돌립니다.

Linux 배포 파일(.deb, AppImage)은 Ubuntu/Debian x86_64 PC에서 만듭니다. 필요한 도구는 스크립트 머리말에 적혀 있습니다.

```bash
bash installer/build-linux.sh          # dist/RouteWorker-<버전>-linux-x64.deb + dist/RouteWorker-<버전>-linux-x64.AppImage
bash installer/build-linux.sh --deb    # .deb 만
```

cargo-zigbuild로 glibc 2.35 기준으로 링크하므로 빌드 PC의 배포판이 더 새것이어도 22.04에 설치됩니다.
라우트를 바꾸는 Linux 시험은 Docker 컨테이너 안에서만 합니다 ([tools/linux-test/README.md](tools/linux-test/README.md)).

## 구조

| 파일 | 역할 |
| --- | --- |
| `src/main.rs` | 진입점, 창 옵션 |
| `src/app.rs` | egui UI |
| `src/model.rs` | 라우트·인터페이스 모델, 주소 파싱/검증 (OS 공통) |
| `src/selection.rs` | 다중 선택 규칙 |
| `src/platform/windows/` | Windows: IP Helper API(`route.rs`), 영구 라우트 레지스트리(`persist.rs`), 관리자 권한·UAC 재실행(`elevate.rs`) |
| `src/platform/linux/` | Linux: netlink 읽기·쓰기, 편집 도우미 호출(pkexec), NetworkManager 영구 라우트 |
| `src/bin/routeworker-helper.rs` | Linux 편집 도우미 (root 로 실행, 라우트 추가·교체·삭제만) |
| `installer/build.ps1` | Windows 릴리스 zip 만들기 |
| `tools/gen-third-party-notices.mjs`, `third-party/` | 서드파티 라이선스 고지(`THIRD-PARTY-NOTICES.txt`) 만들기와 그 보충 자료 |
| `installer/build-linux.sh`, `packaging/linux/` | Linux .deb·AppImage 만들기, polkit 정책, 메뉴 항목 |
| `tools/capture.ps1` | 앱 창 캡처 (UI 확인용 개발 도구) |
| `tools/check-public.mjs` | 공개 저장소 검사 (commit·push 전, Node) |

설계 결정과 개발 메모는 [AGENTS.md](AGENTS.md)에 있습니다.

## 라이선스

[MIT](LICENSE) · Copyright (c) 2026 DHPLab Consulting · https://dhplab.com

아이콘 글꼴은 Lucide(lucide-static 1.82.0)의 부분 집합 둘(RouteWorker 것과 공용 UI 크레이트 worker-ui 것)이며 둘 다 Lucide의 라이선스를 따릅니다. [assets/LICENSE-lucide.txt](assets/LICENSE-lucide.txt)를 참고하세요.

함께 배포하는 오픈 소스 구성 요소와 그 라이선스 본문은 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)에 있습니다. 앱 정보 창의 "서드파티 라이선스"도 이 파일을 엽니다.
