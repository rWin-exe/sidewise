#!/bin/bash
# FreeBSD in a virtual machine, because GitHub has no computers with it. The image is the
# one that the FreeBSD project offers for tests.
#
#   .github/freebsd.sh start 14        load the newest release of FreeBSD 14 and start it
#   .github/freebsd.sh put PATH...     copy files and folders to the same place over there
#   .github/freebsd.sh run COMMAND     run a command there, in the folder of the same name
#   .github/freebsd.sh try PROGRAM...  copy a program and run it there; Cargo does this with tests
#   .github/freebsd.sh get PATH...     bring files and folders back
set -euo pipefail

# The machine only listens to this computer and lets everybody in without a password.
there() {
    ssh -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
        -o LogLevel=ERROR -o ConnectTimeout=10 -p 2222 root@127.0.0.1 "$@"
}

start() {
    local from=https://download.freebsd.org/releases/CI-IMAGES release image
    release=$(curl -fsSL --retry 3 "$from/" | grep -o "$1\.[0-9]*-RELEASE" | sort -V | tail -n 1)
    image=FreeBSD-$release-amd64-BASIC-CI-ufs.raw
    cd "$(mktemp -d)"
    curl -fsSL --retry 3 --remote-name-all "$from/$release/amd64/Latest/{CHECKSUM.SHA256,$image.xz}"
    echo "$(sed -n "s/^SHA256 ($image.xz) = //p" CHECKSUM.SHA256)  $image.xz" | sha256sum -c
    xz -d -T0 "$image.xz"
    # The machine uses all of it by itself as soon as it starts.
    truncate -s 16G "$image"
    sudo chmod a+rw /dev/kvm
    qemu-system-x86_64 -machine q35 -accel kvm -cpu host -smp "$(nproc)" -m 6G -display none -daemonize \
        -serial file:console.log -device virtio-net-pci,netdev=net \
        -netdev user,id=net,hostfwd=tcp:127.0.0.1:2222-:22 \
        -drive "file=$image,format=raw,if=virtio,cache=unsafe"
    for _ in $(seq 60); do
        if there uname -a; then return; fi
        sleep 2
    done
    tail -n 40 console.log
    return 1
}

put() {
    tar -czf - --owner=0 --group=0 "$@" | there "mkdir -p '$PWD' && tar -C '$PWD' -xzf -"
}

run() {
    there "cd '$PWD' && $1"
}

case $1 in
    start) start "$2" ;;
    put) shift && put "$@" ;;
    run) run "$2" ;;
    try) shift && put "$(realpath --relative-to=. "$1")" && run "$*" ;;
    get) shift && run "tar -czf - $*" | tar -xzf - ;;
esac
