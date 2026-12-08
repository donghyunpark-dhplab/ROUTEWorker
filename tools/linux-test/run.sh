#!/usr/bin/env bash
# RouteWorker Linux 시험 컨테이너 관리 (자세한 설명은 README.md).
#
# 안전 규칙: 이 스크립트가 만드는 이름은 모두 `routeworker-` 로 시작한다. 다른 컨테이너·이미지·볼륨은 건드리지 않는다.
# --privileged, --network host, 호스트 PID/IPC 공유, 호스트 /run/dbus·/sys 마운트를 쓰지 않는다.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
IMAGE="${RW_IMAGE:-routeworker-test:24.04}"
CONTAINER="routeworker-test"
VOLUME="routeworker-cache"
NETWORK="routeworker-net"
# 격리 네트워크(IPv4 + IPv6 ULA). 호스트의 어떤 대역과도 겹치지 않는 값을 쓴다.
NET_V4="172.30.57.0/24"
NET_V6="fd57:52:57::/64"

die() { echo "오류: $*" >&2; exit 1; }
running() { [ "$(docker inspect -f '{{.State.Running}}' "$CONTAINER" 2>/dev/null || true)" = "true" ]; }
exists() { docker inspect "$CONTAINER" >/dev/null 2>&1; }

usage() {
    cat <<USAGE
사용법: $0 <명령> [인자]
  build            이미지 빌드 ($IMAGE)
  up               네트워크·볼륨·컨테이너($CONTAINER)를 만들고 시작 (이미 있으면 시작만)
  exec <명령...>   컨테이너 안에서 명령 실행 (root, /src 에서)
  user <명령...>   일반 사용자(tester)로 실행
  shell            컨테이너 안 bash
  status           상태 요약
  cargo <인자...>  컨테이너 안에서 cargo 실행 (target 은 볼륨)
  down             컨테이너 정지·삭제 (볼륨·이미지는 남김)
  purge            down + 네트워크·볼륨·이미지까지 삭제 (routeworker-* 만)
  host-snapshot    호스트 라우트·NM 프로필 읽기 전용 스냅샷을 표준 출력으로 (전후 비교용)
USAGE
}

cmd_build() {
    docker build -t "$IMAGE" -f "$HERE/Dockerfile" "$HERE"
}

cmd_up() {
    docker image inspect "$IMAGE" >/dev/null 2>&1 || cmd_build
    docker network inspect "$NETWORK" >/dev/null 2>&1 || \
        docker network create --ipv6 --subnet "$NET_V4" --subnet "$NET_V6" "$NETWORK" >/dev/null
    docker volume inspect "$VOLUME" >/dev/null 2>&1 || docker volume create "$VOLUME" >/dev/null
    if exists; then
        running || docker start "$CONTAINER" >/dev/null
    else
        # NET_ADMIN: 컨테이너 자신의 네트워크 네임스페이스 안에서만 라우트·dummy 장치·NM 을 다룬다.
        # 그 밖의 capability 는 Docker 기본값(SETUID/SETGID 는 pkexec 의 setuid 에, CHOWN/DAC_OVERRIDE 는 root 작업에 쓰임).
        # 저장소는 읽기 전용(/src). 빌드 결과와 cargo 캐시는 볼륨(/cache).
        docker run -d --name "$CONTAINER" --init \
            --network "$NETWORK" \
            --cap-add NET_ADMIN \
            --hostname routeworker-test \
            -v "$REPO":/src:ro \
            -v "$VOLUME":/cache \
            --label com.dhplab.routeworker.test=1 \
            "$IMAGE" sleep infinity >/dev/null
    fi
    docker exec "$CONTAINER" mkdir -p /cache/cargo /cache/target
    echo "$CONTAINER 실행 중 (이미지 $IMAGE, 네트워크 $NETWORK, 볼륨 $VOLUME)"
}

need_running() { running || die "$CONTAINER 가 실행 중이 아닙니다. '$0 up' 을 먼저 실행하세요."; }

cmd_exec() {
    need_running
    [ $# -gt 0 ] || die "실행할 명령이 없습니다."
    local tty=()
    [ -t 0 ] && [ -t 1 ] && tty=(-t)
    docker exec -i "${tty[@]}" -w /src "$CONTAINER" "$@"
}

cmd_user() {
    need_running
    [ $# -gt 0 ] || die "실행할 명령이 없습니다."
    local tty=()
    [ -t 0 ] && [ -t 1 ] && tty=(-t)
    docker exec -i "${tty[@]}" -u tester -w /home/tester "$CONTAINER" "$@" # check-public: allow (container user)
}

cmd_shell() { cmd_exec bash -l; }

cmd_cargo() { cmd_exec cargo "$@"; }

cmd_status() {
    if exists; then
        docker ps -a --filter "name=^${CONTAINER}$" --format '{{.Names}}\t{{.Image}}\t{{.Status}}'
        docker exec "$CONTAINER" ip -brief addr 2>/dev/null || true
    else
        echo "$CONTAINER 없음"
    fi
    docker images "$IMAGE" --format '이미지 {{.Repository}}:{{.Tag}} {{.Size}}'
}

cmd_down() {
    if exists; then
        docker rm -f "$CONTAINER" >/dev/null
        echo "$CONTAINER 삭제됨 (볼륨 $VOLUME, 이미지 $IMAGE 는 남김)"
    else
        echo "$CONTAINER 없음"
    fi
}

cmd_purge() {
    cmd_down
    docker network rm "$NETWORK" >/dev/null 2>&1 && echo "네트워크 $NETWORK 삭제됨" || true
    docker volume rm "$VOLUME" >/dev/null 2>&1 && echo "볼륨 $VOLUME 삭제됨" || true
    docker image rm "$IMAGE" >/dev/null 2>&1 && echo "이미지 $IMAGE 삭제됨" || true
}

# 호스트 상태를 읽기만 한다. 시험 전후에 저장해 diff 로 비교한다.
cmd_host_snapshot() {
    echo "## ip -j route show"; ip -j route show
    echo "## ip -j -6 route show"; ip -j -6 route show
    echo "## nmcli -t con show"; nmcli -t con show
}

main() {
    local c="${1:-}"; [ $# -gt 0 ] && shift
    case "$c" in
        build) cmd_build ;;
        up) cmd_up ;;
        exec) cmd_exec "$@" ;;
        user) cmd_user "$@" ;;
        shell) cmd_shell ;;
        cargo) cmd_cargo "$@" ;;
        status) cmd_status ;;
        down) cmd_down ;;
        purge) cmd_purge ;;
        host-snapshot) cmd_host_snapshot ;;
        ""|-h|--help|help) usage ;;
        *) usage; exit 2 ;;
    esac
}
main "$@"
