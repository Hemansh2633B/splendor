#!/usr/bin/env python3
"""Audit local vendor snapshot completeness against Git and Cargo checksums."""
import hashlib
import json
from pathlib import Path
import subprocess

tracked = set(subprocess.check_output(['git', 'ls-files'], text=True).splitlines())
errors = []
packages = 0
for directory in sorted(Path('vendor').iterdir()):
    if not directory.is_dir():
        continue
    packages += 1
    checksum = directory / '.cargo-checksum.json'
    if str(checksum) not in tracked or not checksum.is_file():
        errors.append(f'{checksum}: missing or untracked checksum')
        continue
    for relative, expected in json.loads(checksum.read_text())['files'].items():
        source = directory / relative
        if str(source) not in tracked or not source.is_file():
            errors.append(f'{source}: missing or untracked source')
        elif hashlib.sha256(source.read_bytes()).hexdigest() != expected:
            errors.append(f'{source}: checksum mismatch')
if errors:
    raise SystemExit('\n'.join(errors))
print(f'PASS: {packages} vendor packages have tracked checksums and matching tracked sources')
