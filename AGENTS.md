# RouteWorker (구 DHRouteView) — 에이전트/세션 메모

Windows 라우팅 테이블을 GUI로 조회·설정하는 Rust 프로그램. 이 파일은 세션 간 인수인계용 메모다.
작업을 마칠 때마다 아래 "세션 기록"과 "다음 할 일"을 갱신할 것.

## 한눈에 보기

- 언어/툴체인: Rust (edition 2024), `stable-x86_64-pc-windows-msvc`
- GUI: `eframe`/`egui` 0.37 + `egui_extras`(테이블) + Worker 시리즈 공용 UI 크레이트 `worker-ui` 0.4.0(공개 WorkerUI 저장소의 커밋을 `rev` 로 고정, 0.4.0 부터). 렌더러는 Windows wgpu, Linux glow. eframe 기본 기능은 두 OS 모두 끄고 적는다(`default_fonts`·`system_fonts` 없음).
- Windows API: `windows` 0.62 (IP Helper), `windows-registry` 0.100
- UI 문구: 한국어·영어 사전(`src/i18n`). 글꼴은 `worker_ui::fonts::install` 이 OS 글꼴 파일(Windows Segoe UI·맑은 고딕·Consolas, Linux Noto Sans CJK KR·DejaVu)을 직접 읽는다. 테마와 강조색(SockWorker 파랑)은 `src/theme.rs`.

## 빌드 / 실행 / 테스트

```powershell
cargo build              # 디버그 (콘솔 창 있음)
cargo build --release    # 릴리스 (콘솔 창 없음) → target\release\routeworker.exe
cargo test               # 단위 테스트 + 읽기 전용 스모크 테스트 (관리자 권한 불필요)
```

라우트 변경(추가/편집/삭제)은 관리자 권한이 필요하다. 일반 권한으로 실행하면 읽기 전용이고,
앱 안의 "관리자 권한으로 다시 시작" 버튼이 UAC로 재실행한다.

## 공개 저장소 검사 (commit·push 전에)

저장소는 공개 저장소 하나뿐이라 push 하면 바로 공개된다. commit·push 전에 사람이든 에이전트든 이것을 돌린다 (Node 만 필요, Windows·Linux 같은 결과).

```powershell
node tools/check-public.mjs              # 찾은 것: "파일:줄: [규칙] 까닭" + exit 1, 없으면 "0 findings" + exit 0
node tools/check-public.mjs --self-test  # 검사 스크립트 자체 시험 (임시 git 저장소에 나쁜 예를 넣고 잡는지 본다)
```

- 찾는 것: Cargo.toml 의 `path =` 의존성·`[patch]`, Cargo.lock 의 path·로컬 출처, 추적되는 모든 텍스트 파일의 로컬 홈 경로(`X:\Users\<name>`, `/home/<name>`, `/Users/<name>`)·`<name>\AppData` 조각·계정 이름이 든 경로 조각·`<name>-private` 저장소 주소. 추적도 무시도 안 된 파일은 경고만 한다.
- 계정 이름은 돌리는 PC 의 계정을 스스로 넣는다. 다른 PC 의 계정도 보려면 `--name <계정>` 또는 환경 변수 `CHECK_PUBLIC_NAMES`.
- `<name>`·`$USER`·`%USERPROFILE%` 같은 자리표시는 걸리지 않는다. 일부러 둔 줄은 그 줄에 `check-public: allow` 를 적는다.

## Windows 릴리스 만들기

