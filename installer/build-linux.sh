#!/usr/bin/env bash
# RouteWorker Linux 배포 파일 만들기 (Ubuntu/Debian x86_64 에서 실행, docs/LINUX.md 9절)
#   사용법:  bash installer/build-linux.sh          # .deb + AppImage
#            bash installer/build-linux.sh --deb    # .deb 만
#            bash installer/build-linux.sh --check-leaks <파일|폴더>...   # 경로 새김 검사만 (빌드 안 함)
#   결과:    dist/RouteWorker-<버전>-linux-x64.deb, dist/RouteWorker-<버전>-linux-x64.AppImage
#
# 지원 범위: glibc 2.35 이상 (Ubuntu 22.04+, Debian 12+).
#   빌드 PC의 glibc가 더 새것이어도 zig(cargo-zigbuild)로 glibc 2.35 기준으로 링크한다 (PDFWorker 와 같은 방식).
#
# .deb 에는 앱, 권한 도우미(/usr/lib/routeworker/routeworker-helper), polkit 정책이 들어간다.
# AppImage 는 읽기 전용(AppImage)이다: 앱만 넣고 도우미·정책은 넣지 않는다 (앱도 AppImage 실행이면 편집을 끈다).
#
# 빌드 PC 의 홈 경로(계정 이름)가 배포 파일에 남지 않게 한다: 빌드는 경로를 가려서 하고(--remap-path-prefix, -ffile-prefix-map),
# 끝나면 바이너리·.deb·AppDir 안에 계정 이름, $HOME, /home/ 이 글자로 남았는지 보고 있으면 실패한다.
# 의존성은 맨 처음 한 번 받고(cargo fetch --locked), 그 뒤 cargo 는 모두 --frozen (네트워크·Cargo.lock 변경 없음).
# 서드파티 고지 THIRD-PARTY-NOTICES.txt 는 저장소에 커밋해 둔 파일이다: 여기서는 만들지 않고, 낡았으면(의존성이 바뀌었는데
# 다시 만들어 커밋하지 않았으면) 빌드 전에 멈춘다 (node tools/gen-third-party-notices.mjs --check). .deb 와 AppImage 에 그 파일이 들어간다.
#
# 필요 (한 번만):
#   sudo apt install build-essential pkg-config curl file xz-utils binutils nodejs   # node: 서드파티 고지 검사(tools/gen-third-party-notices.mjs)
#   sudo apt install libxkbcommon-x11-0 libxcb-xkb1    # AppImage 에 넣을 창 라이브러리 (없으면 넣지 않고 경고)
#   curl https://sh.rustup.rs -sSf | sh
#   cargo install cargo-deb cargo-zigbuild
#   zig 와 appimagetool 은 없으면 이 스크립트가 target/ 아래에 받아 둔다 (공식 배포본)
set -euo pipefail
# 만드는 파일의 권한을 umask 에 맡기지 않는다: 그룹 쓰기가 켜진 umask(002)로 만들면 AppRun 이 0775 가 된다 (배포본은 0755).
umask 022
cd "$(dirname "$0")/.."
ROOT="$PWD"

