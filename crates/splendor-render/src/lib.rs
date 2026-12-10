//! Headless Software Diagnostic Renderer & Contact-Sheet Generator (`render.diagnostic`,
//! `render.contact_sheet`, `docs/QA_AND_EXPORT.md` §5).
//!
//! Produces deterministic, dependency-free SVG wireframe/shaded orthographic and isometric
//! diagnostic views and synchronized 4-up contact sheets without requiring a GPU or X11 server.

use std::fmt::Write as _;

use glam::{DMat4, DVec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::BoundingBox3D;
use splendor_kernel::MeshData;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticViewPreset {
    #[default]
    Isometric,
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

impl DiagnosticViewPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Isometric => "Isometric (+X+Y+Z)",
            Self::Front => "Front (-Y -> +Y)",
            Self::Back => "Back (+Y -> -Y)",
            Self::Left => "Left (-X -> +X)",
            Self::Right => "Right (+X -> -X)",
            Self::Top => "Top (+Z -> -Z)",
            Self::Bottom => "Bottom (-Z -> +Z)",
        }
    }

    pub fn eye_direction(self) -> DVec3 {
        match self {
            Self::Isometric => DVec3::new(1.0, -1.15, 0.85).normalize(),
            Self::Front => DVec3::new(0.0, -1.0, 0.0),
            Self::Back => DVec3::new(0.0, 1.0, 0.0),
            Self::Left => DVec3::new(-1.0, 0.0, 0.0),
            Self::Right => DVec3::new(1.0, 0.0, 0.0),
            Self::Top => DVec3::new(0.0, 0.0, 1.0),
            Self::Bottom => DVec3::new(0.0, 0.0, -1.0),
        }
    }

    pub fn up_vector(self) -> DVec3 {
        match self {
            Self::Top => DVec3::new(0.0, 1.0, 0.0),
            Self::Bottom => DVec3::new(0.0, -1.0, 0.0),
            _ => DVec3::new(0.0, 0.0, 1.0),
        }
    }
}

pub struct RenderablePart<'a> {
    pub entity_id: &'a str,
    pub name: &'a str,
    pub mesh_world: &'a MeshData,
    pub base_color: [f64; 4],
}

struct ProjectedTri {
    depth: f64,
    pts: [(f64, f64); 3],
    fill_hex: String,
    opacity: f64,
}

