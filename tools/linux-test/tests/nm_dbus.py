#!/usr/bin/env python3
"""NM D-Bus 시험 도우미(root, 시험 전용): 프로필 uuid 의 ipv4.route-data 에 라우트를 넣거나 빼고 Update2(TO_DISK) + Reapply.
사용: nm_dbus.py <uuid> add|del <dest> <prefix> <nexthop> <metric>   |   nm_dbus.py <uuid> show"""
import sys, dbus
bus = dbus.SystemBus()
NM = "org.freedesktop.NetworkManager"
settings = dbus.Interface(bus.get_object(NM, "/org/freedesktop/NetworkManager/Settings"), NM + ".Settings")
uuid = sys.argv[1]
path = settings.GetConnectionByUuid(uuid)
conn = dbus.Interface(bus.get_object(NM, path), NM + ".Settings.Connection")
cur = conn.GetSettings()
ip4 = dict(cur["ipv4"])
rd = list(ip4.get("route-data", []))
print("현재 route-data:", [(str(r["dest"]), int(r["prefix"]), str(r.get("next-hop", "")), int(r.get("metric", -1))) for r in rd])
if sys.argv[2] == "show":
    sys.exit(0)
op, dest, prefix, nh, metric = sys.argv[2], sys.argv[3], int(sys.argv[4]), sys.argv[5], int(sys.argv[6])
entry = dbus.Dictionary({"dest": dbus.String(dest), "prefix": dbus.UInt32(prefix), "next-hop": dbus.String(nh), "metric": dbus.UInt32(metric)}, signature="sv")
if op == "add":
    rd.append(entry)
else:
    rd = [r for r in rd if not (str(r["dest"]) == dest and int(r["prefix"]) == prefix and str(r.get("next-hop", "")) == nh and int(r.get("metric", -1)) == metric)]
ip4["route-data"] = dbus.Array(rd, signature="a{sv}")
ip4.pop("routes", None)  # 옛 형식은 route-data 와 함께 보내지 않는다
new = {k: dict(v) for k, v in cur.items()}
new["ipv4"] = ip4
TO_DISK = 1
res = conn.Update2(new, dbus.UInt32(TO_DISK), dbus.Dictionary({}, signature="sv"))
print("Update2 ok:", dict(res))
# 활성 장치에 Reapply
nm = dbus.Interface(bus.get_object(NM, "/org/freedesktop/NetworkManager"), NM)
dev = nm.GetDeviceByIpIface("dummy0")
d = dbus.Interface(bus.get_object(NM, dev), NM + ".Device")
d.Reapply({}, dbus.UInt64(0), dbus.UInt32(0))
print("Reapply ok")
