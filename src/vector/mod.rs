use image::{Rgba, RgbaImage};
use serde_json::{json, Map, Value};

use crate::config::{resolve_source, BoxError, LayerConfig};
use crate::crs::{lonlat_to_merc, merc_to_lonlat, Crs, WEB_MERC_MAX};

mod geojson;
mod gpkg;
pub(crate) mod label;
mod shapefile;
pub(crate) mod style;

use style::RenderStyle;

const TILE_SIZE: u32 = 256;
const WORLD: f64 = 2.0 * WEB_MERC_MAX;

enum PGeom {
    Points(Vec<(f64, f64)>),
    Lines(Vec<Vec<(f64, f64)>>),
    Polygons(Vec<Vec<Vec<(f64, f64)>>>),
}

struct PFeature {
    geoms: Vec<PGeom>,
    properties: Map<String, Value>,
}

pub struct VectorLayer {
    features: Vec<PFeature>,
    bounds: Option<[f64; 4]>,
    epsg: u16,
    style: RenderStyle,
}

pub(super) struct RawFeature {
    pub geoms: Vec<Geom>,
    pub properties: Map<String, Value>,
}

pub(super) enum Geom {
    Points(Vec<[f64; 2]>),
    Lines(Vec<Vec<[f64; 2]>>),
    Polygons(Vec<Vec<Vec<[f64; 2]>>>),
}

impl Geom {
    pub(super) fn extend(&mut self, other: Geom) {
        match (self, other) {
            (Geom::Points(a), Geom::Points(b)) => a.extend(b),
            (Geom::Lines(a), Geom::Lines(b)) => a.extend(b),
            (Geom::Polygons(a), Geom::Polygons(b)) => a.extend(b),
            _ => {}
        }
    }
}

