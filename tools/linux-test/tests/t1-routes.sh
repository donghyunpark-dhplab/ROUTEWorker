#!/bin/bash
# 시험 1: 컨테이너 네트워크 네임스페이스 안에서만 라우트를 바꾼다 (IPv4/IPv6, dummy 장치, eth0 게이트웨이 대역).
set -x
ip link add dummy0 type dummy && ip link set dummy0 up
ip addr add 10.99.0.1/24 dev dummy0
ip -6 addr add fd99::1/64 dev dummy0 nodad
GW4=$(ip route show default | awk '{print $3}'); GW6=$(ip -6 route show default | awk '{print $3}')
echo "eth0 gw: $GW4 $GW6"
# dummy 위의 라우트
ip route add 198.51.100.0/24 via 10.99.0.254 dev dummy0 metric 50 proto static
ip route add 198.51.100.0/24 via 10.99.0.253 dev dummy0 metric 60 proto static   # 메트릭만 다른 같은 목적지
ip -6 route add 2001:db8:1::/48 via fd99::fe dev dummy0 metric 50 proto static
# eth0 게이트웨이 대역 안의 라우트
ip route add 203.0.113.0/24 via "$GW4" dev eth0 metric 70 proto static
ip -6 route add 2001:db8:2::/48 via "$GW6" dev eth0 metric 70 proto static
ip route show; ip -6 route show
ip route replace 198.51.100.0/24 via 10.99.0.250 dev dummy0 metric 50 proto static
ip route del 198.51.100.0/24 via 10.99.0.250 dev dummy0 metric 50
ip route del 198.51.100.0/24 metric 60
ip route del 203.0.113.0/24
ip -6 route del 2001:db8:1::/48; ip -6 route del 2001:db8:2::/48
# 오류 매핑(docs/LINUX.md 4절)
ip route add 203.0.113.0/24 dev eth0; ip route add 203.0.113.0/24 dev eth0   # EEXIST
ip route del 203.0.113.0/24; ip route del 203.0.113.0/24                     # ESRCH
ip route add 192.0.2.0/24 via 8.8.8.8 dev dummy0                             # ENETUNREACH
ip route show; ip -6 route show
ip link del dummy0
ip route show; ip -6 route show
