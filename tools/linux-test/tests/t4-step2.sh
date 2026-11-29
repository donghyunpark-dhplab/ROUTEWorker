#!/bin/bash
# 시험 4 (docs/LINUX.md 10절 2단계): 진짜 도우미 + polkit 정책을 설치하고, 라우트를 바꾸는 시험(#[ignore])까지 모두 돌린다.
# 컨테이너 안에서 root 로: bash /src/tools/linux-test/tests/t4-step2.sh   (전제: start-services.sh 실행됨)
set -euo pipefail
cd /src
T="${CARGO_TARGET_DIR:-/cache/target}"
cargo build --locked --bins
cargo test --locked --no-run

# 진짜 도우미와 패키지용 정책을 .deb 와 같은 경로에 설치한다 (t3 의 가짜 도우미를 덮어쓴다).
install -d /usr/lib/routeworker /usr/share/polkit-1/actions
install -m 0755 "$T/debug/routeworker-helper" /usr/lib/routeworker/routeworker-helper
install -m 0644 packaging/linux/com.dhplab.routeworker.policy /usr/share/polkit-1/actions/
sleep 1
pkaction --verbose --action-id com.dhplab.routeworker.modify-routes

# 시험용 덮어쓰기(ROUTEWORKER_TEST_HELPER, 디버그 빌드 + root 에서만 받음): pkexec 없이 도우미를 직접 띄운다.
# 래퍼는 실행마다 한 줄을 남겨 "배치 = 도우미 한 번"을 셀 수 있게 한다.
install -d /usr/local/libexec
cat >/usr/local/libexec/rw-test-helper-wrapper <<WRAP
#!/bin/sh
echo "\$\$" >> /tmp/rw-helper-runs.log
exec "$T/debug/routeworker-helper"
WRAP
chmod 0755 /usr/local/libexec/rw-test-helper-wrapper
: >/tmp/rw-helper-runs.log

ROUTEWORKER_CONTAINER_TESTS=1 ROUTEWORKER_TEST_HELPER=/usr/local/libexec/rw-test-helper-wrapper \
    cargo test --locked -- --include-ignored --test-threads=1
echo "도우미 실행 횟수(덮어쓰기 경로): $(wc -l </tmp/rw-helper-runs.log)"
