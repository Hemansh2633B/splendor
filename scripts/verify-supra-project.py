#!/usr/bin/env python3
"""Verify checked-in deliverable hashes and reopen the portable project in Rust."""
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tarfile
import tempfile

assets = Path('docs/assets/supra-mk4')
for item in json.loads((assets / 'SHA256SUMS.json').read_text()):
    data = (assets / item['file']).read_bytes()
    assert len(data) == item['bytes']
    assert hashlib.sha256(data).hexdigest() == item['sha256'], item['file']
binary = str(Path(os.environ.get('SPLENDOR_CLI', 'target/debug/splendor-cli')).resolve())
with tempfile.TemporaryDirectory() as tmp:
    destination = Path(tmp)
    with tarfile.open(assets / 'supra-mk4-project.tar.xz', 'r:xz') as archive:
        for member in archive.getmembers():
            assert member.isfile(), member.name
            assert (destination / member.name).resolve().is_relative_to(destination.resolve()), member.name
        options = {'filter': 'data'} if hasattr(tarfile, 'data_filter') else {}
        archive.extractall(destination, **options)
    with sqlite3.connect(destination / 'workspace/splendor.sqlite') as db:
        assert db.execute('pragma integrity_check').fetchone()[0] == 'ok'
    env = dict(os.environ, SPLENDOR_DATA_DIR=str(destination / 'workspace'))
    def call(tool, args):
        response = json.loads(subprocess.check_output([binary, 'call', tool, json.dumps(args)], env=env))
        assert 'error' not in response or response['error'] is None, response
        return response['data']
    scene = call('scene.inspect', {'scene_id': 'supra_mk4'})
    assert sum(e['visible'] for e in scene['entities'].values()) == 136
    assert len(scene['entities']) == 141
    report = json.loads((destination / 'deliverables/feature-exercise.json').read_text())
    reference = report['resolve_after_boolean']['original']
    result = call('geometry.brep.topology.resolve', {'scene_id': 'supra_engineering',
                                                   'entity_id': 'mount', 'reference': reference})
    assert result['outcome'] == 'unknown' and result['current'] is None
print('PASS: SHA-256, xz stream, SQLite integrity, 136-part model reopen, persisted reference uncertainty')
