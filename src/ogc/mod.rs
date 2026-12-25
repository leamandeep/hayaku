use std::collections::HashMap;

use image::RgbaImage;

use crate::config::BoxError;
use crate::crs::{lonlat_to_merc, merc_to_lonlat, WEB_MERC_MAX};
use crate::layer::Layer;

pub mod wcs;
pub mod wfs;
pub mod wms;
pub mod wmts;

pub const WORLD: f64 = 2.0 * WEB_MERC_MAX;

/// Parse a KVP query string into uppercased keys.
pub fn kvp(raw_query: Option<&str>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(query) = raw_query {
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            out.insert(key.to_ascii_uppercase(), value.into_owned());
        }
    }
    out
}

pub fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Convert a WMS/WFS bbox to Web Mercator.
pub fn parse_merc_bbox(raw: &str, crs: &str, version: &str) -> Option<[f64; 4]> {
    let nums: Vec<f64> = raw
        .split(',')
        .map(|s| s.trim().parse::<f64>().ok())
        .collect::<Option<Vec<_>>>()?;
    if nums.len() != 4 || nums.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let crs = crs.to_ascii_uppercase();
    if crs.ends_with("3857") || crs.ends_with("900913") {
        if nums[0] >= nums[2] || nums[1] >= nums[3] {
            return None;
        }
        return Some([nums[0], nums[1], nums[2], nums[3]]);
    }
    let (minlon, minlat, maxlon, maxlat) = if crs.ends_with("4326") && version.starts_with("1.3") {
        (nums[1], nums[0], nums[3], nums[2])
    } else if crs.ends_with("4326") || crs.ends_with("84") {
        (nums[0], nums[1], nums[2], nums[3])
    } else {
        return None;
    };
    if minlon >= maxlon || minlat >= maxlat {
        return None;
    }
    let (minx, miny) = lonlat_to_merc(minlon, minlat);
    let (maxx, maxy) = lonlat_to_merc(maxlon, maxlat);
    Some([minx, miny, maxx, maxy])
}

pub fn parse_lonlat_bbox(raw: &str) -> Option<[f64; 4]> {
    let nums: Vec<f64> = raw
        .split(',')
        .map(|s| s.trim().parse::<f64>().ok())
        .collect::<Option<Vec<_>>>()?;
    if nums.len() < 4 || nums.iter().any(|v| !v.is_finite()) {
        return None;
    }
    Some([nums[0].min(nums[2]), nums[1].min(nums[3]), nums[0].max(nums[2]), nums[1].max(nums[3])])
}

/// Render any layer over a Web Mercator bbox using the XYZ tile renderer.
pub async fn render_merc_bbox(
    layer: &Layer,
    bbox: [f64; 4],
    width: u32,
    height: u32,
) -> Result<RgbaImage, BoxError> {
    let mut out = RgbaImage::new(width, height);
    let merc_w = bbox[2] - bbox[0];
    let merc_h = bbox[3] - bbox[1];
    if merc_w <= 0.0 || merc_h <= 0.0 || width == 0 || height == 0 {
        return Err("invalid bbox or image size".into());
    }
    let res = (merc_w / width as f64).max(merc_h / height as f64);
    let z = ((WORLD / (256.0 * res)).log2().ceil()).clamp(0.0, 22.0) as u32;
    let n = (1u64 << z) as i64;
    let scale = 256.0 * n as f64 / WORLD;
    let x0 = (bbox[0] + WEB_MERC_MAX) * scale;
    let y0 = (WEB_MERC_MAX - bbox[3]) * scale;
    let x1 = (bbox[2] + WEB_MERC_MAX) * scale;
    let y1 = (WEB_MERC_MAX - bbox[1]) * scale;
    let mut tiles: HashMap<(u32, u32), RgbaImage> = HashMap::new();
    for py in 0..height {
        let wy = y0 + (py as f64 + 0.5) * (y1 - y0) / height as f64;
        for px in 0..width {
            let wx = x0 + (px as f64 + 0.5) * (x1 - x0) / width as f64;
            let tx = (wx / 256.0).floor() as i64;
            let ty = (wy / 256.0).floor() as i64;
            if tx < 0 || ty < 0 || tx >= n || ty >= n {
                continue;
            }
            let key = (tx as u32, ty as u32);
            if !tiles.contains_key(&key) {
                let tile = layer.render_xyz(z, tx as u32, ty as u32).await?;
                tiles.insert(key, tile);
            }
            if let Some(tile) = tiles.get(&key) {
                let lx = ((wx - tx as f64 * 256.0).floor() as i32).clamp(0, 255) as u32;
                let ly = ((wy - ty as f64 * 256.0).floor() as i32).clamp(0, 255) as u32;
                out.put_pixel(px, py, *tile.get_pixel(lx, ly));
            }
        }
    }
    Ok(out)
}

/// GetFeatureInfo equivalent shared by WMS and the existing query endpoint.
pub async fn layer_info(layer: &Layer, lon: f64, lat: f64, tolerance: f64, limit: usize) -> serde_json::Value {
    match layer {
        Layer::Vector(vector) => {
            let features = vector.query_features(lon, lat, tolerance, limit);
            serde_json::json!({ "kind": "vector", "features": features })
        }
        Layer::Raster(raster) => {
            let z = 12u32;
            let n = (1u64 << z) as f64;
            let (mx, my) = lonlat_to_merc(lon, lat);
            let wx = (mx + WEB_MERC_MAX) / (2.0 * WEB_MERC_MAX) * 256.0 * n;
            let wy = (WEB_MERC_MAX - my) / (2.0 * WEB_MERC_MAX) * 256.0 * n;
            let tx = (wx / 256.0).floor();
            let ty = (wy / 256.0).floor();
            if tx < 0.0 || ty < 0.0 || tx >= n || ty >= n {
                return serde_json::json!({ "kind": "raster", "pixel": null });
            }
            let (tx, ty) = (tx as u32, ty as u32);
            let px = ((wx - tx as f64 * 256.0).floor() as u32).min(255);
            let py = ((wy - ty as f64 * 256.0).floor() as u32).min(255);
            match raster.render_xyz(z, tx, ty).await {
                Ok(img) => {
                    let p = img.get_pixel(px, py);
                    serde_json::json!({ "kind": "raster", "pixel": [p[0], p[1], p[2], p[3]] })
                }
                Err(err) => serde_json::json!({ "kind": "raster", "error": err.to_string() }),
            }
        }
        Layer::Group(_) => serde_json::json!({ "kind": "group", "features": [] }),
    }
}

/// Pixel to lon/lat for an image covering a Web Mercator bbox.
pub fn pixel_to_lonlat(bbox: [f64; 4], width: u32, height: u32, px: f64, py: f64) -> (f64, f64) {
    let mx = bbox[0] + px / width as f64 * (bbox[2] - bbox[0]);
    let my = bbox[3] - py / height as f64 * (bbox[3] - bbox[1]);
    merc_to_lonlat(mx, my)
}
