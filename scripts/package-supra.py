#!/usr/bin/env python3
"""Package actually generated Supra artifacts; test tooling, not a runtime backend."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import tempfile
import zipfile

root = Path(os.environ.get('SPLENDOR_DATA_DIR', '.splendor-data/supra')).resolve()
source = Path('artifacts/supra')
out = Path('docs/assets/supra-mk4')
out.mkdir(parents=True, exist_ok=True)
for name in ['model.glb', 'front-three-quarter.png', 'rear-three-quarter.png', 'side.png',
             'build-report.json', 'feature-exercise.json', 'independent-mesh-readers.json',
             'independent-package-readers.json', 'independent-brep-mount.json']:
    shutil.copy2(source / name, out / name)
with tempfile.TemporaryDirectory() as temp:
    backup = Path(temp) / 'splendor.sqlite'
    with sqlite3.connect(root / 'splendor.sqlite') as original:
        with sqlite3.connect(backup) as destination:
            original.backup(destination)
            assert destination.execute('pragma integrity_check').fetchone()[0] == 'ok'
    with zipfile.ZipFile(out / 'supra-mk4-project.zip', 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        z.write(backup, 'workspace/splendor.sqlite')
        for directory in ['blobs', 'bundles', 'exports', 'renders']:
            for p in sorted((root / directory).rglob('*')):
                if p.is_file():
                    z.write(p, 'workspace/' + str(p.relative_to(root)))
        for p in sorted(source.glob('*')):
            if p.is_file() and p.suffix in ['.json', '.png', '.glb', '.stl', '.obj', '.step', '.iges', '.3mf', '.fbx', '.usda']:
                z.write(p, 'deliverables/' + p.name)
        for name in ['supra_mk4.rs', 'supra_feature_exercise.rs']:
            z.write(Path('crates/splendor-operations/examples') / name, 'recipes/' + name)
        z.writestr('README.txt', 'Stylized Supra Mk4 study, not Toyota CAD.\n'
                   'deliverables/: eight mesh exchange formats, reports, screenshots and separate native B-Rep mount.\n'
                   'workspace/: consistent SQLite backup plus immutable blobs and artifact files.\n'
                   'From this extracted directory: SPLENDOR_DATA_DIR="$PWD/workspace" splendor-server\n'
                   'Select supra_mk4 in the viewer. See repository docs/SUPRA_MK4.md for limitations and reproduction.\n')
manifest = []
for p in sorted(out.iterdir()):
    if p.is_file() and p.name != 'SHA256SUMS.json':
        manifest.append({'file': p.name, 'bytes': p.stat().st_size,
                         'sha256': hashlib.sha256(p.read_bytes()).hexdigest()})
(out / 'SHA256SUMS.json').write_text(json.dumps(manifest, indent=2) + '\n')
print(json.dumps(manifest, indent=2))
