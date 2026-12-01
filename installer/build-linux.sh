#!/usr/bin/env bash
# RouteWorker Linux 배포 파일 만들기 (Ubuntu/Debian x86_64 에서 실행, docs/LINUX.md 9절)
#   사용법:  bash installer/build-linux.sh          # .deb + AppImage
#            bash installer/build-linux.sh --deb    # .deb 만
#   결과:    dist/RouteWorker-<버전>-linux-x64.deb, dist/RouteWorker-<버전>-linux-x64.AppImage
#
# 지원 범위: glibc 2.35 이상 (Ubuntu 22.04+, Debian 12+).
#   빌드 PC의 glibc가 더 새것이어도 zig(cargo-zigbuild)로 glibc 2.35 기준으로 링크한다 (PDFWorker 와 같은 방식).
#
# .deb 에는 앱, 권한 도우미(/usr/lib/routeworker/routeworker-helper), polkit 정책이 들어간다.
# AppImage 는 보기 전용이다: 앱만 넣고 도우미·정책은 넣지 않는다 (앱도 AppImage 실행이면 편집을 끈다).
#
# 필요 (한 번만):
#   sudo apt install build-essential pkg-config curl file xz-utils binutils
#   sudo apt install libxkbcommon-x11-0 libxcb-xkb1    # AppImage 에 넣을 창 라이브러리 (없으면 넣지 않고 경고)
#   curl https://sh.rustup.rs -sSf | sh
#   cargo install cargo-deb cargo-zigbuild && cargo install cargo-about --features cli
#   zig 와 appimagetool 은 없으면 이 스크립트가 target/ 아래에 받아 둔다 (공식 배포본)
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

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

echo "== 테스트 (이 PC 기준, 라우트를 바꾸는 시험은 #[ignore] 라 돌지 않음)"
cargo test

echo "== 릴리스 빌드 (zig, glibc $GLIBC_MIN): routeworker, routeworker-helper"
cargo zigbuild --release --bins --target "$TRIPLE.$GLIBC_MIN"
echo "== glibc 요구 버전 확인"
check_glibc "$BIN"
check_glibc "$HELPER"

echo "== 라이선스 고지 생성"
rm -rf dist/licenses
mkdir -p dist/licenses
cargo about generate about.hbs --target "$TRIPLE" --output-file dist/licenses/THIRD_PARTY_LICENSES.html
cp LICENSE assets/LICENSE-lucide.txt dist/licenses/

echo "== .deb 만들기"
# --target 을 주면 cargo-deb 가 assets 의 target/release/ 경로를 target/<triple>/release/ 로 바꿔 읽음
rm -f dist/RouteWorker-*-linux-x64.deb dist/routeworker_*.deb
cargo deb --no-build --target "$TRIPLE" --output "$DEB"
ls -1 dist/*.deb
dpkg-deb -f "$DEB" Depends
# 도우미가 정책과 같은 경로에 root 소유(0/0) 0755 로 들어갔는지
if ! dpkg-deb -c "$DEB" | grep -qE "^-rwxr-xr-x (0/0|root/root) .* \.$HELPER_PATH\$"; then
    echo "오류: $DEB 에 $HELPER_PATH 가 root:root 0755 로 없음" >&2
    exit 1
fi

if [ "${1:-}" = "--deb" ]; then exit 0; fi

echo "== AppImage 만들기 (보기 전용: 도우미·polkit 정책 없음)"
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
cp -r dist/licenses/* "$APPDIR/usr/share/doc/routeworker/"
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
