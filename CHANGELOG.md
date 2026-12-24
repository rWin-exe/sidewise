# Changes

## 0.4.0 – 24 December 2026

- **FreeBSD** is the fourth system, from version 14 on: as a package, with an installer
  and as a portable program.
- **Packages for more kinds of Linux:** Arch Linux and Manjaro, Void Linux, Solus and
  Alpine Linux.
- When the desktop has no dialog for choosing files, the notice names the one program
  that always helps.

## 0.3.0 – 24 December 2026

The first version with installers for Windows, macOS and Linux.

### Merging

- Pressing “Merge” again no longer undoes the merge.
- Reading the files again no longer replaces the result of a Git merge.
- “Accept the result” asks first while changes or conflicts are missing.
- With three files, “new” and “missing” are the right way round.

### Folders

- Folders and files that can't be read are shown as unknown, with the reason, and are
  never touched. Before, making both sides equal could move their counterparts to the
  trash.
- Copying goes on after an error and lists what didn't work.

### Files and settings

- A saved file keeps its access lists and attributes.
- Several open windows no longer reset each other's settings.
- Reports of large texts wait until the comparison is done.

### The window

- Menus, boxes and notices are clearer, and everything has a name for screen readers.
- Arabic and Hebrew are shown the way they are read, with marks and the cursor at the
  right letters.
- Invisible signs that put text into another order have no effect, so code looks like
  what it is. A missing accent is marked.
- On Windows it is drawn with DirectX 12, so it also opens on computers without a
  graphics card. Unsaved changes survive when the graphics card stops.

Settings and saved comparisons of 0.2.0 keep working.
