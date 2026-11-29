#!/bin/bash
# 시험 2: NM 프로필 + 정적 라우트, 그리고 외부(netlink) 라우트를 NM 이 지우는지.
set -x
ip link show dummy0 >/dev/null 2>&1 || { ip link add dummy0 type dummy; ip link set dummy0 up; }
r() { echo "--- kernel dummy0 routes:"; ip route show dev dummy0; ip -6 route show dev dummy0 | grep -v '^fe80'; }
nmcli con delete rw-test 2>/dev/null
nmcli con add type dummy ifname dummy0 con-name rw-test ipv4.method manual ipv4.addresses 10.99.0.1/24 ipv6.method manual ipv6.addresses fd99::1/64 connection.autoconnect no
nmcli con up rw-test; sleep 1; r
# 1. 프로필에 정적 라우트를 넣고 reapply
nmcli con modify rw-test +ipv4.routes "198.51.100.0/24 10.99.0.254 50" +ipv6.routes "2001:db8:1::/48 fd99::fe 50"
nmcli -f ipv4.routes,ipv6.routes con show rw-test
echo "(modify 직후, 아직 적용 전)"; r
nmcli dev reapply dummy0; sleep 1; echo "(reapply 후)"; r
# 2. 프로필에서 라우트 제거 후 reapply
nmcli con modify rw-test -ipv4.routes "198.51.100.0/24 10.99.0.254 50" -ipv6.routes "2001:db8:1::/48 fd99::fe 50"
nmcli dev reapply dummy0; sleep 1; echo "(제거+reapply 후)"; r