impl VectorLayer {
    pub fn open(cfg: &LayerConfig, base_dir: &std::path::Path) -> Result<Self, BoxError> {
        if cfg.source.starts_with("http://") || cfg.source.starts_with("https://") {
            return Err("vector sources must be local files for now".into());
        }
        let resolved = resolve_source(base_dir, &cfg.source);
        let path = resolved.as_path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "gpkg" => {
                let (raw, srs) = gpkg::load(path)?;
                Self::from_raw(cfg, raw, cfg.epsg.unwrap_or(srs), "gpkg")
            }
            "geojson" | "json" => {
                let raw = geojson::load(path)?;
                Self::from_raw(cfg, raw, cfg.epsg.unwrap_or(4326), "geojson")
            }
            "shp" => {
                let (raw, detected) = shapefile::load(path)?;
                let epsg = cfg.epsg.or(detected).ok_or_else(|| {
                    format!(
                        "layer {:?}: could not detect CRS from .prj; add `epsg = <code>` to the config",
                        cfg.name
                    )
                })?;
                Self::from_raw(cfg, raw, epsg, "shapefile")
            }
            _ => Err(format!(
                "unsupported vector source {:?} (supported: .gpkg, .geojson, .shp)",
                cfg.source
            )
            .into()),
        }
    }

    fn from_raw(
        cfg: &LayerConfig,
        raw: Vec<RawFeature>,
        epsg: u16,
        kind: &str,
    ) -> Result<Self, BoxError> {
        let crs = Crs::from_epsg(epsg)?;
        let style = RenderStyle::from_config(cfg.style.as_ref())?;
        let mut features = Vec::new();
        for feature in raw {
            let geoms: Vec<PGeom> = feature
                .geoms
                .into_iter()
                .filter_map(|geom| project_geom(geom, &crs))
                .collect();
            if !geoms.is_empty() {
                features.push(PFeature {
                    geoms,
                    properties: feature.properties,
                });
            }
        }
        let bounds = bounds_of(&features);
        tracing::info!(
            layer = %cfg.name,
            source = %cfg.source,
            kind,
            epsg,
            features = features.len(),
            "vector layer loaded"
        );
        Ok(Self {
            features,
            bounds,
            epsg,
            style,
        })
    }

    pub fn epsg(&self) -> u16 {
        self.epsg
    }

    pub fn bounds_lonlat(&self) -> Option<[f64; 4]> {
        self.bounds
    }

    pub fn render_xyz(&self, z: u32, x: u32, y: u32) -> RgbaImage {
        let mut out = RgbaImage::new(TILE_SIZE, TILE_SIZE);
        if z > 24 || !self.style.visible_at(z) {
            return out;
        }
        let n = (1u64 << z) as f64;
        let mx0 = -WEB_MERC_MAX + WORLD * x as f64 / n;
        let mx1 = -WEB_MERC_MAX + WORLD * (x as f64 + 1.0) / n;
        let my1 = WEB_MERC_MAX - WORLD * y as f64 / n;
        let scale = TILE_SIZE as f64 / (mx1 - mx0);
        let to_px = |mx: f64, my: f64| -> (f64, f64) {
            ((mx - mx0) * scale, (my1 - my) * scale)
        };
        let point_color = self.style.point;
        let width = self.style.width;

        for feature in &self.features {
            for geom in &feature.geoms {
                match geom {
                    PGeom::Polygons(polys) => {
                        for poly in polys {
                            let rings: Vec<Vec<(f64, f64)>> = poly
                                .iter()
                                .map(|ring| ring.iter().map(|&(mx, my)| to_px(mx, my)).collect())
                                .collect();
                            fill_polygon(&mut out, &rings, self.style.fill);
                            for ring in &rings {
                                stroke_path(&mut out, ring, self.style.stroke, width);
                            }
                        }
                    }
                    PGeom::Lines(lines) => {
                        for line in lines {
                            let pts: Vec<(f64, f64)> =
                                line.iter().map(|&(mx, my)| to_px(mx, my)).collect();
                            stroke_path(&mut out, &pts, self.style.stroke, width);
                        }
                    }
                    PGeom::Points(pts) => {
                        let radius = width.round().max(2.0) as i32;
                        for &(mx, my) in pts {
                            let (px, py) = to_px(mx, my);
                            let (ix, iy) = (px.round() as i32, py.round() as i32);
                            for dy in -radius..=radius {
                                for dx in -radius..=radius {
                                    let (tx, ty) = (ix + dx, iy + dy);
                                    if tx >= 0 && ty >= 0 && tx < 256 && ty < 256 {
                                        blend(&mut out, tx as u32, ty as u32, point_color);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(field) = &self.style.label {
                let text = feature.properties.get(field).and_then(label_text);
                if let (Some(text), Some((mx, my))) = (text, anchor_of(feature)) {
                    let (px, py) = to_px(mx, my);
                    if px >= 0.0 && py >= 0.0 && px < TILE_SIZE as f64 && py < TILE_SIZE as f64 {
                        label::draw(&mut out, px as u32, py as u32, &text, self.style.stroke);
                    }
                }
            }
        }
        out
    }

    pub fn feature_count(&self) -> usize {
        self.features.len()
    }

    /// Sorted property names with xsd type hints inferred from the loaded features.
    pub fn property_schema(&self) -> Vec<(String, &'static str)> {
        let mut types: std::collections::BTreeMap<String, &'static str> =
            std::collections::BTreeMap::new();
        for feature in &self.features {
            for (name, value) in &feature.properties {
                let kind = match value {
                    Value::Bool(_) => "xsd:boolean",
                    Value::Number(_) => "xsd:decimal",
                    _ => "xsd:string",
                };
                types.entry(name.clone()).or_insert(kind);
            }
        }
        types.into_iter().collect()
    }

    pub fn feature_collection(
        &self,
        bbox: Option<[f64; 4]>,
        offset: usize,
        limit: usize,
    ) -> (usize, Vec<Value>) {
        let mut matched = 0usize;
        let mut items = Vec::new();
        for (idx, feature) in self.features.iter().enumerate() {
            if let Some(bbox) = bbox {
                let Some(fb) = feature_bounds(feature) else { continue };
                if fb[2] < bbox[0] || fb[0] > bbox[2] || fb[3] < bbox[1] || fb[1] > bbox[3] {
                    continue;
                }
            }
            let index = matched;
            matched += 1;
            if index >= offset && items.len() < limit {
                items.push(feature_json(idx + 1, feature));
            }
        }
        (matched, items)
    }

    pub fn query_features(&self, lon: f64, lat: f64, tolerance_deg: f64, limit: usize) -> Vec<Value> {
        let (qx, qy) = lonlat_to_merc(lon, lat);
        let tolerance = tolerance_deg.max(0.0) * 111_320.0;
        let mut items = Vec::new();
        for (idx, feature) in self.features.iter().enumerate() {
            if feature.geoms.iter().any(|g| pgeom_hit(g, qx, qy, tolerance)) {
                items.push(feature_json(idx + 1, feature));
                if items.len() >= limit {
                    break;
                }
            }
        }
        items
    }

    /// Render a set of GeoJSON features (as returned by `feature_collection`) as CSV.
    pub fn features_csv(&self, features: &[Value]) -> String {
        let columns: Vec<String> = self.property_schema().into_iter().map(|(name, _)| name).collect();
        let mut out = columns
            .iter()
            .map(|c| csv_field(c))
            .collect::<Vec<_>>()
            .join(",");
        out.push('\n');
        for feature in features {
            let props = feature.get("properties").and_then(Value::as_object);
            let row = columns
                .iter()
                .map(|column| {
                    let value = props.and_then(|p| p.get(column)).unwrap_or(&Value::Null);
                    let text = match value {
                        Value::Null => String::new(),
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    csv_field(&text)
                })
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&row);
            out.push('\n');
        }
        out
    }
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn project_geom(geom: Geom, crs: &Crs) -> Option<PGeom> {
    let proj = |p: [f64; 2]| -> Option<(f64, f64)> { crs.to_mercator(p[0], p[1]).ok() };
    match geom {
        Geom::Points(pts) => Some(PGeom::Points(pts.into_iter().filter_map(proj).collect())),
        Geom::Lines(lines) => Some(PGeom::Lines(
            lines
                .into_iter()
                .map(|l| l.into_iter().filter_map(proj).collect::<Vec<_>>())
                .filter(|l| l.len() >= 2)
                .collect(),
        )),
        Geom::Polygons(polys) => Some(PGeom::Polygons(
            polys
                .into_iter()
                .map(|rings| {
                    rings
                        .into_iter()
                        .map(|r| r.into_iter().filter_map(proj).collect::<Vec<_>>())
                        .filter(|r| r.len() >= 3)
                        .collect::<Vec<_>>()
                })
                .filter(|rings| !rings.is_empty())
                .collect(),
        )),
    }
}

fn blend(img: &mut RgbaImage, x: u32, y: u32, src: [u8; 4]) {
    if x >= img.width() || y >= img.height() {
        return;
    }
    let p = img.get_pixel_mut(x, y);
    let sa = src[3] as f32 / 255.0;
    let da = p[3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    if oa <= 0.0 {
        return;
    }
    let mix = |s: u8, d: u8| -> u8 {
        ((s as f32 * sa + d as f32 * da * (1.0 - sa)) / oa)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    *p = Rgba([
        mix(src[0], p[0]),
        mix(src[1], p[1]),
        mix(src[2], p[2]),
        (oa * 255.0).round().clamp(0.0, 255.0) as u8,
    ]);
}

fn fill_polygon(img: &mut RgbaImage, rings: &[Vec<(f64, f64)>], color: [u8; 4]) {
    let mut edges = Vec::new();
    for ring in rings {
        for i in 0..ring.len() {
            let (x1, y1) = ring[i];
            let (x2, y2) = ring[(i + 1) % ring.len()];
            if y1 != y2 {
                edges.push((x1, y1, x2, y2));
            }
        }
    }
    if edges.is_empty() {
        return;
    }
    let mut xs = Vec::new();
    for py in 0..TILE_SIZE as usize {
        let yc = py as f64 + 0.5;
        xs.clear();
        for &(x1, y1, x2, y2) in &edges {
            let crosses = (y1 <= yc && y2 > yc) || (y2 <= yc && y1 > yc);
            if crosses {
                xs.push(x1 + (yc - y1) * (x2 - x1) / (y2 - y1));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for pair in xs.chunks_exact(2) {
            let xa = pair[0].max(0.0);
            let xb = pair[1].min(TILE_SIZE as f64);
            if xb <= xa {
                continue;
            }
            let start = xa.floor() as usize;
            let end = (xb.ceil() as usize).min(TILE_SIZE as usize);
            for px in start..end {
                blend(img, px as u32, py as u32, color);
            }
        }
    }
}

fn stroke_path(img: &mut RgbaImage, pts: &[(f64, f64)], color: [u8; 4], width: f32) {
    for pair in pts.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if let Some((x0, y0, x1, y1)) = clip_segment(x0, y0, x1, y1) {
            draw_line(img, x0 as i32, y0 as i32, x1 as i32, y1 as i32, color, width);
        }
    }
}

fn clip_segment(x0: f64, y0: f64, x1: f64, y1: f64) -> Option<(f64, f64, f64, f64)> {
    let w = TILE_SIZE as f64 - 1.0;
    let h = TILE_SIZE as f64 - 1.0;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let (mut t0, mut t1): (f64, f64) = (0.0, 1.0);
    for (p, q) in [(-dx, x0), (dx, w - x0), (-dy, y0), (dy, h - y0)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                t0 = t0.max(r);
            } else {
                if r < t0 {
                    return None;
                }
                t1 = t1.min(r);
            }
        }
    }
    Some((x0 + t0 * dx, y0 + t0 * dy, x0 + t1 * dx, y0 + t1 * dy))
}

fn draw_line(
    img: &mut RgbaImage,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: [u8; 4],
    width: f32,
) {
    let w = width.round().max(1.0) as i32;
    let lo = -((w - 1) / 2);
    let hi = w - 1 + lo;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        for oy in lo..=hi {
            for ox in lo..=hi {
                let tx = x0 + ox;
                let ty = y0 + oy;
                if tx >= 0 && ty >= 0 && tx < TILE_SIZE as i32 && ty < TILE_SIZE as i32 {
                    blend(img, tx as u32, ty as u32, color);
                }
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn bounds_of(features: &[PFeature]) -> Option<[f64; 4]> {
    let mut bounds: Option<[f64; 4]> = None;
    let mut expand = |x: f64, y: f64| {
        let (lon, lat) = merc_to_lonlat(x, y);
        match &mut bounds {
            None => bounds = Some([lon, lat, lon, lat]),
            Some(b) => {
                b[0] = b[0].min(lon);
                b[1] = b[1].min(lat);
                b[2] = b[2].max(lon);
                b[3] = b[3].max(lat);
            }
        }
    };
    for feature in features {
        for g in &feature.geoms {
            for_each_point(g, &mut expand);
        }
    }
    bounds
}

fn for_each_point(geom: &PGeom, f: &mut impl FnMut(f64, f64)) {
    match geom {
        PGeom::Points(pts) => pts.iter().for_each(|&(x, y)| f(x, y)),
        PGeom::Lines(lines) => lines.iter().flatten().for_each(|&(x, y)| f(x, y)),
        PGeom::Polygons(polys) => polys
            .iter()
            .flat_map(|rings| rings.iter())
            .flatten()
            .for_each(|&(x, y)| f(x, y)),
    }
}

fn feature_bounds(feature: &PFeature) -> Option<[f64; 4]> {
    let mut bounds: Option<[f64; 4]> = None;
    let mut expand = |x: f64, y: f64| {
        let (lon, lat) = merc_to_lonlat(x, y);
        match &mut bounds {
            None => bounds = Some([lon, lat, lon, lat]),
            Some(b) => {
                b[0] = b[0].min(lon);
                b[1] = b[1].min(lat);
                b[2] = b[2].max(lon);
                b[3] = b[3].max(lat);
            }
        }
    };
    for geom in &feature.geoms {
        for_each_point(geom, &mut expand);
    }
    bounds
}

fn anchor_of(feature: &PFeature) -> Option<(f64, f64)> {
    let geom = feature.geoms.first()?;
    match geom {
        PGeom::Points(pts) => pts.first().copied(),
        PGeom::Lines(lines) => {
            let line = lines.first()?;
            line.get(line.len() / 2).copied()
        }
        PGeom::Polygons(polys) => {
            let ring = polys.first()?.first()?;
            if ring.is_empty() {
                return None;
            }
            let (sx, sy) = ring.iter().fold((0.0, 0.0), |(sx, sy), &(x, y)| (sx + x, sy + y));
            Some((sx / ring.len() as f64, sy / ring.len() as f64))
        }
    }
}

fn label_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn feature_json(id: usize, feature: &PFeature) -> Value {
    let geometry = if feature.geoms.len() == 1 {
        pgeom_to_geojson(&feature.geoms[0])
    } else {
        json!({
            "type": "GeometryCollection",
            "geometries": feature.geoms.iter().map(pgeom_to_geojson).collect::<Vec<_>>(),
        })
    };
    json!({
        "type": "Feature",
        "id": id,
        "geometry": geometry,
        "properties": feature.properties,
    })
}

fn ll(p: (f64, f64)) -> [f64; 2] {
    let (lon, lat) = merc_to_lonlat(p.0, p.1);
    [lon, lat]
}

fn pgeom_to_geojson(geom: &PGeom) -> Value {
    match geom {
        PGeom::Points(pts) => {
            if pts.len() == 1 {
                json!({"type": "Point", "coordinates": ll(pts[0])})
            } else {
                json!({"type": "MultiPoint", "coordinates": pts.iter().map(|&p| ll(p)).collect::<Vec<_>>()})
            }
        }
        PGeom::Lines(lines) => {
            let lines: Vec<Vec<[f64; 2]>> = lines
                .iter()
                .map(|line| line.iter().map(|&p| ll(p)).collect())
                .collect();
            if lines.len() == 1 {
                json!({"type": "LineString", "coordinates": lines[0]})
            } else {
                json!({"type": "MultiLineString", "coordinates": lines})
            }
        }
        PGeom::Polygons(polys) => {
            let polys: Vec<Vec<Vec<[f64; 2]>>> = polys
                .iter()
                .map(|rings| {
                    rings
                        .iter()
                        .map(|ring| ring.iter().map(|&p| ll(p)).collect())
                        .collect()
                })
                .collect();
            if polys.len() == 1 {
                json!({"type": "Polygon", "coordinates": polys[0]})
            } else {
                json!({"type": "MultiPolygon", "coordinates": polys})
            }
        }
    }
}

fn pgeom_hit(geom: &PGeom, qx: f64, qy: f64, tol: f64) -> bool {
    let tol2 = tol * tol;
    match geom {
        PGeom::Points(pts) => pts.iter().any(|&(x, y)| dist2(x, y, qx, qy) <= tol2),
        PGeom::Lines(lines) => lines
            .iter()
            .any(|line| line.windows(2).any(|w| segment_dist2(w[0], w[1], qx, qy) <= tol2)),
        PGeom::Polygons(polys) => polys.iter().any(|rings| {
            point_in_rings(rings, qx, qy)
                || rings.iter().any(|ring| {
                    ring.iter()
                        .enumerate()
                        .any(|(i, &a)| segment_dist2(a, ring[(i + 1) % ring.len()], qx, qy) <= tol2)
                })
        }),
    }
}

fn point_in_rings(rings: &[Vec<(f64, f64)>], x: f64, y: f64) -> bool {
    let mut inside = false;
    for ring in rings {
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            if (a.1 > y) != (b.1 > y) {
                let xi = a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1);
                if x < xi {
                    inside = !inside;
                }
            }
        }
    }
    inside
}

fn dist2(x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    (x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2)
}

fn segment_dist2(a: (f64, f64), b: (f64, f64), x: f64, y: f64) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return dist2(a.0, a.1, x, y);
    }
    let t = (((x - a.0) * dx + (y - a.1) * dy) / len2).clamp(0.0, 1.0);
    let px = a.0 + t * dx;
    let py = a.1 + t * dy;
    dist2(px, py, x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_inside_and_near_polygon() {
        let square = PGeom::Polygons(vec![vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]]);
        assert!(pgeom_hit(&square, 5.0, 5.0, 0.1));
        assert!(pgeom_hit(&square, -0.5, 5.0, 1.0));
        assert!(!pgeom_hit(&square, -2.0, 5.0, 0.5));
    }

    #[test]
    fn matches_points_and_lines() {
        let pts = PGeom::Points(vec![(1.0, 1.0)]);
        assert!(pgeom_hit(&pts, 1.5, 1.0, 1.0));
        assert!(!pgeom_hit(&pts, 3.0, 1.0, 1.0));
        let line = PGeom::Lines(vec![vec![(0.0, 0.0), (10.0, 0.0)]]);
        assert!(pgeom_hit(&line, 5.0, 0.5, 1.0));
    }
}

