use image::{Rgba, RgbaImage};

use crate::config::{resolve_source, BoxError, LayerConfig};
use crate::crs::{merc_to_lonlat, Crs, WEB_MERC_MAX};

mod geojson;
mod gpkg;
mod shapefile;

const TILE_SIZE: u32 = 256;
const WORLD: f64 = 2.0 * WEB_MERC_MAX;

// Default vector styling until Phase 2 styling lands.
const FILL: [u8; 4] = [64, 125, 200, 110];
const STROKE: [u8; 4] = [25, 70, 140, 230];
const POINT: [u8; 4] = [215, 80, 60, 255];

enum PGeom {
    Points(Vec<(f64, f64)>),
    Lines(Vec<Vec<(f64, f64)>>),
    Polygons(Vec<Vec<Vec<(f64, f64)>>>),
}

pub struct VectorLayer {
    geoms: Vec<PGeom>,
    bounds: Option<[f64; 4]>,
    epsg: u16,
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
        raw: Vec<Geom>,
        epsg: u16,
        kind: &str,
    ) -> Result<Self, BoxError> {
        let crs = Crs::from_epsg(epsg)?;
        let mut geoms = Vec::new();
        for geom in raw {
            if let Some(p) = project_geom(geom, &crs) {
                geoms.push(p);
            }
        }
        let bounds = bounds_of(&geoms);
        tracing::info!(
            layer = %cfg.name,
            source = %cfg.source,
            kind,
            epsg,
            features = geoms.len(),
            "vector layer loaded"
        );
        Ok(Self { geoms, bounds, epsg })
    }

    pub fn epsg(&self) -> u16 {
        self.epsg
    }

    pub fn bounds_lonlat(&self) -> Option<[f64; 4]> {
        self.bounds
    }

    pub fn render_xyz(&self, z: u32, x: u32, y: u32) -> RgbaImage {
        let mut out = RgbaImage::new(TILE_SIZE, TILE_SIZE);
        if z > 24 {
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

        for geom in &self.geoms {
            match geom {
                PGeom::Polygons(polys) => {
                    for poly in polys {
                        let rings: Vec<Vec<(f64, f64)>> = poly
                            .iter()
                            .map(|ring| ring.iter().map(|&(mx, my)| to_px(mx, my)).collect())
                            .collect();
                        fill_polygon(&mut out, &rings, FILL);
                        for ring in &rings {
                            stroke_path(&mut out, ring, STROKE);
                        }
                    }
                }
                PGeom::Lines(lines) => {
                    for line in lines {
                        let pts: Vec<(f64, f64)> =
                            line.iter().map(|&(mx, my)| to_px(mx, my)).collect();
                        stroke_path(&mut out, &pts, STROKE);
                    }
                }
                PGeom::Points(pts) => {
                    for &(mx, my) in pts {
                        let (px, py) = to_px(mx, my);
                        let (ix, iy) = (px.round() as i64, py.round() as i64);
                        for dy in -2..=2 {
                            for dx in -2..=2 {
                                let (tx, ty) = (ix + dx, iy + dy);
                                if tx >= 0 && ty >= 0 && tx < 256 && ty < 256 {
                                    blend(&mut out, tx as u32, ty as u32, POINT);
                                }
                            }
                        }
                    }
                }
            }
        }
        out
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

fn stroke_path(img: &mut RgbaImage, pts: &[(f64, f64)], color: [u8; 4]) {
    for pair in pts.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if let Some((x0, y0, x1, y1)) = clip_segment(x0, y0, x1, y1) {
            draw_line(img, x0 as i32, y0 as i32, x1 as i32, y1 as i32, color);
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

fn draw_line(img: &mut RgbaImage, mut x0: i32, mut y0: i32, x1: i32, y1: i32, color: [u8; 4]) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if x0 >= 0 && y0 >= 0 && x0 < TILE_SIZE as i32 && y0 < TILE_SIZE as i32 {
            blend(img, x0 as u32, y0 as u32, color);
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

fn bounds_of(geoms: &[PGeom]) -> Option<[f64; 4]> {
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
    for g in geoms {
        match g {
            PGeom::Points(pts) => pts.iter().for_each(|&(x, y)| expand(x, y)),
            PGeom::Lines(lines) => lines.iter().flatten().for_each(|&(x, y)| expand(x, y)),
            PGeom::Polygons(polys) => polys
                .iter()
                .flat_map(|rings| rings.iter())
                .flatten()
                .for_each(|&(x, y)| expand(x, y)),
        }
    }
    bounds
}

