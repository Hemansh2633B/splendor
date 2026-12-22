#!/usr/bin/env python3
"""Package actually generated Supra artifacts; test tooling, not a runtime backend."""
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import sqlite3
import tarfile
import tempfile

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
    members = [(backup, 'workspace/splendor.sqlite')]
    for directory in ['blobs', 'bundles', 'exports', 'renders']:
        members += [(p, 'workspace/' + str(p.relative_to(root)))
                    for p in (root / directory).rglob('*') if p.is_file()]
    members += [(p, 'deliverables/' + p.name) for p in source.glob('*')
                if p.is_file() and p.suffix in ['.json', '.png', '.glb', '.stl', '.obj', '.step', '.iges', '.3mf', '.fbx', '.usda']]
    members += [(Path('crates/splendor-operations/examples') / name, 'recipes/' + name)
                for name in ['supra_mk4.rs', 'supra_feature_exercise.rs']]
    # Solid xz: the database repeats the scene document in every version, and the
    # deliverables repeat workspace exports. Sorting by type and size puts identical files
    # side by side, within the compressor's window.
    members.sort(key=lambda member: (member[0].suffix, member[0].stat().st_size, member[1]))
    with tarfile.open(out / 'supra-mk4-project.tar.xz', 'w:xz', preset=9) as archive:
        for p, name in members:
            archive.add(p, name)
        readme = ('Deep-blue Supra Mk4 study, not Toyota CAD.\n'
                  'deliverables/: eight mesh exchange formats, reports, screenshots and separate native B-Rep mount.\n'
                  'workspace/: consistent SQLite backup plus immutable blobs and artifact files.\n'
                  'From this extracted directory: SPLENDOR_DATA_DIR="$PWD/workspace" splendor-server\n'
                  'Select supra_mk4 in the viewer. See repository docs/SUPRA_MK4.md for limitations and reproduction.\n').encode()
        info = tarfile.TarInfo('README.txt')
        info.size = len(readme)
        archive.addfile(info, io.BytesIO(readme))
manifest = []
for p in sorted(out.iterdir()):
    if p.is_file() and p.name != 'SHA256SUMS.json':
        manifest.append({'file': p.name, 'bytes': p.stat().st_size,
                         'sha256': hashlib.sha256(p.read_bytes()).hexdigest()})
(out / 'SHA256SUMS.json').write_text(json.dumps(manifest, indent=2) + '\n')
print(json.dumps(manifest, indent=2))
