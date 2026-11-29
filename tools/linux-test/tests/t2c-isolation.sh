#!/bin/bash
r() { echo "  [$1]"; ip route show | grep -E 'static|boot|^19|^20|^10\.5' | grep -v kernel | sed 's/^/    v4 /'; ip route show table 100 | sed 's/^/    t100 /'; }
nmcli con show --active
echo "== J. 비관리 장치(eth0)의 외부 라우트와 dummy0 의 table 100 라우트는 dummy0 reapply 에도 살아남는가"
ip route add 203.0.113.0/24 via 172.30.57.1 dev eth0 proto static metric 70
ip route add 198.51.100.0/24 via 10.99.0.254 dev dummy0 table 100
ip route add 198.51.100.0/24 via 10.99.0.254 dev dummy0 proto static metric 50
r before; nmcli dev reapply dummy0 >/dev/null; sleep 1; r after-reapply
ip route del 203.0.113.0/24; ip route flush table 100; ip route flush dev dummy0 proto static
