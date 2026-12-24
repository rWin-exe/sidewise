#!/bin/sh
# Installs the package of Sidewise that is meant for this system, starts the program and
# removes it again. This changes the system, so it is only for containers and virtual
# machines.
#
#   packaging/try.sh FOLDER WITH ALL PACKAGES, FOLDER FOR PICTURES
set -eu
packages=$(cd "$1" && pwd)
pictures=$2

# After the package come Git, a screen that nobody sees, and what draws without a
# graphics card.
if command -v apt-get; then
    apt-get update
    # Without anything that is only recommended, so that a missing library shows.
    apt-get install -y --no-install-recommends "$packages"/sidewise_*.deb
    apt-get install -y --no-install-recommends git xvfb libgl1-mesa-dri
    remove="apt-get remove -y"
elif command -v dnf; then
    dnf install -y -q "$packages"/sidewise-*.rpm
    dnf install -y -q git xorg-x11-server-Xvfb mesa-dri-drivers
    remove="dnf remove -y -q"
elif command -v pacman; then
    pacman -Sy --noconfirm
    pacman -U --noconfirm "$packages"/sidewise-*.pkg.tar.zst
    pacman -S --noconfirm --needed git xorg-server-xvfb
    remove="pacman -R --noconfirm"
elif command -v xbps-install; then
    # It only installs from collections of packages, but any folder can become one.
    xbps-rindex -a "$packages"/sidewise-*.xbps
    xbps-install -Sy -R "$packages" sidewise
    xbps-install -y xorg-server-xvfb
    command -v git || xbps-install -y git
    remove="xbps-remove -y"
elif command -v eopkg; then
    eopkg update-repo
    eopkg install -y "$packages"/sidewise-*.eopkg
    eopkg install -y git xorg-server-xvfb
    remove="eopkg remove -y"
elif command -v apk; then
    apk add --allow-untrusted "$packages"/sidewise-*.apk
    apk add git xvfb
    remove="apk del"
elif command -v pkg; then
    pkg install -y "$packages"/sidewise-*.pkg
    pkg install -y git-lite xorg-vfbserver
    remove="pkg delete -y"
fi

Xvfb :9 -screen 0 1400x900x24 &
screen=$!
trap 'kill $screen' EXIT
until [ -S /tmp/.X11-unix/X9 ]; do sleep 1; done
export LIBGL_ALWAYS_SOFTWARE=1
DISPLAY=:9 "$(dirname "$0")/check.sh" sidewise "$pictures"

# Most desktops use Wayland today, where the window takes another way.
if command -v apt-get; then
    apt-get install -y --no-install-recommends weston
    export XDG_RUNTIME_DIR=/tmp
    weston --backend=headless-backend.so --socket=wayland-9 --idle-time=0 &
    desktop=$!
    until [ -S /tmp/wayland-9 ]; do sleep 1; done
    WAYLAND_DISPLAY=wayland-9 "$(dirname "$0")/check.sh" sidewise "$pictures/wayland"
    kill $desktop
fi

$remove sidewise
for place in /opt /usr/bin /usr/local/lib /usr/local/bin; do
    if [ -e $place/sidewise ]; then
        echo "$place/sidewise is still there"
        exit 1
    fi
done