# 빌드 PC 의 홈 경로가 파일 안에 글자로 남았는지 본다 (계정 이름, $HOME, /home/ 을 ASCII 와 UTF-16LE 로).
# 하나라도 있으면 어느 파일에 몇 번인지 적고 1 을 돌려준다. 인자: 파일 또는 폴더 (폴더는 안을 모두).
leak_check() {
    local user need rc=0 label hex f n p
    user="$(id -un)"
    for p in "$@"; do
        [ -e "$p" ] || { echo "오류: 검사할 경로가 없음: $p" >&2; return 2; }
    done
    for need in "$user" "$HOME" "/home/"; do
        [ -n "$need" ] || continue
        label="$need"
        [ "$need" = "$user" ] && label="계정 이름"
        hex="$(printf '%s' "$need" | od -An -v -tx1 | sed -E 's/ ([0-9a-f]{2})/\\x\1\\x00/g')"
        while IFS= read -r -d '' f; do
            n="$(LC_ALL=C grep -aoF -- "$need" "$f" | wc -l || true)"
            if [ "$n" -gt 0 ]; then echo "   새김: $f: $label (ASCII) $n 번" >&2; rc=1; fi
            n="$(LC_ALL=C grep -aoP -- "$hex" "$f" | wc -l || true)"
            if [ "$n" -gt 0 ]; then echo "   새김: $f: $label (UTF-16LE) $n 번" >&2; rc=1; fi
        done < <(find "$@" -type f -print0)
    done
    [ "$rc" -eq 0 ] && echo "   경로 새김 없음: $*"
    return "$rc"
}
if [ "${1:-}" = "--check-leaks" ]; then
    shift
    leak_check "$@"    # 새김이 있으면 1, 경로가 없으면 2 로 멈춘다 (set -e)
    exit 0
fi

GLIBC_MIN="2.35"
TRIPLE="x86_64-unknown-linux-gnu"
ZIG_VERSION="0.13.0"
APP_ID="com.dhplab.routeworker"
OUT="target/$TRIPLE/release"
BIN="$OUT/routeworker"
HELPER="$OUT/routeworker-helper"

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
DEB="dist/RouteWorker-${VERSION}-linux-x64.deb"
APPIMAGE="dist/RouteWorker-${VERSION}-linux-x64.AppImage"
echo "== RouteWorker $VERSION (glibc $GLIBC_MIN 이상 대상)"