저장소 폴더의 PowerShell 에서 한 줄. Linux 는 `installer/build-linux.sh`.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1
```

결과: `dist\RouteWorker-<버전>-windows-x64.zip` 과 `dist\SHA256SUMS.windows`(sha256sum 꼴, zip 한 줄). 끝에 zip 의 경로·크기·SHA-256 을 찍는다. 버전은 `Cargo.toml` `[package]` 에서 읽는다. 0.4.0 부터 단독 exe 는 내지 않는다(Windows 는 zip 하나, SockWorker 와 같은 방식).

스크립트가 하는 일 (차례대로, 하나라도 실패하면 멈춘다):

1. 사전 검사: `RUSTFLAGS`·`CARGO_ENCODED_RUSTFLAGS`·`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS` 가 설정돼 있으면 멈춘다. `git status --porcelain` 이 비어 있어야 한다(릴리스는 커밋에서 만든다). `node tools/check-public.mjs` 가 exit 0. `node tools/gen-third-party-notices.mjs --check` 가 exit 0 (고지가 낡았으면 `node tools/gen-third-party-notices.mjs` 로 다시 만들고 `THIRD-PARTY-NOTICES.txt` 를 커밋).
2. 경로 가리기: exe 안에 빌드 PC 의 홈 경로(계정 이름)가 남지 않게, 실제 경로를 계산해 `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS` 에 `--remap-path-prefix` 를 넣는다. CARGO_HOME(기본 `%USERPROFILE%\.cargo`)→`/cargo`, RUSTUP_HOME(기본 `%USERPROFILE%\.rustup`)→`/rustup`, 저장소 폴더→`/build`, target 폴더(`cargo metadata` 의 `target_directory`, `CARGO_TARGET_DIR` 반영)→`/target`. target 이 저장소 밖에 있으면 build.rs 출력(OUT_DIR) 경로가 저장소 가리기로는 안 가려지므로 target 도 따로 넣는다. rustc 는 맞는 것 가운데 마지막을 쓰므로 target 이 저장소 뒤에 온다. `CFLAGS` 에는 같은 폴더들과 `%USERPROFILE%` 의 `/d1trimfile:` 을 긴 이름과 8.3 짧은 이름으로 넣는다.
3. `cargo build --release --locked`
4. zip: `RouteWorker-<버전>/` 폴더 하나 아래 `RouteWorker.exe`(= `routeworker.exe`), `THIRD-PARTY-NOTICES.txt`, `LICENSE`, `LICENSE-lucide.txt`, `README.md`. 항목 이름은 `/` 로 쓴다(System.IO.Compression; Windows PowerShell 5.1 의 Compress-Archive 는 `\` 를 쓸 수 있다).
5. 사용자 경로 검사: exe 바이트에서 `C:\Users\`·`C:/Users/`·`\AppData\`·`/AppData/`·지금 계정 이름을 ASCII 와 UTF-16LE 로, 대소문자 없이 찾는다. 하나라도 있으면 zip 을 지우고 실패로 끝난다.
6. `dist\SHA256SUMS.windows` 를 쓴다.

- `-AllowDirty`: 커밋 안 한 변경이 있어도 돈다. 스크립트 시험용이고, 시작과 끝에 "TEST BUILD … Do not publish" 를 찍는다. 그 zip 은 내지 않는다.
- 경로 가리기는 대상 전용 변수로 한다. `RUSTFLAGS` 는 다른 rustflags 설정을 통째로 대신하므로 쓰지 않는다. 지금은 `.cargo/config.toml` 이 없어 겹치는 설정이 없다. 이 변수는 빈칸으로 나뉘므로 가릴 폴더 경로에 빈칸이 있으면 가릴 수 없다: 스크립트는 그 경로를 알리고 멈춘다(`CFLAGS` 는 빈칸 없는 8.3 짧은 이름만 넣는다).
- `CFLAGS=/d1trimfile:` 은 C 코드를 MSVC 로 컴파일하는 의존성용이다. 지금 Windows 의존성에는 없지만(`cargo tree --target x86_64-pc-windows-msvc -e build -i cc` 가 비어 있음) 생겨도 가려지게 둔다.
- 스크립트가 바꾼 환경 변수(`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS`, `CFLAGS`)는 끝나면(실패해도) 원래 값으로 되돌린다.
- 서드파티 고지 `THIRD-PARTY-NOTICES.txt` 는 저장소 루트에 커밋해 두는 일반 텍스트 파일이다. `tools/gen-third-party-notices.mjs`(SockWorker 에서 옮김, Node 내장 기능과 cargo·rustc 만 씀)가 Windows x86_64 와 Linux x86_64 두 대상의 의존성을 합쳐 만든다. 패키지에 라이선스 본문이 없는 의존성의 본문·추가 고지·lucide 글꼴 라이선스는 `third-party/`(README 참고)에 출처와 sha256 을 적어 둔다. 의존성을 바꾸면 다시 만들어 함께 커밋한다.
- v0.3.0 까지는 가리지 않고 빌드했다 (2026-12-08, 이 PC 에 남은 v0.3.0 빌드 exe 안에 빌드 PC 의 홈 경로가 글자로 남아 있음을 확인). 2026-12-08 에 v0.3.0 의 Windows·Linux 파일을 가려 다시 빌드해 바꿨고, v0.2.x 의 Windows 첨부는 내렸다.

## Linux 릴리스 만들기

`installer/build-linux.sh` 하나로 한다 (Ubuntu/Debian x86_64, 필요한 도구는 스크립트 머리말). 먼저 `node tools/check-public.mjs` 가 0 findings 인지 본다.

```bash
bash installer/build-linux.sh          # .deb + AppImage → dist/ (--deb 면 .deb 만)
bash installer/build-linux.sh --check-leaks <파일|폴더>...   # 경로 새김 검사만 (빌드 안 함)
```

- 순서: `cargo fetch --locked`(의존성을 여기서 한 번만 받음) → `node tools/gen-third-party-notices.mjs --check`(커밋한 `THIRD-PARTY-NOTICES.txt` 가 낡았으면 여기서 실패, 받아 둔 의존성으로 네트워크 없이 돎) → `cargo test --frozen` → 경로 가리기를 켠 `cargo zigbuild --frozen` → glibc 검사 → 바이너리 새김 검사 → `cargo deb --no-build --frozen` → .deb 새김 검사 → AppDir 새김 검사 → AppImage. `--frozen` 이라 fetch 뒤로는 네트워크도 Cargo.lock 변경도 없다.
- 경로 가리기는 스크립트가 직접 한다 (Windows 의 손으로 하는 절차와 같은 목적): `RUSTFLAGS` 에 `--remap-path-prefix`(`$HOME`→`/home`, cargo→`/cargo`, rustup→`/rustup`, 저장소→`/build`), `CFLAGS`·`CXXFLAGS` 에 `-ffile-prefix-map`. `CARGO_HOME`·`RUSTUP_HOME` 이 있으면 그것을 쓴다. 원래 `RUSTFLAGS` 는 뒤에 이어 붙이고, `CARGO_ENCODED_RUSTFLAGS` 가 있거나 경로에 빈칸이 있으면 오류로 멈춘다. `cargo test` 는 가리지 않는다(배포 파일에 안 들어가고, 평소 `cargo test` 캐시와 어긋나지 않게).
- 새김 검사: 바이너리 둘, .deb 를 푼 것(파일과 제어 정보), AppDir 안에 계정 이름·`$HOME`·`/home/` 이 ASCII 나 UTF-16LE 로 한 번이라도 있으면 exit 1. 이미 만든 파일은 `--check-leaks` 로 따로 본다 (AppImage 는 안에서 풀어서: 압축돼 있어 파일 자체로는 못 본다).
- 2026-12-08 에 게시된 v0.3.0 의 Linux .deb 와 AppImage 는 태그 v0.3.0 에서 경로를 가리고 다시 빌드해 `SHA256SUMS` 와 함께 교체했다. v0.2.x 에는 Linux 파일이 없었다. 그 전에 빌드한 것에는 빌드 PC 의 홈 경로가 남아 있었다.
- 서드파티 고지: .deb 는 `/usr/share/doc/routeworker/`, AppImage 는 `usr/share/doc/routeworker/` 에 `THIRD-PARTY-NOTICES.txt`·`LICENSE`·`LICENSE-lucide.txt`·`copyright`(.deb 와 같은 내용)를 넣는다 (정보 창이 `usr/bin/routeworker` 에서 `../share/doc/routeworker/` 로 찾는다).
- 스크립트가 `umask 022` 를 걸어 AppRun 이 0755 로 나온다 (그룹 쓰기 umask 로 다시 빌드한 v0.3.0 은 0775 가 됐었다).

## 구조

| 파일 | 역할 |
| --- | --- |
| `src/main.rs` | 진입점, 창 옵션 (창 아이콘) |
| `src/app.rs` | egui UI 전체 (도구 모음, 테이블, 추가/편집·삭제 확인·정보 대화 상자, 상태 표시줄) |
| `build.rs` | exe 아이콘 + 버전 정보 리소스 (`winresource`) |
| `assets/` | 앱 아이콘(.ico/.png/.svg), 회사 로고 PNG — 원본은 DHPLab 브랜드 폴더에서 받음 |
| `src/model.rs` | OS 공통 모델: 라우트·주소 타입, 주소 파싱/검증 순수 함수, `RouteKind` + 테스트 |
| `src/platform/mod.rs` | OS 경계: `PlatformCaps`(화면이 OS 에 따라 바꿀 것), 라우트 읽기·쓰기·영구 라우트 함수 |
| `src/platform/windows/` | `route.rs` IP Helper API 래퍼, `persist.rs` 영구 라우트(레지스트리), `elevate.rs` 관리자 권한 확인·UAC 재실행 |
| `src/platform/linux/` | `netlink.rs` 라우트 덤프·변경, `routes.rs` 커널 덤프 → 공통 모델, `proto.rs` 도우미 명령 형식, `helper_client.rs` pkexec 도우미 호출·AppImage 판정, `nm.rs` NetworkManager D-Bus(zbus), `*container_tests.rs` 컨테이너 전용 시험 (docs/LINUX.md) |
| `src/bin/routeworker-helper.rs` | Linux 편집 도우미 (pkexec 로 root 실행, main 테이블 unicast 추가·교체·삭제만) |
| `src/app/container_tests.rs` | 화면 흐름 시험 (영구 추가·편집·삭제, 컨테이너 전용) |
| `src/selection.rs` | 다중 선택 상태 (클릭 / Ctrl+클릭 / Shift+클릭 규칙) + 테스트 |
| `tools/linux-test/` | Linux 시험용 Docker 환경 (라우트·NM·pkexec 시험은 이 안에서만, README 참고) |
| `tools/capture.ps1` | 앱 창 캡처 + 합성 클릭 (UI 확인용, 아래 참고) |
| `src/icons.rs`, `src/lucide.gen.rs` | 글꼴 설치(`worker_ui::fonts::install`)와 RouteWorker 만 그리는 lucide 아이콘(크레이트에 있는 아이콘은 `worker_ui::icons::Icon`), 생성된 아이콘 표 |
| `src/theme.rs` | 강조색(SockWorker 파랑)을 `worker_ui::theme::apply` 에 넘긴다 |
| `tools/gen-icon-font.mjs` | `assets/lucide-subset.ttf`(쓰는 글리프만)·`lucide.gen.rs`·`assets/LICENSE-lucide.txt` 생성 (Node, npm 의존 없음). `--check`, `--check --source <lucide-static 1.82.0 패키지>` |
| `installer/build.ps1` | Windows 릴리스 zip·`SHA256SUMS.windows` (위 "Windows 릴리스 만들기"). `-AllowDirty` 는 시험용 |
| `installer/build-linux.sh` | Linux 배포 파일: cargo-zigbuild(glibc 2.35)로 `routeworker`·`routeworker-helper` 릴리스 빌드, glibc 검사, `cargo deb --no-build`, AppImage → `dist/`(고지 `THIRD-PARTY-NOTICES.txt` 는 만들지 않고 `--check` 만, 둘 다에 넣는다) (`--deb` 면 .deb 만). docs/LINUX.md 9절 |
| `Cargo.toml` `[package.metadata.deb]` | .deb 내용·의존성 (dlopen 하는 창·GL·fontconfig 라이브러리와 `pkexec \| policykit-1` 은 직접 적음, NM 은 Suggests 만) |
| `THIRD-PARTY-NOTICES.txt`, `tools/gen-third-party-notices.mjs`, `third-party/` | 서드파티 라이선스 고지(커밋하는 일반 텍스트)와 그 생성기(`--check` 는 낡았는지 검사), 보충 본문. 정보 창의 "서드파티 라이선스"가 이 파일을 연다(exe 옆, Linux 는 `../share/doc/routeworker` 도). Windows zip 과 .deb 에 들어간다 |
| `tools/check-public.mjs` | 공개 저장소 검사 (위 "공개 저장소 검사", Node, npm 의존 없음). `--self-test` |
| `packaging/linux/com.dhplab.routeworker.policy` | polkit 정책 (`exec.path` = `helper_client.rs` 의 `HELPER_PATH`) |
| `packaging/linux/com.dhplab.routeworker.desktop`, `….metainfo.xml` | 메뉴 항목·AppStream 정보. 파일 이름 = Wayland app_id(`src/main.rs` `APP_ID`), X11 WM_CLASS 도 같은 값 |
| `packaging/linux/AppRun` | AppImage 진입점 (보기 전용 판: 도우미·정책 없음, 앱이 AppImage 실행을 알아보고 편집을 끈다) |

- **Windows 릴리스 zip 에는 `routeworker-helper.exe` 를 넣지 않는다.** Linux 전용 도우미의 빈 껍데기라 Windows 빌드에도 생길 뿐이다.
- **릴리스 파일 이름 규칙** (2026-12-01 소유자 결정, 모든 제품 공통 `RouteWorker-<버전>-<os>-x64[-setup].<확장자>`): 버전 앞에 `v` 없음, 아키텍처는 항상 `x64`.
  - `RouteWorker-<버전>-windows-x64.exe`: 0.4.0 부터 내지 않음 (0.3.0 까지의 단일 휴대용 exe, 예전 첨부 이름 `RouteWorker.exe`)
  - `RouteWorker-<버전>-windows-x64.zip` (exe + LICENSE + README + LICENSE-lucide, 0.4.0 부터 + THIRD-PARTY-NOTICES.txt 이고 `RouteWorker-<버전>/` 폴더 하나 아래, `installer/build.ps1` 이 만든다. 예전 `RouteWorker-v<버전>-windows-x64.zip`)
  - `RouteWorker-<버전>-linux-x64.deb` (`installer/build-linux.sh` 가 이 이름으로 만든다. 안의 패키지 이름은 `routeworker` 그대로)
  - `RouteWorker-<버전>-linux-x64.AppImage`
  - v0.3.0 GitHub 릴리스 첨부는 같은 날 위 이름으로 바꿨다 (내용은 그대로). zip 안의 exe 이름 `RouteWorker.exe` 와 `build.rs` 의 `OriginalFilename` 은 프로그램 자체 파일 이름이라 바꾸지 않는다.

## 설계 결정 (바꾸기 전에 이유 확인)

- **`route.exe`를 호출/파싱하지 않는다.** `GetIpForwardTable2` / `CreateIpForwardEntry2` /
  `SetIpForwardEntry2` / `DeleteIpForwardEntry2`를 직접 쓴다 (로캘 무관, 오류 코드 명확).
- **메트릭**: API의 `Metric`은 라우트 메트릭이고, `route print`에 보이는 값은
  라우트 메트릭 + 인터페이스 메트릭이다. 테이블에는 합산 값을 보여 주고, 폼에서는 라우트 메트릭을 입력받는다.
- **영구 라우트**는 `route -p`와 같은 저장소
  (`HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\PersistentRoutes`,
  값 이름 `대상,마스크,게이트웨이,메트릭`, 데이터는 빈 REG_SZ)를 쓴다.
  인터페이스 정보가 저장되지 않으므로 IPv4 + 게이트웨이 있는 라우트만 허용한다.
- **편집**: 키(대상/게이트웨이/인터페이스)가 같으면 메트릭만 `SetIpForwardEntry2`로 바꾸고,
  키가 바뀌면 "새 라우트 추가 → 성공 시 기존 라우트 삭제" 순서로 처리한다.
- **권한**: 매니페스트에서 항상 관리자 권한을 요구하지 않는다(조회만 할 때 UAC가 뜨지 않게, `cargo run`도 가능하게).
- **인터페이스 자동 선택**: 게이트웨이와 같은 서브넷 주소를 가진 인터페이스 중 가장 긴 프리픽스(연결된 것 우선).
  on-link 라우트(게이트웨이 없음)는 인터페이스를 직접 골라야 한다.
- **연결 끊긴 인터페이스의 라우트**는 기본적으로 숨긴다 (`GetIpForwardTable2`는 모두 돌려주지만
  `route print`는 숨기므로 그에 맞춤). 도구 모음의 체크박스로 볼 수 있다.
- **게이트웨이 없는 라우트는 "On-link"로 표기한다.** 처음에는 "연결됨 (on-link)"이라 썼는데,
  연결이 끊긴 인터페이스의 행에서도 "연결됨"으로 읽혀 사용자가 혼동했다. on-link는 링크 상태와 무관하므로
  "연결" 계열 단어를 쓰지 말 것. 연결 끊긴 인터페이스의 행은 전체를 흐리게 표시한다.
- **다중 선택**: 탐색기와 같은 규칙(클릭=단일, Ctrl=토글, Shift=범위, Ctrl+Shift=범위 추가),
  Ctrl+A 전체 선택, Esc 해제, Delete 삭제. 필터에 가려 보이지 않는 행은 매 프레임 선택에서 빠진다
  (보이지 않는 라우트를 지우지 않기 위함). 편집은 정확히 1개 선택일 때만 가능.
  일괄 삭제는 일부가 실패해도 나머지를 계속 진행하고 결과를 "N개 삭제, M개 실패"로 알린다.
- **입력 정규화**: 대상에 호스트 비트가 섞여 있으면 네트워크 주소로 잘라내고, 폼 아래 "적용 내용"에 미리 보여 준다.

## eframe/egui 0.37 주의점 (이전 버전과 다름)

- `App::update(ctx, frame)`가 아니라 `App::ui(&mut self, ui: &mut egui::Ui, frame)`를 구현한다.
- 패널은 `egui::Panel::top("id").show(ui, …)` / `egui::CentralPanel::default().show(ui, …)` — `ctx`가 아니라 `ui`를 넘긴다.
- 모달은 `egui::Modal::new(id).show(ctx, …)`, 닫힘 판정은 `ModalResponse::should_close()`.
- 테이블 행을 클릭 가능하게 하려면 `TableBuilder::sense(Sense::click())` +
  `ui.style_mut().interaction.selectable_labels = false` (라벨이 클릭을 가로채지 않게).
- API가 헷갈리면 `~\.cargo\registry\src\index.crates.io-*\egui-0.37.0\src`를 직접 확인할 것.

## 세션 기록

### 2026-11-15 (첫 세션)

- 사용자 요청: "Windows에서 route 설정 할 수 있는 프로그램을 GUI로, 소스는 Rust로".
  메시지가 "…진행 했으면 하고"로 끝나 추가 요구가 더 있을 수 있음.
- 사용자 요청: 세션 메모는 이 `AGENTS.md`에, 세션 기억은 메모리에도 따로 남길 것.
- 빈 폴더에서 `cargo init`, 위 구조대로 전체 구현.
- 검증한 것 (일반 권한 세션에서):
  - `cargo test` 9개 통과, `cargo clippy` 경고 없음, `cargo build --release` 성공 (exe 약 15MB).
  - 앱을 실제로 띄워 창을 캡처해 확인: 한글 렌더링 정상, IPv4 16개 행과 메트릭 값이 `route print -4`와 일치,
    행 클릭 선택, 우클릭 메뉴, 정렬 화살표, 추가 대화 상자(미리 보기: 호스트 비트 정리 + 인터페이스 자동 선택),
    삭제 확인 대화 상자(기본 경로 경고).
  - 권한 없이 "추가"를 누르면 `CreateIpForwardEntry2`가 오류 5로 거부되고 폼에 한국어 오류가 표시됨.
- **검증하지 못한 것** (이 세션은 관리자 권한이 아니었음):
  - 관리자 권한에서의 실제 추가/편집/삭제 성공 경로, 메트릭만 바꾸는 `SetIpForwardEntry2` 경로.
  - 영구 라우트 레지스트리 쓰기/삭제, 그리고 그 항목이 재부팅 후 실제로 적용되는지.
  - "영구 라우트" 탭에 항목이 있을 때의 화면, "관리자 권한으로 다시 시작" 버튼(UAC).
  - 폼에 키보드로 직접 입력하는 동작(합성 키 입력이 winit에 전달되지 않아 값은 코드로 채워 확인함).
- 도중에 고친 것: 정렬 화살표 글리프(⏶⏷ → ⬆⬇, 기본 글꼴에 없음), 연결 끊긴 인터페이스의 라우트가
  `route print`와 달리 모두 보이던 문제(기본 숨김 + "연결 끊긴 인터페이스 포함" 체크박스 추가).

### 2026-11-15 (같은 날 후속 요청)

- 사용자 피드백 1: "연결이 끊긴 라인도 연결됨(on-link)로 표시됨" → 표기를 "On-link"로 바꾸고 연결 끊긴 행을 흐리게 함.
- 사용자 피드백 2: 하나씩 선택 + Shift/Ctrl로 여러 개 선택해 지우는 기능 요청 → `src/selection.rs` 추가,
  도구 모음 "삭제 (N)", 우클릭 메뉴 "선택한 N개 삭제 / 명령으로 복사", 일괄 삭제 확인 대화 상자, 단축키 추가.
- 검증: `cargo test` 16개 통과(선택 규칙 7개 포함), clippy 경고 없음, 릴리스 빌드 성공.
  창 캡처로 3개 다중 선택 강조, "삭제 (3)", 3개 삭제 확인 대화 상자(기본 경로·자동 라우트 경고), "On-link" 표기 확인.
- 에이전트가 직접 검증하지 못했던 것: 실제 키보드의 Ctrl/Shift 클릭(합성 입력으로는 수정 키를 전달할 수 없어
  확인할 때 `ctrl`을 코드로 강제함), Delete/Ctrl+A/Esc 단축키, 관리자 권한에서의 실제 삭제.
- **사용자 확인 완료 (2026-11-15, 사용자가 직접 실행해 보고 알려 줌)**:
  - 실제 키보드로 Ctrl/Shift+클릭, Delete, Ctrl+A, Esc 동작.
  - 관리자 권한에서 단일 삭제, 다중 삭제, 일괄 삭제.
  - 관리자 권한에서 라우트 추가와 편집 (사용자 발언: "추가 편집도 확인함". 편집 중 어떤 경우 —
    메트릭만 변경 / 대상·게이트웨이 변경 — 를 해 봤는지는 말하지 않았음).
- 아직 누구도 확인했다고 한 적 없는 것: 영구 라우트 저장/삭제와 재부팅 후 적용,
  "영구 라우트" 탭에 항목이 있을 때의 화면.

- 세션 종료: 사용자가 계속 사용해 보면서 부족한 점이나 문제가 생기면 알려 주기로 함. 진행 중인 작업 없음.

### 2026-11-16 (GitHub 업로드)

- 사용자 요청: "정리해서 github에 올려줘".
- `README.md` 추가, 브랜치 `master` → `main`, 첫 커밋.
- GitHub CLI(gh)를 winget으로 설치하고 사용자가 브라우저로 로그인함 (개인 계정).
- 저장소: 개인 계정의 옛 저장소 DHRouteView — 처음에는 **Private**(사용자 선택)로 만들었음, 기본 브랜치 `main`.
  2026-11-17 확인 시 **Public**으로 바뀌어 있음 (언제 바꿨는지는 기록 없음).
- 이어서 사용자 요청으로 MIT 라이선스 추가 (`LICENSE`, 저작권자 Donghyun Park, `Cargo.toml`의 `license`, README).
- 사용자 요청으로 GitHub 릴리스 `v0.1.0` 생성 (태그 v0.1.0 → main). 첨부: `DHRouteView.exe`(릴리스 빌드),
  `DHRouteView-v0.1.0-windows-x64.zip`(exe + LICENSE + README). 코드 서명 없음.
  다음 릴리스 때는 `Cargo.toml`의 `version`을 먼저 올릴 것. PowerShell 5.1에서 `gh --notes`에 따옴표가 든
  한국어 문자열을 넘기면 인자가 깨지므로 `--notes-file`(UTF-8, BOM 없음)을 쓴다.

### 2026-11-17 (블로그 원고, 클라우드 세션)

- 사용자 요청: 이 프로젝트를 소개하는 짧은 블로그 원고 정리. 원고는 저장소에 넣지 않음 (세션 임시 폴더에만 있음).
- 사용자가 알려 준 제작 배경 (저장소에 없던 정보): 원격 지원 업무가 많은데, 현장 작업자가 사내에서 개발한
  라우터 제품을 PC에 꽂아 두면 라우팅 테이블이 바뀌어 원격 지원이 불가능해짐. 작업자는 Windows 명령을 모름.
  예전에는 Skype, 지금은 Teams로 통화하며 명령어를 불러 줬음. 제품 종류는 여러 개라 원고에 나열하지 않기로 함.
- 저장소가 Public이 된 것을 확인해 위 기록을 고침. 원고에 저장소·릴리스 v0.1.0 링크를 넣음.
- **사용자 확인 완료 (2026-11-17)**: "관리자 권한으로 다시 시작" 버튼(UAC 재실행) 시험 완료.

### 2026-11-17 (블로그용 스크린샷)

- 사용자 요청: 블로그 글에 넣을 스크린샷 3장(`main.png`, `add-dialog.png`, `bulk-delete.png`)을
  `바탕 화면\dhrouteview-shots\`(이 PC의 바탕 화면은 OneDrive 동기화 폴더 아래에 있음)에.
  실제 라우트는 바꾸지 말 것, 임시 코드 변경은 원복하고 `git diff`가 빈 것까지 확인할 것,
  민감 정보는 가리지 말고 이미지별로 보고만 할 것.
- `main.png`는 수정 없는 빌드(일반 권한, 읽기 전용 배너 보임). 나머지 두 장은 `elevated = true`로 찍음.
- `capture.ps1`의 `L:` 클릭이 이번에는 전혀 먹지 않아(아래 참고) 대화 상자는 `App::new`에서 코드로 열었다:
  추가 = `RouteForm::new()`에 `198.51.100.7/24`와 이 PC의 Wi-Fi 게이트웨이(자동 선택이 보이도록)를 채워 열기,
  일괄 삭제 = 루프백 라우트 3개(127.x)를 선택한 뒤 `confirm_delete_selected()`.
  두 대화 상자 모두 "취소"를 눌러 닫았고(닫힌 화면과 상태 표시줄 "준비"로 확인), 라우트 수는 변하지 않았다.
- 원복 확인: `git diff`/`git status` 비어 있음, `src/app.rs` blob 해시가 HEAD와 같음, 디버그 exe도 원본 소스로 다시 빌드함.
- 이 세션은 관리자 권한이 아니었으므로 `elevated`를 강제해도 실제 API 호출은 거부되는 상태였다.
- **저장소가 Public이므로** 이 파일에는 로컬 사용자 경로, 이 PC의 IP·인터페이스 이름 같은 환경 정보를 적지 않는다.
- 이어서 (같은 세션):
  - 이 기록을 푸시하려다 거부됨 — 클라우드 세션이 `origin/main`에 먼저 커밋 2개를 올려 둔 상태였음.
    fast-forward 후 다시 얹어 푸시. **푸시 전에는 `git fetch`로 원격 상태를 확인할 것.**
  - 사용자 요청으로 이 저장소의 `claude/lucid-edison-1yuoam` 브랜치 삭제 (내용은 이미 `main`에 있었음).
  - 사용자 요청으로 스크린샷 3장을 블로그 저장소(개인 계정)의 같은 이름 브랜치
    `static/images/dhrouteview/`에 커밋·푸시. 이 저장소에는 넣지 않음.
  - **사용자 요청으로 커밋 메시지의 `Co-Authored-By` 줄을 전부 지움**: `git filter-branch --msg-filter`로 `main` 이력을
    다시 쓰고(작성자·날짜·파일 내용은 그대로) `main`과 태그 `v0.1.0`을 강제 푸시함. 이때 모든 커밋 해시가 바뀌었다.
    v0.1.0 릴리스와 첨부 파일은 그대로. 다른 곳의 옛 사본은 새 `main`을 다시 받아야 한다.
- **커밋 규칙**: 커밋 메시지에 `Co-Authored-By` 줄을 넣지 않는다 (사용자 지시). 작성자는 git 설정 그대로.

### 2026-11-22 (이름 변경, 저장소 이동)

- 사용자 요청: 프로젝트 이름을 **RouteWorker**로 바꾸고 원격 저장소를
  https://github.com/donghyunpark-dhplab/ROUTEWorker 로 옮김 (사용자가 미리 만들어 둔 빈 저장소).
- 바꾼 것: 크레이트 이름 `routeworker`(exe는 `routeworker.exe`), 창 제목 `APP_TITLE`, README 제목·빌드 경로,
  이 파일의 제목·현재 사용법. 위 세션 기록의 옛 이름·옛 저장소 주소는 기록이므로 그대로 둠.
- `origin`을 새 주소로 바꾸고 `main`과 태그 `v0.1.0`을 푸시함. GitHub 릴리스(첨부 exe/zip)는 git push로 옮겨지지 않는다.
- 로컬 폴더 이름은 아직 `DHRouteView` 그대로.
- 이 PC에서 저장소 폴더 소유자가 현재 Windows 계정과 달라 git이 "dubious ownership"으로 거부했다.
  이번에는 명령마다 `-c safe.directory=…`로 우회함 (전역 설정은 바꾸지 않음). `gh`도 PATH에 없었다.
- 사용자 결정: **옛 저장소 `DHRouteView`(개인 계정)는 그대로 둔다** (보관 처리·안내 문구·삭제 모두 하지 않음).
- `gh`를 winget으로 다시 설치하고 사용자가 `donghyunpark-dhplab` 계정으로 로그인함.
  설치 직후 세션에서는 PATH가 반영되지 않아 `C:\Program Files\GitHub CLI\gh.exe` 전체 경로로 실행했다.
  기기 코드 로그인은 사용자가 바로 승인하지 않으면 만료되므로, 사용자가 직접 `gh auth login --web`을 실행하는 편이 낫다.
- 사용자 요청으로 새 저장소에 릴리스 **`v0.2.0`** 생성 (`Cargo.toml` version 0.2.0, 이름 변경 외 기능 변경 없음).
  첨부: `RouteWorker.exe`, `RouteWorker-v0.2.0-windows-x64.zip`(exe + LICENSE + README). 코드 서명 없음.
  설치 파일(MSI 등)은 만들지 않기로 함 — 단일 exe라 설치할 것이 없고, 현장 작업자는 받아서 바로 실행하는 편이 쉽다.
  v0.1.0은 새 저장소에 태그만 있고 릴리스 페이지는 옛 저장소에만 있다.
- 같은 날 사용자 요청으로 dhplab.com 제품 페이지용 스크린샷을 만들어 다른 Claude 세션("DHPLab", 회사 웹사이트 담당)에
  넘김 (그쪽 저장소 폴더에 저장). 공개용이므로 IPv4 화면만 사용 — IPv6 기본 경로의 next hop이 라우터 MAC 기반
  링크 로컬 주소라서. 1400px 폭을 위해 창 크기·`elevated`·폼 열기를 임시 코드로 바꿨다가 원복함.
  **주의: 원복할 때 `git checkout -- 파일`을 쓰지 말 것** — 커밋 안 한 진짜 변경까지 지워진다. 임시 줄만 지운다.

### 2026-11-29 (UI 아이콘을 lucide 로, Ubuntu PC 세션)

- 소유자 결정(DHPLab 제품 UI 아이콘 규칙, 2026-11-29): 기호(이모지/유니코드)는 PC 의 글꼴에 따라 모양이 달라지므로 쓰지 않습니다. 아이콘은 lucide 한 세트, 선 굵기 2, 글자 색을 따르며(상태 표시만 `COLOR_*`), 아이콘만 있는 버튼에는 툴팁을 답니다. 크기는 역할마다 하나로, 글자 옆 14px 입니다.
- 바꾼 것: ⟳ ➕ ✏ 🗑 📋 🔍 ⚠ 🛡 ✔ ✖ ⬆ ⬇ 를 lucide `refresh-cw` `plus` `pencil` `trash` `copy` `search` `triangle-alert` `shield` `circle-check`/`check` `circle-x` `arrow-up`/`arrow-down` 로 바꿨습니다. 글자 라벨은 그대로 두고 앞에 아이콘을 붙였습니다.
- 글꼴: lucide-static 1.82.0 의 부분 집합(13개, 4,784 바이트). 원본 sha256 을 생성기에 고정했습니다. BLEWorker egui 와 같은 방식입니다.
- 라이선스: lucide LICENSE(ISC, Feather 유래 부분 MIT)를 `assets/LICENSE-lucide.txt` 에 원문 그대로 두고, README 라이선스 절에 한 줄을 넣었습니다. **다음 릴리스 zip 에 `assets/LICENSE-lucide.txt` 도 넣어야 합니다**(exe + LICENSE + README + LICENSE-lucide).
- 검사(Ubuntu, Windows 대상): `cargo clippy --all-targets --target x86_64-pc-windows-msvc -D warnings` 통과(`build.rs` 의 rc 는 시험용 대체 스크립트로 우회). 생성기 `--check`/`--check --source` 통과. 테스트는 이 PC 에 link.exe 가 없어 컴파일 확인까지만 했습니다. `cargo fmt` 로 기존 미정렬 두 곳도 정리됐습니다.
- **Windows 에서 확인할 것**: 아이콘이 네모로 나오지 않는지(글꼴 등록), 한글 정상, 버튼·메뉴·상태 줄의 아이콘과 글자 정렬, 정렬 화살표, 검색 안내 문구의 아이콘, 비활성 버튼의 흐림, UAC 방패 버튼.

### 2026-11-30 ~ 12-02 (v0.3.0 Windows 확인, 릴리스 파일 이름, Ubuntu PC 세션)

- v0.3.0 Windows 판(2026-11-30, Windows 의 RouteWorker 세션): 태그 v0.3.0 에서 test·clippy·release 빌드, 소유자와 화면 확인. lucide 아이콘(새로 고침, 추가, 편집, 삭제, 검색, 경고, 방패), 일반 권한의 읽기 전용 배너, "관리자 권한으로 다시 시작" 모두 정상. zip 에는 `RouteWorker.exe`, `LICENSE`, `README.md`, `LICENSE-lucide.txt` (helper 없음).
- Windows 세션 정리(2026-11-30): Windows PC 의 개인 저장소 넷(BLEWorker, PDFWorker, TERMWorker, RouteWorker)은 이제 세션 하나("[Win]PersonalWorker", 클론 `~\PersoanlWorker\RouteWorker`)가 맡는다. 예전 "RouteWorker"·"BLEWorker" Windows 세션은 소유자 판단으로 닫는다.
- 홈페이지 그림용 임시 브랜치 `site-assets-2026-11-30`: DHPLab 세션이 Linux 그림 4장을 받아 간 뒤 지웠다(원격에는 `main` 만 남음).
- 릴리스 파일 이름(2026-12-01, 소유자 결정): 위 "릴리스 파일 이름 규칙". v0.3.0 첨부 4개는 다시 빌드하지 않고 이름만 바꿨다(내용·SHA-256 그대로). SHA256SUMS·릴리스 노트도 고치고, 새 주소로 내려받아 대조 OK. 커밋 ccf6e8b(`installer/build-linux.sh`, README, `docs/LINUX.md`, 이 파일). 옛 이름 주소는 404 가 된다.
- 홈페이지(2026-12-02): dhplab-web 864b522 로 `/routeworker/`, `/ko/routeworker/`, 홈 카드의 링크를 새 이름으로 고쳤다(소유자 승인 배포). 라이브에서 내려받기 링크 4개와 태그 링크 200, 페이지의 SHA-256 4개 일치, 옛 이름 0건을 확인했다.

### 2026-11-22 (v0.2.1: 아이콘, 정보 화면)

- 사용자 요청: 로고·아이콘 변경과 About 추가. 디자인은 DHPLab 세션이 준비 — 후보 3개 중 사용자가 **A(fork)** 선택.
- 사용자 결정: 저작권 표기 **"Copyright (c) 2026 DHPLab Consulting"** (LICENSE도 변경), 앱 안 문의처는
  **웹사이트만** (이메일 넣지 않음). 퍼블리셔 표기 "DHPLab Consulting".
- 추가한 것:
  - `assets/routeworker.ico`: DHPLab이 준 PNG 16~256px를 PNG 압축 항목으로 묶어 직접 만듦.
    System.Drawing.Icon은 256px PNG 항목을 못 읽으니 WIC(`IconBitmapDecoder`)로 7개 크기를 확인할 것.
  - `build.rs`(`winresource`): exe 아이콘, ProductName/CompanyName/LegalCopyright 등 버전 정보.
  - 창 아이콘: `eframe::icon_data::from_png_bytes`(추가 의존성 없음).
  - 도구 모음 오른쪽 끝 "정보" 버튼 → 정보 대화 상자: 아이콘, 이름, 버전(`CARGO_PKG_VERSION`), 한 줄 설명,
    DHPLab 가로 로고(밝은 배경용, 2000px 원본을 640px로 축소만 함, 180px로 표시 — 브랜드 규칙: 최소 140px,
    여백은 마크 높이의 1/4 이상, 색·비율 변경 금지 — `dhplab-web\docs\BRAND.md`), 저작권, MIT, dhplab.com·GitHub 링크.
  - 제품 페이지 https://dhplab.com/routeworker/ 링크는 공개 후에 넣기로 함 → 같은 날 공개 연락을 받아 정보 화면과 README에
    한국어 페이지(`/ko/routeworker/`) 링크를 추가함 (main에만 반영, 릴리스는 아직 v0.2.1).
  - **새 릴리스를 내면 DHPLab 세션에 알릴 것** — 사이트의 버전·릴리스 링크는 손으로 고친다.
- `Cargo.toml` version 0.2.1, 릴리스 v0.2.1 (첨부 이름 규칙은 v0.2.0과 같음).

## UI를 눈으로 확인하는 방법 (마우스/키보드 제어 없이)

`tools/capture.ps1`이 exe를 띄우고 `PrintWindow`로 창만 캡처한다. 실제 커서를 움직이지 않고
`PostMessage`로 클릭을 보낼 수 있다 (좌표는 캡처 이미지 기준 픽셀).

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\capture.ps1 `
  -Exe target\debug\routeworker.exe -Out C:\임시경로\shot.png -Clicks "L:100,250;R:100,340"
