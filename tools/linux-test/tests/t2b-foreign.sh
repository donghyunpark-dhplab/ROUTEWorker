#!/bin/bash
# NM 이 "외부" 라우트(ip route add, RouteWorker 의 netlink 추가를 흉내)를 지우는지. dummy0 + 프로필 rw-test 가 활성인 상태에서 시작.
r() { echo "  [$1]"; ip route show dev dummy0 | grep -v kernel | sed 's/^/    v4 /'; ip -6 route show dev dummy0 | grep -vE '^fe80|proto kernel' | sed 's/^/    v6 /'; }
add_foreign() {
  ip route add 198.51.100.0/24 via 10.99.0.254 dev dummy0 proto static metric 50
  ip route add 198.51.100.64/26 via 10.99.0.253 dev dummy0 proto boot metric 60
  ip route add 198.51.100.128/26 via 10.99.0.252 dev dummy0 metric 70
  ip -6 route add 2001:db8:1::/48 via fd99::fe dev dummy0 proto static metric 50
  ip -6 route add 2001:db8:2::/48 via fd99::fd dev dummy0 proto boot metric 60
}
clear_all() { ip route flush dev dummy0 proto static 2>/dev/null; ip route flush dev dummy0 proto boot 2>/dev/null; ip route del 198.51.100.128/26 2>/dev/null; ip -6 route flush dev dummy0 proto static 2>/dev/null; ip -6 route flush dev dummy0 proto boot 2>/dev/null; }
echo "== A. 추가 직후"; clear_all; add_foreign; r after-add
echo "== B. nmcli dev reapply (프로필 변경 없음)"; nmcli dev reapply dummy0 >/dev/null; sleep 1; r after-reapply-nochange
echo "== C. 프로필에 다른 라우트를 넣고 reapply"; nmcli con modify rw-test +ipv4.routes "203.0.113.0/24 10.99.0.254 80"; nmcli dev reapply dummy0 >/dev/null; sleep 1; r after-reapply-withchange
nmcli con modify rw-test -ipv4.routes "203.0.113.0/24 10.99.0.254 80"; nmcli dev reapply dummy0 >/dev/null; sleep 1
echo "== D. 같은 키(대상+메트릭)를 프로필과 외부가 같이 가질 때: 프로필에 198.51.100.0/24 via .254 metric 50 추가 + reapply"
nmcli con modify rw-test +ipv4.routes "198.51.100.0/24 10.99.0.254 50"; nmcli dev reapply dummy0 >/dev/null; sleep 1; r after-same-key
nmcli con modify rw-test -ipv4.routes "198.51.100.0/24 10.99.0.254 50"; nmcli dev reapply dummy0 >/dev/null; sleep 1; r after-profile-remove-same-key
echo "== E. 재활성화 (con down / up)"; clear_all; add_foreign; nmcli con down rw-test >/dev/null; sleep 1; r after-con-down; nmcli con up rw-test >/dev/null; sleep 1; r after-con-up
echo "== F. 재활성화 (con up 만, 이미 활성)"; clear_all; add_foreign; nmcli con up rw-test >/dev/null; sleep 1; r after-con-up-active
echo "== G. 링크 down/up"; clear_all; add_foreign; ip link set dummy0 down; sleep 1; r link-down; ip link set dummy0 up; sleep 2; r link-up
echo "== H. dev disconnect / connect"; clear_all; add_foreign; nmcli dev disconnect dummy0 >/dev/null; sleep 1; r after-disconnect; nmcli con up rw-test >/dev/null; sleep 1; r after-reconnect
echo "== I. 스스로 (90초 대기: 주기적 점검·IPv6 RA/ 타이머)"; clear_all; add_foreign; sleep 90; r after-90s
clear_all