# 도우미 경로가 세 곳(앱 코드, polkit 정책, .deb)에서 같은지 먼저 본다. 다르면 pkexec 가 정책을 찾지 못한다.
HELPER_PATH="$(sed -nE 's/^pub const HELPER_PATH: &str = "([^"]+)";/\1/p' src/platform/linux/helper_client.rs)"
POLICY="packaging/linux/$APP_ID.policy"
if [ -z "$HELPER_PATH" ] || ! grep -q "policykit.exec.path\">$HELPER_PATH<" "$POLICY"; then
    echo "오류: HELPER_PATH($HELPER_PATH)와 $POLICY 의 exec.path 가 다름" >&2
    exit 1
fi
if ! grep -q "<release version=\"$VERSION\"" "packaging/linux/$APP_ID.metainfo.xml"; then
    echo "경고: packaging/linux/$APP_ID.metainfo.xml 의 <releases> 에 $VERSION 이 없음 (릴리스 전에 넣을 것)" >&2
fi

# zig: PATH 에 없으면 target/zig-<버전> 에 받아서 씀
if ! command -v zig >/dev/null; then
    ZIG_DIR="$ROOT/target/zig-linux-x86_64-$ZIG_VERSION"
    if [ ! -x "$ZIG_DIR/zig" ]; then
        echo "== zig $ZIG_VERSION 받기"
        mkdir -p target
        curl -fL -o "target/zig.tar.xz" "https://ziglang.org/download/$ZIG_VERSION/zig-linux-x86_64-$ZIG_VERSION.tar.xz"
        tar -xJf target/zig.tar.xz -C target
        rm target/zig.tar.xz
    fi
    export PATH="$ZIG_DIR:$PATH"
fi

# 파일이 요구하는 가장 높은 glibc 버전
max_glibc() { objdump -T "$1" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1; }
check_glibc() {
    local need; need="$(max_glibc "$1")"
    if [ -n "$need" ] && [ "$(printf '%s\n%s\n' "$need" "$GLIBC_MIN" | sort -V | tail -1)" != "$GLIBC_MIN" ]; then
        echo "오류: $1 이 glibc $need 를 요구함 (목표 $GLIBC_MIN 이하)" >&2
        return 1
    fi
    echo "   $1: glibc ${need:-없음}"
}

# 의존성은 여기서 한 번만 받는다 (git 의존성이 있으면 그것도). 대상(--target)을 주지 않아 모든 대상의 것을 받으므로,
# 이후 --frozen(= --locked --offline) 단계는 네트워크 없이 돈다.
echo "== 의존성 받기 (cargo fetch --locked)"
cargo fetch --locked

# 고지 파일이 의존성과 맞는지 (--check 는 파일을 쓰지 않고, 낡았거나 허용 목록 밖 라이선스가 있으면 실패한다).
# cargo metadata --locked 로 읽으므로 위에서 받은 의존성만으로 네트워크 없이 돈다.
echo "== 서드파티 고지 검사 (THIRD-PARTY-NOTICES.txt)"
node tools/gen-third-party-notices.mjs --check

# 테스트는 경로를 가리지 않은 기본 설정으로 돈다: target/debug 는 릴리스 산출물과 따로라 배포 파일에 들어가지 않고,
# 같은 RUSTFLAGS 를 주면 평소 손으로 돌리는 cargo test 의 빌드 캐시와 어긋나 번갈아 돌릴 때마다 다시 빌드된다.
echo "== 테스트 (이 PC 기준, 라우트를 바꾸는 시험은 #[ignore] 라 돌지 않음)"
cargo test --frozen

# 경로 가리기: 빌드 PC 의 홈 경로(계정 이름)가 바이너리에 남지 않게 한다 (Rust 는 RUSTFLAGS, C 코드는 CFLAGS).
# 넓은 접두($HOME)를 먼저 쓰고 좁은 것을 뒤에 둔다: 여러 접두가 맞으면 나중 것이 이긴다.
# RUSTFLAGS 는 .cargo/config.toml 의 rustflags 를 통째로 대신하고(지금은 그 파일이 없음) 빈칸으로 나뉘므로 경로에 빈칸이 있으면 못 쓴다.
CARGO_DIR="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_DIR="${RUSTUP_HOME:-$HOME/.rustup}"
if [ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
    echo "오류: CARGO_ENCODED_RUSTFLAGS 가 설정돼 있음 (RUSTFLAGS 보다 앞서므로 경로 가리기가 먹히지 않음). 비우고 다시" >&2
    exit 1
fi
for p in "$HOME" "$CARGO_DIR" "$RUSTUP_DIR" "$ROOT"; do
    case "$p" in *[[:space:]]*) echo "오류: 경로에 빈칸이 있어 RUSTFLAGS 로 가릴 수 없음: $p" >&2; exit 1 ;; esac
done
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$HOME=/home --remap-path-prefix=$CARGO_DIR=/cargo --remap-path-prefix=$RUSTUP_DIR=/rustup --remap-path-prefix=$ROOT=/build"
export CFLAGS="${CFLAGS:+$CFLAGS }-ffile-prefix-map=$HOME=/home -ffile-prefix-map=$CARGO_DIR=/cargo -ffile-prefix-map=$ROOT=/build"
export CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }-ffile-prefix-map=$HOME=/home -ffile-prefix-map=$CARGO_DIR=/cargo -ffile-prefix-map=$ROOT=/build"

echo "== 릴리스 빌드 (zig, glibc $GLIBC_MIN): routeworker, routeworker-helper"
cargo zigbuild --frozen --release --bins --target "$TRIPLE.$GLIBC_MIN"
echo "== glibc 요구 버전 확인"
check_glibc "$BIN"
check_glibc "$HELPER"
echo "== 빌드 경로 새김 확인 (바이너리)"
leak_check "$BIN" "$HELPER" || { echo "오류: 바이너리에 빌드 PC 의 홈 경로가 남음" >&2; exit 1; }

echo "== .deb 만들기"
# --target 을 주면 cargo-deb 가 assets 의 target/release/ 경로를 target/<triple>/release/ 로 바꿔 읽음
rm -f dist/RouteWorker-*-linux-x64.deb dist/routeworker_*.deb
cargo deb --no-build --frozen --target "$TRIPLE" --output "$DEB"
ls -1 dist/*.deb
dpkg-deb -f "$DEB" Depends
# 도우미가 정책과 같은 경로에 root 소유(0/0) 0755 로 들어갔는지
if ! dpkg-deb -c "$DEB" | grep -qE "^-rwxr-xr-x (0/0|root/root) .* \.$HELPER_PATH\$"; then
    echo "오류: $DEB 에 $HELPER_PATH 가 root:root 0755 로 없음" >&2
    exit 1
fi
echo "== 빌드 경로 새김 확인 (.deb 안: 파일과 제어 정보)"
DEBX="$ROOT/target/leakcheck-deb"
rm -rf "$DEBX"
mkdir -p "$DEBX/data" "$DEBX/control"
dpkg-deb -x "$DEB" "$DEBX/data"
dpkg-deb -e "$DEB" "$DEBX/control"
leak_check "$DEBX" || { echo "오류: $DEB 에 빌드 PC 의 홈 경로가 남음" >&2; exit 1; }
rm -rf "$DEBX"

if [ "${1:-}" = "--deb" ]; then exit 0; fi

echo "== AppImage 만들기 (읽기 전용(AppImage): 도우미·polkit 정책 없음)"
APPDIR="$ROOT/target/AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/share/doc/routeworker" "$APPDIR/usr/share/metainfo" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps"
cp "$BIN" "$APPDIR/usr/bin/"
# winit 이 dlopen 으로 읽는데 배포판 기본 설치에 없을 수 있는 라이브러리 (AppRun 이 LD_LIBRARY_PATH 에 넣음)
for lib in libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
    src="$(/sbin/ldconfig -p | awk -v l="$lib" '$1 == l && /x86-64/ { print $NF; exit }')"
    if [ -z "$src" ]; then
        echo "경고: $lib 이 이 PC에 없어 AppImage 에 넣지 못함 (X11 에서 실행 안 될 수 있음)" >&2
    elif check_glibc "$src"; then
        cp -L "$src" "$APPDIR/usr/lib/"
    else
        echo "경고: $lib 은 glibc 가 너무 새것이라 넣지 않음" >&2
    fi
done
cp packaging/linux/AppRun "$APPDIR/AppRun"
chmod +x "$APPDIR/AppRun"
cp "packaging/linux/$APP_ID.desktop" "$APPDIR/"
cp "packaging/linux/$APP_ID.metainfo.xml" "$APPDIR/usr/share/metainfo/"
cp assets/routeworker-icon-256.png "$APPDIR/$APP_ID.png"
cp assets/routeworker-icon-256.png "$APPDIR/usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
# .deb 의 /usr/share/doc/routeworker 와 같은 내용. 정보 창이 usr/bin/routeworker 에서 ../share/doc/routeworker/ 를 찾는다.
cp LICENSE assets/LICENSE-lucide.txt THIRD-PARTY-NOTICES.txt "$APPDIR/usr/share/doc/routeworker/"
dpkg-deb --fsys-tarfile "$DEB" | tar -xO ./usr/share/doc/routeworker/copyright > "$APPDIR/usr/share/doc/routeworker/copyright"
echo "== 빌드 경로 새김 확인 (AppDir)"
leak_check "$APPDIR" || { echo "오류: AppDir 에 빌드 PC 의 홈 경로가 남음" >&2; exit 1; }
TOOL="$ROOT/target/appimagetool-x86_64.AppImage"
if [ ! -x "$TOOL" ]; then
    curl -fL -o "$TOOL" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
    chmod +x "$TOOL"
fi
# FUSE 가 없는 환경에서도 돌도록 압축을 풀어 실행
rm -f dist/RouteWorker-*.AppImage
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" "$APPDIR" "$APPIMAGE"
echo "== 완료"
ls -lh dist/*.deb dist/*.AppImage
