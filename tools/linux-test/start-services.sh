#!/bin/bash
# 컨테이너 안에서 systemd 없이 system dbus, polkitd, NetworkManager 를 띄운다 (멱등). 모두 컨테이너 네트워크 네임스페이스 안에서만 동작한다.
# 사용: start-services.sh [dbus] [nm] [polkit] [xvfb]   (인자 없으면 dbus nm polkit xvfb 모두)
set -u
want="${*:-dbus nm polkit xvfb}"
mkdir -p /etc/NetworkManager/conf.d
# 컨테이너 시험용 NM 설정: 기본 설정은 wifi/gsm/cdma 외 모든 장치를 unmanaged 로 두므로(10-globally-managed-devices.conf) 덮어쓴다.
# eth0 와 lo 는 NM 이 건드리지 않게 하고(컨테이너 자신의 연결), 시험용 dummy 장치만 관리한다. DNS·자동 기본 연결은 끈다.
cat >/etc/NetworkManager/conf.d/90-routeworker-test.conf <<CONF
[main]
dns=none
no-auto-default=*
[keyfile]
unmanaged-devices=interface-name:eth0;interface-name:lo
CONF
mkdir -p /run/dbus /run/NetworkManager /run/polkit-1 /var/lib/NetworkManager
if [[ " $want " == *" dbus "* ]] && ! pgrep -x dbus-daemon >/dev/null; then
    rm -f /run/dbus/pid
    dbus-daemon --system --fork
    sleep 0.5
fi
if [[ " $want " == *" polkit "* ]] && ! pgrep -x polkitd >/dev/null; then
    # polkitd 는 /usr/lib/polkit-1/polkitd (Ubuntu 24.04). 로그는 /var/log/polkitd.log
    nohup /usr/lib/polkit-1/polkitd --no-debug >/var/log/polkitd.log 2>&1 &
    sleep 1
fi
if [[ " $want " == *" nm "* ]] && ! pgrep -x NetworkManager >/dev/null; then
    # --no-daemon + 백그라운드: 로그를 파일로. systemd/udev 없이 동작하는지 보는 것이 목적.
    nohup NetworkManager --no-daemon --debug --log-level=DEBUG --log-domains=PLATFORM,DEVICE,IP4,IP6,CORE,SETTINGS,DHCP >/var/log/NetworkManager.log 2>&1 &
    for i in $(seq 1 20); do nmcli -t general status >/dev/null 2>&1 && break; sleep 0.5; done
fi
if [[ " $want " == *" xvfb "* ]] && ! pgrep -x Xvfb >/dev/null; then
    nohup Xvfb :99 -screen 0 1280x800x24 >/var/log/xvfb.log 2>&1 &
    sleep 1
fi
pgrep -a 'dbus-daemon|polkitd|NetworkManager|Xvfb' || true
