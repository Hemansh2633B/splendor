#!/usr/bin/env python3
"""Test-only readers for the generated 3MF package and USDA stage (usd-core)."""
import json
from pathlib import Path
import sys
import zipfile
import xml.etree.ElementTree as ET
from pxr import Usd, UsdGeom
root = Path(sys.argv[1] if len(sys.argv) > 1 else 'artifacts/supra')
report = json.loads((root / 'build-report.json').read_text())
expected_parts, expected_triangles = report['visible_parts'], report['triangle_count']
ns = {'m': 'http://schemas.microsoft.com/3dmanufacturing/core/2015/02'}
with zipfile.ZipFile(root / 'model.3mf') as z:
    assert z.testzip() is None
    model = ET.fromstring(z.read('3D/3dmodel.model'))
    assert model.attrib['unit'] == 'millimeter'
    objects = model.findall('m:resources/m:object', ns)
    triangles = model.findall('.//m:triangle', ns)
    assert len(objects) == expected_parts
    assert len(triangles) == expected_triangles
    for obj in objects:
        vertices = obj.findall('m:mesh/m:vertices/m:vertex', ns)
        for t in obj.findall('m:mesh/m:triangles/m:triangle', ns):
            assert all(0 <= int(t.attrib[k]) < len(vertices) for k in ('v1', 'v2', 'v3'))
stage = Usd.Stage.Open(str(root / 'model.usda'))
assert stage
assert UsdGeom.GetStageUpAxis(stage) == 'Z'
assert abs(UsdGeom.GetStageMetersPerUnit(stage) - 0.001) < 1e-12
meshes = [UsdGeom.Mesh(p) for p in stage.Traverse() if p.IsA(UsdGeom.Mesh)]
assert len(meshes) == expected_parts
count = 0
for mesh in meshes:
    counts = mesh.GetFaceVertexCountsAttr().Get()
    indices = mesh.GetFaceVertexIndicesAttr().Get()
    points = mesh.GetPointsAttr().Get()
    assert all(n == 3 for n in counts)
    assert len(indices) == len(counts) * 3
    assert all(0 <= i < len(points) for i in indices)
    count += len(counts)
assert count == expected_triangles
result = {'3mf': {'reader': 'Python ZIP CRC + XML structure/index checks; not slicer certification',
                  'parts': len(objects), 'triangles': len(triangles)},
          'usda': {'reader': 'Pixar USD Python usd-core', 'parts': len(meshes), 'triangles': count,
                   'up_axis': 'Z', 'meters_per_unit': 0.001}}
(root / 'independent-package-readers.json').write_text(json.dumps(result, indent=2) + '\n')
print(json.dumps(result, indent=2))
