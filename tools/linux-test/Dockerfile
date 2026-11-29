# RouteWorker Linux 시험용 이미지 (docs/LINUX.md 7절). 시험 전용이며 배포 이미지가 아니다.
#
# 22.04 가 필요한 것은 .deb 설치 시험뿐이므로(깨끗한 ubuntu:22.04 컨테이너를 따로 쓴다), 빌드·NM·polkit 시험은
# 24.04 로 한다. 24.04 는 polkit 124(`polkitd` + `pkexec` 패키지), NetworkManager 1.46 이다.
FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/cache/cargo \
    CARGO_TARGET_DIR=/cache/target \
    PATH=/opt/rustup-bin:/cache/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

# 빌드 도구와 eframe(glow, x11, wayland) 의존성.
# winit 은 x11/xkbcommon/wayland 를 실행 중에 dlopen 하므로 -dev 는 꼭 필요하지 않지만, 기능을 바꿔도 빌드가 깨지지 않게 넣어 둔다.
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential pkg-config ca-certificates curl git \
        libx11-dev libxcursor-dev libxrandr-dev libxi-dev libxinerama-dev libxkbcommon-dev libxkbcommon-x11-dev \
        libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
        libwayland-dev libgl1-mesa-dev libegl1-mesa-dev libfontconfig1-dev libfreetype-dev \
    && rm -rf /var/lib/apt/lists/*

# 실행·시험 도구.
#  - iproute2: 시험 단언 전용(앱은 ip 를 부르지 않는다). iputils-ping, socat, jq 는 보조.
#  - dbus, network-manager, polkitd, pkexec: 시스템 버스와 NM, polkit (systemd 없이 직접 띄운다).
#  - libglib2.0-bin(gdbus), python3-dbus: D-Bus 호출 시험용. expect: pkttyagent 비밀번호 입력 자동화.
#  - xvfb, x11-utils(xdpyinfo), x11-apps(xwd), imagemagick, xdotool: 화면 띄우기와 스크린샷.
#  - libgl1-mesa-dri, libegl1: Xvfb 에서 glow 가 소프트웨어(llvmpipe)로 그리는 데 필요.
#  - fonts-noto-cjk, fontconfig: 한글 글꼴.
RUN apt-get update && apt-get install -y --no-install-recommends \
        iproute2 iputils-ping socat jq procps psmisc less nano sudo \
        dbus dbus-x11 network-manager polkitd pkexec libglib2.0-bin python3 python3-dbus expect \
        xvfb xauth x11-utils x11-apps x11-xserver-utils imagemagick xdotool \
        libgl1 libgl1-mesa-dri libegl1 libxkbcommon-x11-0 mesa-utils \
        fonts-noto-cjk fontconfig \
    && fc-cache -f \
    && rm -rf /var/lib/apt/lists/*

# Rust: rustup minimal 프로필, stable (edition 2024 는 1.85+ 필요). 툴체인은 이미지에, 크레이트 캐시와 target 은 볼륨(/cache)에 둔다.
RUN CARGO_HOME=/opt/cargo-install curl -fsSL https://sh.rustup.rs | CARGO_HOME=/opt/cargo-install sh -s -- -y --profile minimal --default-toolchain stable --no-modify-path \
        -c clippy \
    && mkdir -p /opt/rustup-bin && ln -s /opt/rustup/toolchains/*/bin/* /opt/rustup-bin/ \
    && rm -rf /opt/cargo-install \
    && rustc --version && cargo --version

# 일반 사용자(pkexec 거부·인증 시험용). 비밀번호는 시험 전용 고정값이다.
RUN useradd -m -s /bin/bash tester && echo 'tester:routeworker-test' | chpasswd

# 시험 스크립트(run.sh 가 /src/tools/linux-test 를 읽기 전용으로 보여 준다).
WORKDIR /src
CMD ["sleep", "infinity"]
