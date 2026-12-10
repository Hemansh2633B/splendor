//! Small immutable geometric feature DAG, not a general CAD history/naming solver.
use crate::{TruckBrepKernel, TRUCK_BACKEND, TRUCK_VERSION};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{sha256_hex, Transform3D};
use splendor_kernel::{
    BooleanOperation, GeometryError, GeometryHandle, GeometryKernel, PrimitiveSpec,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BrepFeature {
    /// Assert that a topology dependency still binds to the exact input resource.
    /// No geometric modification; no automatic semantic rebinding on rebuild.
    TopologyGuard {
        input: String,
        reference: crate::TopologyReference,
    },
    Primitive {
        spec: PrimitiveSpec,
    },
    Extrude {
        points_mm: Vec<[f64; 2]>,
        height_mm: f64,
    },
    Revolve {
        points_mm: Vec<[f64; 2]>,
    },
    Boolean {
        lhs: String,
        rhs: String,
        operation: BooleanOperation,
        tolerance_mm: f64,
    },
    Transform {
        input: String,
        transform: Transform3D,
    },
}
impl BrepFeature {
    fn parents(&self) -> Vec<&str> {
        match self {
            Self::Boolean { lhs, rhs, .. } => vec![lhs, rhs],
            Self::Transform { input, .. } | Self::TopologyGuard { input, .. } => vec![input],
            _ => vec![],
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrepFeaturePlan {
    pub features: BTreeMap<String, BrepFeature>,
    pub output: String,
}
/// Cache metadata is persistable without duplicating geometry payloads into scenes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrepFeatureCache {
    pub signature: String,
    pub resource_id: String,
    pub parent_feature_ids: Vec<String>,
    pub units: String,
    pub execution_status: String,
    pub backend: String,
    pub backend_version: String,
    pub error: Option<serde_json::Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrepFeatureHistory {
    pub schema_version: u32,
    pub plan: BrepFeaturePlan,
    pub cache: BTreeMap<String, BrepFeatureCache>,
}
pub struct BrepReconstruction {
    pub history: BrepFeatureHistory,
    pub geometry: BTreeMap<String, GeometryHandle>,
    pub rebuilt: Vec<String>,
    pub reused: Vec<String>,
}
impl BrepFeaturePlan {
    /// Build an independent candidate. On failure accepted history/geometry are untouched.
    /// Input order is BTreeMap order; dependencies are explicitly topologically sorted.
    /// Geometry-equivalent replay is intended, not byte-identical randomly assigned IDs.
    pub fn reconstruct(
        &self,
        accepted: Option<&BrepFeatureHistory>,
        stored: &BTreeMap<String, GeometryHandle>,
    ) -> Result<BrepReconstruction, GeometryError> {
        if self.features.is_empty()
            || self.features.len() > 128
            || !self.features.contains_key(&self.output)
        {
            return Err(GeometryError::InvalidParameter(
                "Feature graph requires 1..=128 nodes and a defined output".into(),
            ));
        }
        fn visit(
            id: &str,
            p: &BrepFeaturePlan,
            active: &mut BTreeSet<String>,
            done: &mut BTreeSet<String>,
            order: &mut Vec<String>,
        ) -> Result<(), GeometryError> {
            if done.contains(id) {
                return Ok(());
            }
            if !active.insert(id.into()) {
                return Err(GeometryError::InvalidParameter(
                    "Cyclic feature graph".into(),
                ));
            }
            if id.is_empty() || id.len() > 128 {
                return Err(GeometryError::InvalidParameter("Invalid feature ID".into()));
            }
            let f = p.features.get(id).ok_or_else(|| {
                GeometryError::InvalidParameter(format!("Missing parent feature {id}"))
            })?;
            for parent in f.parents() {
                visit(parent, p, active, done, order)?;
            }
            active.remove(id);
            done.insert(id.into());
            order.push(id.into());
            Ok(())
        }
        let mut order = vec![];
        let mut done = BTreeSet::new();
        for id in self.features.keys() {
            visit(id, self, &mut BTreeSet::new(), &mut done, &mut order)?;
        }
        let kernel = TruckBrepKernel;
        let mut geometry: BTreeMap<String, GeometryHandle> = BTreeMap::new();
        let mut cache: BTreeMap<String, BrepFeatureCache> = BTreeMap::new();
        let mut rebuilt = vec![];
        let mut reused = vec![];
        for id in order {
            let f = &self.features[&id];
            let parents = f.parents();
            if let BrepFeature::TopologyGuard { input, reference } = f {
                kernel
                    .validate_reference(&geometry[input], reference)
                    .map_err(|e| {
                        GeometryError::UnresolvedTopologyDependency(format!(
                            "Feature {id}: {}",
                            e.message
                        ))
                    })?;
            }
            let signatures: Vec<_> = parents
                .iter()
                .map(|p| cache[*p].signature.clone())
                .collect();
            let key = serde_json::to_vec(&(TRUCK_BACKEND, TRUCK_VERSION, "mm", &id, f, signatures))
                .map_err(|e| GeometryError::KernelFailure(e.to_string()))?;
            let signature = sha256_hex(&key);
            let previous = accepted
                .filter(|h| h.schema_version == 1)
                .and_then(|h| h.cache.get(&id))
                .filter(|c| {
                    c.signature == signature
                        && c.backend == TRUCK_BACKEND
                        && c.backend_version == TRUCK_VERSION
                });
            let handle = if let Some(h) = previous.and_then(|c| stored.get(&c.resource_id)) {
                kernel.validate(h)?;
                reused.push(id.clone());
                h.clone()
            } else {
                let h = match f {
                    BrepFeature::TopologyGuard { input, .. } => Ok(geometry[input].clone()),
                    BrepFeature::Primitive { spec } => kernel.create_primitive(spec.clone()),
                    BrepFeature::Extrude {
                        points_mm,
                        height_mm,
                    } => kernel.extrude(points_mm, *height_mm),
                    BrepFeature::Revolve { points_mm } => kernel.revolve(points_mm),
                    BrepFeature::Boolean {
                        lhs,
                        rhs,
                        operation,
                        tolerance_mm,
                    } => kernel.boolean_operation(
                        *operation,
                        &geometry[lhs],
                        &geometry[rhs],
                        *tolerance_mm,
                    ),
                    BrepFeature::Transform { input, transform } => {
                        kernel.apply_transform(&geometry[input], transform)
                    }
                }?;
                let report = kernel.validate(&h)?;
                if report["curve_surface_consistency"] == "FAIL" {
                    return Err(GeometryError::InvalidTopology(format!(
                        "Feature {id} failed geometric validation"
                    )));
                }
                rebuilt.push(id.clone());
                h
            };
            cache.insert(
                id.clone(),
                BrepFeatureCache {
                    signature,
                    resource_id: handle.resource_id.clone(),
                    parent_feature_ids: parents.into_iter().map(str::to_owned).collect(),
                    units: "mm".into(),
                    execution_status: "succeeded_with_partial_validation".into(),
                    backend: TRUCK_BACKEND.into(),
                    backend_version: TRUCK_VERSION.into(),
                    error: None,
                },
            );
            geometry.insert(id, handle);
        }
        Ok(BrepReconstruction {
            history: BrepFeatureHistory {
                schema_version: 1,
                plan: self.clone(),
                cache,
            },
            geometry,
            rebuilt,
            reused,
        })
    }
}