```

- `L:` 좌클릭, `R:` 우클릭, `D:` 더블클릭. `T:`(문자 입력)는 동작하지 않는다.
- 사용자가 실제 마우스를 그 창 위에 올려 두면 클릭 위치가 어긋날 수 있다.
- **반대로 실제 커서가 창 밖에 있으면 `L:` 클릭이 아예 먹지 않을 수 있다** (2026-11-17, 호버만 되고 클릭 무반응).
  원인 추정: 스크립트가 이동→150ms→누름→60ms→뗌으로 쉬어 가며 보내는 사이에 winit이 실제 커서 위치 기준의
  `WM_MOUSELEAVE`/이동을 받아 egui가 포인터를 잃고, 그 뒤 온 버튼 메시지는 버려진다. 한 번 이렇게 되면
  그 인스턴스는 이후 클릭도 계속 무시했으므로 새로 띄울 것.
  이동·누름·뗌을 **쉬지 않고 연달아** `PostMessage`하면 동작했다 (egui가 같은 프레임의 터치 탭처럼 처리).
  `capture.ps1`에는 아직 반영하지 않았다.
- 테마 지정(캡처·시험용): 환경 변수 `ROUTEWORKER_THEME=light|dark` 로 시스템 설정 대신 그 테마로 연다(없거나 다른 값이면 시스템을 따른다). 사용자 기능이 아니라 README 에는 적지 않는다.
- 클릭에 기대지 않는 가장 확실한 방법: 원하는 대화 상자/선택 상태를 `App::new`에서 코드로 만들고 캡처한 뒤 원복.
- 관리자 전용 버튼/대화 상자를 보려면 `App::new`의 `elevated`를 잠깐 `true`로 바꿔 확인하고 **반드시 원복**한다
  (실제 API 호출은 권한이 없으면 거부되므로 시스템은 바뀌지 않는다).

## 다음 할 일 / 미해결

- ~~실제 키보드로 Ctrl/Shift+클릭, Delete, Ctrl+A, Esc 동작 확인~~ — 사용자 확인 완료 (2026-11-15).
- ~~관리자 권한에서 단일/다중/일괄 삭제~~ — 사용자 확인 완료 (2026-11-15).
- ~~관리자 권한에서 라우트 추가 → 편집~~ — 사용자 확인 완료 (2026-11-15).
- ~~lucide 아이콘 화면 확인(Windows)~~ — v0.3.0 Windows 판에서 소유자와 확인 (2026-11-30). zip 에 `LICENSE-lucide.txt` 포함됨.
- 다음 릴리스: Windows 첨부는 손으로 올리므로 이름 규칙(`RouteWorker-<버전>-windows-x64.exe`·`.zip`)을 지키고, 올린 뒤 DHPLab 세션에 링크·해시를 알린다.
- 영구 라우트 저장/삭제와 재부팅 후 적용 여부 확인
  (테스트용 대상은 문서용 대역 `198.51.100.0/24` 권장).
- ~~사용자의 첫 요청 문장이 끝나지 않았으므로 추가 요구 사항 확인~~ — 사용자가 "내 요구는 거의 완벽하게
  구현한 것 같다"고 함 (2026-11-15). "거의"에 해당하는 부족한 점이 무엇인지는 말하지 않았음.
- 후보 개선(요청받은 것은 아님): `tools/capture.ps1` 클릭을 "연달아 보내기" 방식으로 바꾸기, ~~exe 아이콘/버전 리소스~~(v0.2.1에서 함), 라우트 목록 내보내기·가져오기,
  IPv6 영구 라우트(netsh 저장소), 릴리스 exe 크기 축소(`glow` 렌더러, `opt-level="s"`, LTO).
