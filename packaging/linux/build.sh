#!/usr/bin/env bash
# Packs the finished program for Linux: a package for Debian, Ubuntu and their
# relatives, and an AppImage that runs everywhere else without being installed.
#
#   packaging/linux/build.sh PROGRAM THIRD-PARTY.txt APPIMAGE-RUNTIME FOLDER
set -euo pipefail
program=$(realpath "$1") notices=$(realpath "$2") runtime=$(realpath "$3")
mkdir -p "$4"
out=$(realpath "$4")
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
author='rWin-exe <rWin-exe@users.noreply.github.com>'
page=https://github.com/rWin-exe/sidewise
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
umask 022

# What both of them hold.
fill() {
    install -Dm755 "$program" "$1/usr/bin/sidewise"
    install -Dm644 packaging/linux/sidewise.desktop -t "$1/usr/share/applications"
    install -Dm644 packaging/linux/sidewise.xml -t "$1/usr/share/mime/packages"
    install -Dm644 packaging/linux/io.github.rwin_exe.sidewise.metainfo.xml -t "$1/usr/share/metainfo"
    install -Dm644 packaging/icon.svg "$1/usr/share/icons/hicolor/scalable/apps/sidewise.svg"
    install -Dm644 packaging/icon.png "$1/usr/share/icons/hicolor/256x256/apps/sidewise.png"
    install -Dm644 LICENSE "$1/usr/share/doc/sidewise/copyright"
    install -Dm644 "$notices" "$1/usr/share/doc/sidewise/THIRD-PARTY.txt"
}

# The Debian package. Most libraries are only loaded once the window opens, so no
# tool can find them in the program: they have to be named here.
deb=$work/deb
fill "$deb"
gzip -9n "$deb/usr/share/doc/sidewise/THIRD-PARTY.txt"
gzip -9n > "$deb/usr/share/doc/sidewise/changelog.gz" <<END
sidewise ($version) stable; urgency=medium

  * What is new: $page/releases

 -- $author  $(date -R)
END
# "man sidewise" shows what "sidewise --help" does.
mkdir -p "$deb/usr/share/man/man1"
{
    printf '.TH SIDEWISE 1 "" "Sidewise %s"\n.SH NAME\n' "$version"
    printf 'sidewise \\- compare and merge files and folders side by side\n.SH DESCRIPTION\n.nf\n'
    "$program" --help | sed 's/\\/\\e/g; s/-/\\-/g; s/^\([.'"'"']\)/\\\&\1/'
} | gzip -9n > "$deb/usr/share/man/man1/sidewise.1.gz"
glibc=$(objdump -T "$program" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)
needs="libc6 (>= ${glibc#GLIBC_}), libgcc-s1, libdbus-1-3, libegl1, libfontconfig1, libgl1"
needs+=", libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libx11-xcb1"
needs+=", libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0"
mkdir "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<END
Package: sidewise
Version: $version
Architecture: amd64
Section: utils
Priority: optional
Maintainer: $author
Homepage: $page
Installed-Size: $(du -sk --exclude=DEBIAN "$deb" | cut -f1)
Depends: $needs
Recommends: libglib2.0-bin, xdg-desktop-portal | zenity, xdg-utils
Description: compare and merge files and folders side by side
 Sidewise shows what changed between two files or folders and copies changes
 across. It joins two edited versions of the same file and works as a merge
 tool for Git. Everything stays on this computer.
END
dpkg-deb --root-owner-group -Zxz --build "$deb" "$out/sidewise_${version}_amd64.deb"

# The AppImage: a file system with the same content behind a small starter.
app=$work/app
fill "$app"
ln -s usr/bin/sidewise "$app/AppRun"
ln -s usr/share/applications/sidewise.desktop "$app/sidewise.desktop"
ln -s usr/share/icons/hicolor/256x256/apps/sidewise.png "$app/sidewise.png"
ln -s sidewise.png "$app/.DirIcon"
mksquashfs "$app" "$work/files" -root-owned -noappend -no-progress -comp zstd -Xcompression-level 19 > /dev/null
image=$out/Sidewise-$version-x86_64.AppImage
cat "$runtime" "$work/files" > "$image"
chmod 755 "$image"
ls -l "$out"
