#!/bin/bash
# NM 영구 라우트 백엔드(src/platform/linux/nm.rs) 통합 시험. **시험 컨테이너 안에서 root 로** 실행한다.
#   run.sh exec bash /src/tools/linux-test/tests/t4-nm-rust.sh
# 1) root: 목록·추가·교체·삭제·IPv6·on-link·메모리 전용 프로필·외부 연결 거부·NM 자동 유선 연결
# 2) root: 화면 흐름(app::container_tests) — 영구 추가·편집·한 번에 삭제, 프로필과 커널 표 둘 다 확인
# 3) 일반 사용자 tester: polkit 규칙 없음 → 권한 오류 문구, 시험용 규칙으로 허용 → 성공
set -euo pipefail
[ -f /.dockerenv ] || { echo "컨테이너 밖에서는 돌리지 않는다" >&2; exit 1; }
[ "$(id -u)" = 0 ] || { echo "root 로 실행" >&2; exit 1; }

/src/tools/linux-test/start-services.sh dbus nm polkit >/dev/null

# 자동 유선 연결 시험용(컨테이너 안에서만): eth0 말고는 NM 이 "Wired connection N" 을 만들게 한다.
conf=/etc/NetworkManager/conf.d/95-routeworker-autodefault.conf
if [ ! -f "$conf" ]; then
    printf '[main]\nno-auto-default=interface-name:eth0\n' >"$conf"
    pkill -x NetworkManager || true
    while pgrep -x NetworkManager >/dev/null; do sleep 0.2; done
    /src/tools/linux-test/start-services.sh nm >/dev/null
fi
# DHCP 서버(자동 유선 연결이 활성화되려면 필요). 이미지에 없으면 컨테이너에만 설치한다.
autodefault=1
command -v dnsmasq >/dev/null || { apt-get update -qq && apt-get install -y -qq --no-install-recommends dnsmasq-base >/dev/null; } \
    || { echo "dnsmasq 를 설치하지 못함: 자동 유선 연결 시험은 SKIP"; autodefault=0; }

cd /src
T="${CARGO_TARGET_DIR:-/cache/target}"
cargo build --locked --bins
bin=$(cargo test --locked --no-run 2>&1 | sed -n 's/.*Executable unittests src\/main.rs (\(.*\))/\1/p')
[ -x "$bin" ] || { echo "시험 바이너리를 찾지 못함" >&2; exit 1; }
echo "시험 바이너리: $bin"

export RW_NM_CONTAINER=1
echo "### root 시험"
RW_NM_AUTODEFAULT=$autodefault "$bin" --ignored --test-threads=1 --nocapture \
    platform::linux::nm::container_tests:: --skip nm_nonroot_user

echo "### 화면 흐름 시험 (영구 추가·편집·삭제를 화면이 부르는 함수로, \"지금만\" 라우트는 도우미로)"
# ROUTEWORKER_TEST_HELPER: 디버그 빌드 + root 에서만 받는 덮어쓰기 (pkexec 없이 도우미를 직접 띄운다).
ROUTEWORKER_TEST_HELPER="$T/debug/routeworker-helper" "$bin" --ignored --exact --nocapture \
    app::container_tests::ui_persistent_flow_on_nm_device

echo "### 일반 사용자 시험 (프로필 rwdeny 는 root 가 만든다)"
cleanup() {
    rm -f /etc/polkit-1/rules.d/60-routeworker-nm-test.rules
    nmcli con delete rwdeny >/dev/null 2>&1 || true
    ip link del rwdeny 2>/dev/null || true
}
trap cleanup EXIT
cleanup
ip link add rwdeny type dummy
nmcli con add type dummy ifname rwdeny con-name rwdeny ipv4.method manual ipv4.addresses 10.123.28.1/24 ipv6.method disabled >/dev/null
nmcli con up rwdeny >/dev/null
one=platform::linux::nm::container_tests::nm_nonroot_user
runuser -u tester -- env RW_NM_CONTAINER=1 RW_NM_EXPECT=denied "$bin" --ignored --exact --nocapture "$one"

# 시험용 polkit 규칙: tester 에게 NM 동작을 허용한다 (컨테이너 안에서만, 끝나면 지운다).
cat >/etc/polkit-1/rules.d/60-routeworker-nm-test.rules <<'RULES'
polkit.addRule(function (action, subject) {
    if (action.id.indexOf("org.freedesktop.NetworkManager.") === 0 && subject.user === "tester") {
        return polkit.Result.YES;
    }
});
RULES
sleep 2  # polkitd 가 규칙 파일 변경을 읽을 시간
runuser -u tester -- env RW_NM_CONTAINER=1 RW_NM_EXPECT=allowed "$bin" --ignored --exact --nocapture "$one"
ip -o -4 route show dev rwdeny proto static
echo "### t4-nm-rust: 모두 통과"