/// Render a single diagnostic view to a clean, self-contained SVG image.
pub fn render_diagnostic_svg(
    scene_id: &str,
    scene_version: &str,
    parts: &[RenderablePart<'_>],
    preset: DiagnosticViewPreset,
    width: u32,
    height: u32,
    wireframe: bool,
) -> String {
    let mut svg = String::with_capacity(16_384);
    let _ = writeln!(
        &mut svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">"#
    );
    let _ = writeln!(
        &mut svg,
        r##"<rect width="100%" height="100%" fill="#0f172a"/>"##
    );
    render_viewport_into(
        &mut svg,
        parts,
        preset,
        0.0,
        0.0,
        width as f64,
        height as f64,
        wireframe,
    );
    let _ = writeln!(
        &mut svg,
        r##"<text x="14" y="{}" fill="#94a3b8" font-family="monospace" font-size="12">Splendor Diagnostic | {} @ {} | {}</text>"##,
        height.saturating_sub(12),
        escape_xml(scene_id),
        escape_xml(scene_version),
        preset.label()
    );
    svg.push_str("</svg>\n");
    svg
}

/// Render a synchronized 4-panel orthographic + isometric contact sheet (`Front`, `Right`, `Top`, `Isometric`) to SVG.
pub fn render_contact_sheet_svg(
    scene_id: &str,
    scene_version: &str,
    parts: &[RenderablePart<'_>],
    width: u32,
    height: u32,
) -> String {
    let mut svg = String::with_capacity(65_536);
    let _ = writeln!(
        &mut svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">"#
    );
    let _ = writeln!(
        &mut svg,
        r##"<rect width="100%" height="100%" fill="#0b1120"/>"##
    );
    let hw = 0.5 * (width as f64);
    let hh = 0.5 * (height as f64);
    let panels = [
        (DiagnosticViewPreset::Top, 0.0, 0.0),
        (DiagnosticViewPreset::Isometric, hw, 0.0),
        (DiagnosticViewPreset::Front, 0.0, hh),
        (DiagnosticViewPreset::Right, hw, hh),
    ];
    for (preset, ox, oy) in panels {
        let _ = writeln!(
            &mut svg,
            r##"<rect x="{ox:.1}" y="{oy:.1}" width="{hw:.1}" height="{hh:.1}" fill="#0f172a" stroke="#1e293b" stroke-width="1"/>"##
        );
        render_viewport_into(&mut svg, parts, preset, ox, oy, hw, hh, false);
        let _ = writeln!(
            &mut svg,
            r##"<text x="{:.1}" y="{:.1}" fill="#cbd5e1" font-family="monospace" font-size="11">{}</text>"##,
            ox + 10.0,
            oy + 18.0,
            preset.label()
        );
    }
    let _ = writeln!(
        &mut svg,
        r##"<text x="12" y="{}" fill="#64748b" font-family="monospace" font-size="11">Splendor Contact Sheet | {} @ {}</text>"##,
        height.saturating_sub(8),
        escape_xml(scene_id),
        escape_xml(scene_version)
    );
    svg.push_str("</svg>\n");
    svg
}

#[allow(clippy::too_many_arguments)]
fn render_viewport_into(
    svg: &mut String,
    parts: &[RenderablePart<'_>],
    preset: DiagnosticViewPreset,
    ox: f64,
    oy: f64,
    vw: f64,
    vh: f64,
    wireframe: bool,
) {
    let mut overall: Option<BoundingBox3D> = None;
    for p in parts {
        if let Some(b) = p.mesh_world.bounds() {
            overall = Some(match overall {
                Some(prev) => prev.union(&b),
                None => b,
            });
        }
    }
    let Some(bounds) = overall else {
        return;
    };
    let center = DVec3::from_array(bounds.center());
    let dims = bounds.dimensions();
    let radius =
        (0.5 * (dims[0] * dims[0] + dims[1] * dims[1] + dims[2] * dims[2]).sqrt()).max(1.0);

    let eye = center + preset.eye_direction() * (radius * 3.0);
    let view = DMat4::look_at_rh(eye, center, preset.up_vector());
    let light_dir = DVec3::new(0.45, -0.55, 0.70).normalize();

    let scale = (vw.min(vh) * 0.38) / radius;
    let cx = ox + 0.5 * vw;
    let cy = oy + 0.5 * vh;

    let mut tris = Vec::new();
    for part in parts {
        let pos = &part.mesh_world.positions;
        for tri in &part.mesh_world.indices {
            let p0 = DVec3::from_array(pos[tri[0] as usize]);
            let p1 = DVec3::from_array(pos[tri[1] as usize]);
            let p2 = DVec3::from_array(pos[tri[2] as usize]);
            let n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
            if n.length_squared() < 0.2 {
                continue;
            }
            let v0 = view.transform_point3(p0);
            let v1 = view.transform_point3(p1);
            let v2 = view.transform_point3(p2);

            let diff = n.dot(light_dir).max(0.0);
            let shade = (0.28 + 0.72 * diff).clamp(0.15, 1.0);
            let r = ((part.base_color[0] * shade).clamp(0.0, 1.0) * 255.0) as u8;
            let g = ((part.base_color[1] * shade).clamp(0.0, 1.0) * 255.0) as u8;
            let b = ((part.base_color[2] * shade).clamp(0.0, 1.0) * 255.0) as u8;

            tris.push(ProjectedTri {
                depth: (v0.z + v1.z + v2.z) / 3.0,
                pts: [
                    (cx + v0.x * scale, cy - v0.y * scale),
                    (cx + v1.x * scale, cy - v1.y * scale),
                    (cx + v2.x * scale, cy - v2.y * scale),
                ],
                fill_hex: format!("#{r:02x}{g:02x}{b:02x}"),
                opacity: part.base_color[3].clamp(0.25, 1.0),
            });
        }
    }

    // Painter's algorithm sort: back-to-front (smaller view-space z is farther away)
    tris.sort_by(|a, b| {
        a.depth
            .partial_cmp(&b.depth)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Cap SVG polygon count for huge meshes to keep diagnostic SVG compact and fast
    let step = (tris.len() / 6_000).max(1);
    for t in tris.iter().step_by(step) {
        if wireframe {
            let _ = writeln!(
                svg,
                r##"<polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="none" stroke="#38bdf8" stroke-width="0.6"/>"##,
                t.pts[0].0, t.pts[0].1, t.pts[1].0, t.pts[1].1, t.pts[2].0, t.pts[2].1
            );
        } else {
            let _ = writeln!(
                svg,
                r##"<polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{}" fill-opacity="{:.2}" stroke="{}" stroke-width="0.35"/>"##,
                t.pts[0].0,
                t.pts[0].1,
                t.pts[1].0,
                t.pts[1].1,
                t.pts[2].0,
                t.pts[2].1,
                t.fill_hex,
                t.opacity,
                t.fill_hex
            );
        }
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
