#!/bin/bash
# 시험 2d: docs/LINUX.md 6절의 흐름을 D-Bus 로 그대로: Update2(TO_DISK) 로 프로필에 라우트 저장 -> 장치 Reapply -> 커널 확인 -> 제거.
# 전제: start-services.sh 실행됨, dummy0 + 프로필 rw-test(t2-nm.sh) 활성.
U=$(nmcli -g connection.uuid con show rw-test)
PY="python3 /src/tools/linux-test/tests/nm_dbus.py $U"
$PY add 198.51.100.0 24 10.99.0.254 55; sleep 1; echo "[커널]"; ip route show dev dummy0 | grep -v kernel
echo "[디스크: netplan 이 저장소]"; ls /etc/netplan/; grep -A3 routes: /etc/netplan/90-NM-*.yaml; grep route /run/NetworkManager/system-connections/netplan-dummy0.nmconnection
$PY del 198.51.100.0 24 10.99.0.254 55; sleep 1; echo "[제거 후 커널]"; ip route show dev dummy0 | grep -v kernel; echo "(끝)"
