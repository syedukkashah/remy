"""Prints the licenses of all packages in remy, which have to come with its programs."""

import json
import subprocess
import sys
from pathlib import Path

command = "cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc"
metadata = json.loads(subprocess.run(command.split(), check=True, capture_output=True).stdout)
sys.stdout.reconfigure(encoding="utf-8")
for package in metadata["packages"]:
    if package["id"] in metadata["workspace_members"]:
        continue
    print("=" * 80)
    print(package["name"], package["version"], "-", package["license"] or "see below")
    print(package["repository"] or "")
    for file in sorted(Path(package["manifest_path"]).parent.iterdir()):
        if file.is_file() and file.name.upper().startswith(("LICEN", "COPYING", "NOTICE")):
            print(f"\n--- {file.name}\n")
            print(file.read_text(encoding="utf-8", errors="replace").strip())
    print()
