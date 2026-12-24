#!/usr/bin/env python3
"""Prints the text for the page of a release, made of README.md and CHANGELOG.md.

    packaging/release-notes.py FOLDER WITH THE FILES

In the README, "…" stands for the version in the names of the files. Here they get their
real names and lead to the files. A name that doesn't fit exactly one of them is a mistake.
"""
import re
import sys
from pathlib import Path

HOME = "https://github.com/rWin-exe/sidewise"
FILES = [file.name for file in Path(sys.argv[1]).iterdir()]
VERSION = re.search(r'^version = "(.+)"', Path("Cargo.toml").read_text("utf-8"), re.M)[1]


def section(file, title):
    """What stands below a title, up to the next one."""
    found = re.search(rf"^## {re.escape(title)}\b.*?\n(.+?)(?=^## |\Z)", Path(file).read_text("utf-8"), re.M | re.S)
    if not found:
        sys.exit(f"{file} says nothing about {title}.")
    # The page keeps every line break, so lines that belong together become one.
    return re.sub(r"(?<=\S)\n *(?![\s|#]|- |\d+\. )", " ", found[1].strip())


def real(name):
    fits = [file for file in FILES if re.fullmatch(".+".join(map(re.escape, name[0].split("…"))), file)]
    if len(fits) != 1:
        sys.exit(f"{name[0]} in README.md fits {len(fits)} files.")
    return fits[0]


install = re.sub(r"[\w-]+…[\w.-]+", real, section("README.md", "Install"))
install = re.sub(r"\| `(\S+)` \|", rf"| [`\1`]({HOME}/releases/download/v{VERSION}/\1) |", install)
# The first sentence leads to this very page.
install = install.split("\n\n", 1)[1]
limits = section("README.md", "Known limits")
# Above it are only pictures.
about = next(part for part in Path("README.md").read_text("utf-8").split("\n\n") if part[0].isalpha()).replace("\n", " ")
print(
    f"{about}\n\n{install}\n\nThe README tells how to [use it with Git]({HOME}#use-it-with-git).\n\n"
    f"## New in {VERSION}\n\n{section('CHANGELOG.md', VERSION)}\n\n## Known limits\n\n{limits}".replace("](#", f"]({HOME}#")
)
