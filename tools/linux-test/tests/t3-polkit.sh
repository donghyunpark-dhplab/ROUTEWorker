#!/bin/bash
# 시험 3: polkit 정책 + pkexec. 전제: start-services.sh polkit 실행됨.
set -u
H=/usr/lib/routeworker/routeworker-helper
mkdir -p /usr/lib/routeworker /usr/share/polkit-1/actions
install -m 0755 /src/tools/linux-test/fixtures/routeworker-helper $H
install -m 0644 /src/tools/linux-test/fixtures/com.dhplab.routeworker.policy /usr/share/polkit-1/actions/
id tester >/dev/null && id rwadmin >/dev/null 2>&1 || true
echo "== pkaction"; pkaction --verbose --action-id com.dhplab.routeworker.modify-routes
echo "== root -> pkexec"; echo '{"cmd":"x"}' | pkexec $H; echo "rc=$?"
echo "== tester(일반 사용자, 인증 에이전트 없음) -> pkexec: 거부되어야 함"; su tester -c "echo '{\"cmd\":\"x\"}' | pkexec $H"; echo "rc=$?"
echo "== tester -> pkcheck"; su tester -c 'pkcheck --action-id com.dhplab.routeworker.modify-routes --process $$'; echo "rc=$?"
echo "== (인증 성공 흉내) 규칙 한 줄로 tester 에게 YES: 도우미가 root 로, PKEXEC_UID=tester 로 실행되어야 함"
install -m 0644 /src/tools/linux-test/fixtures/99-routeworker-test-allow.rules /etc/polkit-1/rules.d/; sleep 1
su tester -c "echo '{\"cmd\":\"x\"}' | pkexec $H"; echo "rc=$?"
rm -f /etc/polkit-1/rules.d/99-routeworker-test-allow.rules; sleep 1
echo "== 규칙 제거 후: 다시 거부"; su tester -c "echo x | pkexec $H"; echo "rc=$?"
echo "== NM 자신의 polkit: tester 의 프로필 수정·reapply 는 거부"
su tester -c 'nmcli con modify rw-test ipv4.dns 1.1.1.1; echo rc=$?'; su tester -c 'nmcli dev reapply dummy0; echo rc=$?'
