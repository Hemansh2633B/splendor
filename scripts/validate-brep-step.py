#!/usr/bin/env python3
"""Independent test-only OCCT reader. Not a Splendor runtime/backend.

Install cadquery-ocp-novtk==8.0.1.1.0 into an isolated Python environment.
Linux needs system libGL.so.1 even for this non-rendering binding.
Usage: python scripts/validate-brep-step.py artifacts/brep/enclosure.step
"""
import json
import sys
from OCP.STEPControl import STEPControl_Reader
from OCP.IFSelect import IFSelect_RetDone
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.GProp import GProp_GProps
from OCP.BRepGProp import BRepGProp
from OCP.TopExp import TopExp_Explorer
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX
from OCP.Bnd import Bnd_Box
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.TopoDS import TopoDS

reader = STEPControl_Reader()
assert reader.ReadFile(sys.argv[1]) == IFSelect_RetDone, 'STEP read failure'
assert reader.TransferRoots() == 1, 'expected one transferred root'
shape = reader.OneShape()
assert not shape.IsNull(), 'no recovered shape'
assert BRepCheck_Analyzer(shape).IsValid(), 'OCCT geometric/topological check failure'
props = GProp_GProps()
BRepGProp.VolumeProperties_s(shape, props)
assert abs(props.Mass() - 47568.0) < 0.001, 'volume differs from enclosure expectation'
box = Bnd_Box()
BRepBndLib.Add_s(shape, box)
lo, hi = box.CornerMin().Coord(), box.CornerMax().Coord()
assert all(abs(a - b) < 1e-5 for a, b in zip(lo, (-50, -35, -15))), lo
assert all(abs(a - b) < 1e-5 for a, b in zip(hi, (50, 35, 15))), hi
solids = 0
explorer = TopExp_Explorer(shape, TopAbs_SOLID)
while explorer.More():
    solids += 1
    explorer.Next()
assert solids == 1
surfaces = []
explorer = TopExp_Explorer(shape, TopAbs_FACE)
while explorer.More():
    face = TopoDS.Face(explorer.Current())
    surfaces.append(str(BRepAdaptor_Surface(face).GetType()))
    explorer.Next()
assert len(surfaces) == 11, 'this planar fixture should retain 11 faces'
assert all(t.endswith('GeomAbs_Plane') for t in surfaces), surfaces
def unique_subshapes(kind):
    # IsSame ignores orientation; shared edge uses count only once.
    unique = []
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        current = explorer.Current()
        if not any(current.IsSame(prior) for prior in unique):
            unique.append(current)
        explorer.Next()
    return len(unique)

print(json.dumps({'reader': 'OpenCascade 8.0.1.1.0 Python binding, independent of Truck',
                  'valid': True, 'solids': solids, 'faces': len(surfaces),
                  'unique_edges': unique_subshapes(TopAbs_EDGE), 'unique_vertices': unique_subshapes(TopAbs_VERTEX),
                  'step_read_status': 'IFSelect_RetDone', 'transferred_roots': 1,
                  'truck_comparison': 'Truck structural PASS, geometric INCONCLUSIVE; OCCT validity PASS does not prove lineage or persistent naming',
                  'surface_types': sorted(set(surfaces)), 'volume_mm3': props.Mass(),
                  'bounds_min_mm': lo, 'bounds_max_mm': hi,
                  'volume_tolerance_mm3': 0.001, 'bounds_tolerance_mm': 1e-5}, indent=2))
