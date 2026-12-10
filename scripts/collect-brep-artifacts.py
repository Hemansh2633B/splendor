#!/usr/bin/env python3
"""Collect generated B-Rep example files for local/CI acceptance."""
import json
import os
from pathlib import Path
import shutil
root = Path(os.environ.get('SPLENDOR_DATA_DIR', '.splendor-data/brep-enclosure'))
out = Path('artifacts/brep')
report = json.loads((out / 'build-report.json').read_text())
for key, name in [('native_step', 'enclosure.step'), ('glb', 'enclosure.glb')]:
    shutil.copy2(root / report[key]['relative_path'], out / name)
