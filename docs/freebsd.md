# Sidewise on FreeBSD

Sidewise runs on FreeBSD 14 and later, on Intel and AMD processors, with X11 and with
Wayland. It does the same as on the other systems, also
[with Git](../README.md#use-it-with-git).

## Installing

Take the files from the [latest release](https://github.com/rWin-exe/sidewise/releases/latest).

- **As `root`**, `pkg install ./sidewise-…-freebsd-x64.pkg` installs it for everybody,
  together with the libraries it needs. `pkg add` would leave them out.
- **Without `root`**, make `Sidewise-Setup-…-freebsd-x64.run` executable and start it. It
  installs Sidewise for one person and expects the libraries to be there, as they are on
  a computer with a desktop.

## What is special

- Files are chosen in the dialog of the desktop. Many desktops have none on FreeBSD, so
  the package brings `zenity` along, which has one. After the other installer, a notice
  tells if it is missing.
- When you save a file, its access lists, extended attributes and flags stay, on ZFS and
  on UFS.
- Deleted files go to the trash of the desktop, `~/.local/share/Trash`.
- The options are in `~/.config/sidewise`.

## Building

To [build Sidewise](../CONTRIBUTING.md) on FreeBSD, `pkg install rust` is enough. On Linux,
the tools that [`packages.yml`](../.github/workflows/packages.yml) installs build it for
FreeBSD:

    cargo zigbuild --release --target x86_64-unknown-freebsd
