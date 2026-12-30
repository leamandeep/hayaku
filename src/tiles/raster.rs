use std::sync::{Arc, Mutex};

use async_tiff::metadata::cache::ReadaheadMetadataCache;
use async_tiff::metadata::TiffMetadataReader;
use async_tiff::reader::{AsyncFileReader, ObjectReader, ReqwestReader};
use async_tiff::tags::{PlanarConfiguration, SampleFormat};
use async_tiff::{TIFF, TypedArray};
use image::RgbaImage;
use object_store::local::LocalFileSystem;
use rayon::prelude::*;

use crate::config::{resolve_source, BoxError, LayerConfig};
use crate::crs::Crs;
use crate::tiles::cache::DecodedTileCache;

const TILE_SIZE: u32 = 256;
const WORLD: f64 = 2.0 * crate::crs::WEB_MERC_MAX;

/// World = (x0 + px*dxdx + py*dxdy, y0 + px*dydx + py*dydy)
#[derive(Clone, Copy)]
struct Affine {
    x0: f64,
    dxdx: f64,
    dxdy: f64,
    y0: f64,
    dydx: f64,
    dydy: f64,
}

impl Affine {
    fn forward(&self, px: f64, py: f64) -> (f64, f64) {
        (
            self.x0 + px * self.dxdx + py * self.dxdy,
            self.y0 + px * self.dydx + py * self.dydy,
        )
    }

    fn inverse(&self, x: f64, y: f64) -> (f64, f64) {
        let det = self.dxdx * self.dydy - self.dxdy * self.dydx;
        let dx = x - self.x0;
        let dy = y - self.y0;
        (
            (dx * self.dydy - dy * self.dxdy) / det,
            (dy * self.dxdx - dx * self.dydx) / det,
        )
    }
}

pub struct RasterLayer {
    tiff: TIFF,
    reader: Arc<dyn AsyncFileReader>,
    base_w: usize,
    base_h: usize,
    affine: Affine,
    crs: Crs,
    epsg: u16,
    nodata: Option<f64>,
    range: Option<(f32, f32)>,
    ramp: Vec<(f32, [u8; 4])>,
    tile_cache: Mutex<DecodedTileCache>,
}

impl RasterLayer {
    pub async fn open(cfg: &LayerConfig, base_dir: &std::path::Path) -> Result<Self, BoxError> {
        let (tiff, reader): (TIFF, Arc<dyn AsyncFileReader>) =
            if cfg.source.starts_with("http://") || cfg.source.starts_with("https://") {
                let r = ReqwestReader::new(reqwest::Client::new(), url::Url::parse(&cfg.source)?);
                let cache = ReadaheadMetadataCache::new(r.clone());
                let mut meta = TiffMetadataReader::try_open(&cache).await?;
                let ifds = meta.read_all_ifds(&cache).await?;
                (TIFF::new(ifds, meta.endianness()), Arc::new(r))
            } else {
                let path = resolve_source(base_dir, &cfg.source);
                let abs = std::fs::canonicalize(&path)?;
                let root = abs.parent().ok_or("source has no parent folder")?.to_path_buf();
                let name = abs.file_name().ok_or("source has no file name")?.to_string_lossy().to_string();
                let r = ObjectReader::new(
                    Arc::new(LocalFileSystem::new_with_prefix(root)?),
                    name.into(),
                );
                let cache = ReadaheadMetadataCache::new(r.clone());
                let mut meta = TiffMetadataReader::try_open(&cache).await?;
                let ifds = meta.read_all_ifds(&cache).await?;
                (TIFF::new(ifds, meta.endianness()), Arc::new(r))
            };

        let ifd = tiff.ifds().first().ok_or("TIFF has no images")?;
        if ifd.tile_width().is_none() {
            return Err(format!("layer {:?}: only tiled GeoTIFF/COG sources are supported", cfg.name).into());
        }
        let epsg = ifd
            .geo_key_directory()
            .and_then(|g| g.epsg_code())
            .ok_or_else(|| format!("layer {:?}: missing CRS EPSG code", cfg.name))?;
        let crs = Crs::from_epsg(epsg)?;
        let affine = affine_from(ifd)?;
        let nodata = ifd.gdal_nodata().and_then(|s| s.trim().parse::<f64>().ok());

        let is_u8 = matches!(ifd.sample_format().first(), Some(SampleFormat::Uint))
            && ifd.bits_per_sample().first() == Some(&8);
        let mut ramp: Vec<(f32, [u8; 4])> = Vec::new();
        if let Some(style) = &cfg.style {
            let opacity = style.opacity.unwrap_or(1.0);
            for stop in &style.color_ramp {
                let color = crate::vector::style::parse_color(&stop.color, "style.color_ramp")?;
                let alpha = (color[3] as f32 * opacity).round().clamp(0.0, 255.0) as u8;
                ramp.push((stop.value, [color[0], color[1], color[2], alpha]));
            }
            ramp.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let mut layer = Self {
            base_w: ifd.image_width() as usize,
            base_h: ifd.image_height() as usize,
            affine,
            crs,
            epsg,
            nodata,
            range: None,
            ramp,
            tiff,
            reader,
            // ponytail: fixed 16 MiB decoded cache; make it a setting if larger tiles need tuning.
            tile_cache: Mutex::new(DecodedTileCache::new(16 * 1024 * 1024)),
        };
        if !is_u8 {
            layer.range = layer.scan_value_range().await.unwrap_or_else(|err| {
                tracing::warn!(layer = %cfg.name, error = %err, "could not pre-scan value range");
                None
            });
        }
        Ok(layer)
    }

    /// Compute one value range for the layer from the smallest overview so contrast is stable across tiles.
    async fn scan_value_range(&self) -> Result<Option<(f32, f32)>, BoxError> {
        let mut best: Option<(usize, usize, usize)> = None;
        for (i, ifd) in self.tiff.ifds().iter().enumerate() {
            if let Some(tw) = ifd.tile_width() {
                let area = (ifd.image_width() as usize) * (ifd.image_height() as usize);
                if best.map_or(true, |b| area < b.0) {
                    best = Some((area, i, tw as usize));
                }
            }
        }
        let Some((_, idx, tile_w)) = best else { return Ok(None) };
        let ifd = &self.tiff.ifds()[idx];
        let tile_h = ifd.tile_height().unwrap_or(256) as usize;
        let cols = (ifd.image_width() as usize).div_ceil(tile_w);
        let rows = (ifd.image_height() as usize).div_ceil(tile_h);
        let mut coords = Vec::new();
        for ty in 0..rows {
            for tx in 0..cols {
                if coords.len() >= 16 {
                    break;
                }
                coords.push((tx, ty));
            }
        }
        let planar = ifd.planar_configuration() == PlanarConfiguration::Planar;
        let tiles = ifd.fetch_tiles(&coords, self.reader.as_ref()).await?;
        let (mut vmin, mut vmax) = (f32::MAX, f32::MIN);
        for tile in tiles {
            let array = tile.decode(&Default::default())?;
            let tile = normalize_tile(array, planar)?;
            for px in tile.pixels.chunks_exact(tile.bands) {
                if self.nodata.is_some_and(|nd| {
                    let nd = nd as f32;
                    px.iter().all(|v| (*v - nd).abs() < 1e-6)
                }) {
                    continue;
                }
                for c in 0..3 {
                    let v = px[channel(px.len(), c)];
                    if v.is_finite() {
                        vmin = vmin.min(v);
                        vmax = vmax.max(v);
                    }
                }
            }
        }
        if vmin > vmax {
            return Ok(None);
        }
        if (vmax - vmin).abs() < f32::EPSILON {
            vmax = vmin + 1.0;
        }
        Ok(Some((vmin, vmax)))
    }

    pub fn epsg(&self) -> u16 {
        self.epsg
    }

    pub fn bounds_lonlat(&self) -> Option<[f64; 4]> {
        let corners = [(0.0, 0.0), (self.base_w as f64, 0.0), (self.base_w as f64, self.base_h as f64), (0.0, self.base_h as f64)];
        let mut min_lon = f64::MAX;
        let mut min_lat = f64::MAX;
        let mut max_lon = f64::MIN;
        let mut max_lat = f64::MIN;
        for (px, py) in corners {
            let (wx, wy) = self.affine.forward(px, py);
            let (lon, lat) = self.crs.to_lonlat(wx, wy).ok()?;
            min_lon = min_lon.min(lon);
            max_lon = max_lon.max(lon);
            min_lat = min_lat.min(lat);
            max_lat = max_lat.max(lat);
        }
        Some([min_lon, min_lat, max_lon, max_lat])
    }

    pub async fn render_xyz(&self, z: u32, x: u32, y: u32) -> Result<RgbaImage, BoxError> {
        if z > 24 {
            return Err("zoom level too high".into());
        }
        let n = (1u64 << z) as f64;
        let mx0 = -crate::crs::WEB_MERC_MAX + WORLD * x as f64 / n;
        let mx1 = -crate::crs::WEB_MERC_MAX + WORLD * (x as f64 + 1.0) / n;
        let my1 = crate::crs::WEB_MERC_MAX - WORLD * y as f64 / n;
        let my0 = crate::crs::WEB_MERC_MAX - WORLD * (y as f64 + 1.0) / n;

        let size = TILE_SIZE as usize;
        // Base image pixel coordinate of each output pixel center.
        let mut base_coords: Vec<(f64, f64)> = Vec::with_capacity(size * size);
        if self.epsg == 4326 {
            // EPSG:4326 is separable: lon depends only on x, lat only on y.
            let lons: Vec<f64> = (0..size)
                .map(|ox| {
                    let tx = mx0 + (ox as f64 + 0.5) / size as f64 * (mx1 - mx0);
                    crate::crs::merc_to_lonlat(tx, 0.0).0
                })
                .collect();
            for oy in 0..size {
                let ty = my1 - (oy as f64 + 0.5) / size as f64 * (my1 - my0);
                let lat = crate::crs::merc_to_lonlat(0.0, ty).1;
                for &lon in &lons {
                    base_coords.push(self.affine.inverse(lon, lat));
                }
            }
        } else {
            let mut merc_pts = Vec::with_capacity(size * size);
            for oy in 0..size {
                let ty = my1 - (oy as f64 + 0.5) / size as f64 * (my1 - my0);
                for ox in 0..size {
                    let tx = mx0 + (ox as f64 + 0.5) / size as f64 * (mx1 - mx0);
                    merc_pts.push((tx, ty));
                }
            }
            self.crs.from_mercator_batch(&mut merc_pts);
            for &(sx, sy) in &merc_pts {
                base_coords.push(self.affine.inverse(sx, sy));
            }
        }

        // Select overview IFD matching the output resolution.
        let ifds: Vec<(usize, usize, usize, bool)> = self
            .tiff
            .ifds()
            .iter()
            .enumerate()
            .filter_map(|(i, ifd)| {
                ifd.tile_width()?;
                Some((
                    i,
                    ifd.image_width() as usize,
                    ifd.image_height() as usize,
                    i == 0,
                ))
            })
            .collect();
        let (mut min_bx, mut max_bx, mut min_by, mut max_by) =
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for &(bx, by) in &base_coords {
            if bx.is_finite() && by.is_finite() {
                min_bx = min_bx.min(bx);
                max_bx = max_bx.max(bx);
                min_by = min_by.min(by);
                max_by = max_by.max(by);
            }
        }
        if min_bx > max_bx {
            return Ok(RgbaImage::new(TILE_SIZE, TILE_SIZE));
        }
        let span_x = (max_bx - min_bx).max(0.0);
        let span_y = (max_by - min_by).max(0.0);
        let frac = (span_x / self.base_w as f64).max(span_y / self.base_h as f64);
        let desired_w = if frac > 0.0 { (size as f64 / frac).max(1.0) } else { self.base_w as f64 };
        let chosen = ifds
            .iter()
            .filter(|c| c.1 as f64 >= desired_w)
            .min_by_key(|c| c.1)
            .or_else(|| ifds.iter().max_by_key(|c| c.1))
            .copied()
            .ok_or("TIFF has no tiled IFD")?;
        let (ifd_idx, ifd_w, ifd_h, _) = chosen;
        let scale_x = ifd_w as f64 / self.base_w as f64;
        let scale_y = ifd_h as f64 / self.base_h as f64;

        let ifd = &self.tiff.ifds()[ifd_idx];
        let tile_w = ifd.tile_width().unwrap() as usize;
        let tile_h = ifd.tile_height().unwrap() as usize;
        let planar = ifd.planar_configuration() == PlanarConfiguration::Planar;
        let is_u8 = matches!(ifd.sample_format().first(), Some(SampleFormat::Uint))
            && ifd.bits_per_sample().first() == Some(&8);
        let ifd_nodata = self.nodata;

        // Find which IFD tiles are needed and backfill.
        let (mut tx0, mut ty0, mut tx1, mut ty1) =
            (usize::MAX, usize::MAX, 0usize, 0usize);
        let mut any = false;
        for (ox, oy) in grid(size) {
            let (bx, by) = base_coords[oy * size + ox];
            if !bx.is_finite() || !by.is_finite() {
                continue;
            }
            let (fx0, fy0, fx1, fy1) = footprint(&base_coords, size, ox, oy, scale_x, scale_y);
            if fx1 < 0.0 || fy1 < 0.0 || fx0 > ifd_w as f64 || fy0 > ifd_h as f64 {
                continue;
            }
            let x0 = fx0.floor().max(0.0) as usize;
            let y0 = fy0.floor().max(0.0) as usize;
            let x1 = (fx1.ceil() as usize).min(ifd_w.saturating_sub(1));
            let y1 = (fy1.ceil() as usize).min(ifd_h.saturating_sub(1));
            if x0 > x1 || y0 > y1 {
                continue;
            }
            any = true;
            tx0 = tx0.min(x0 / tile_w);
            ty0 = ty0.min(y0 / tile_h);
            tx1 = tx1.max(x1 / tile_w);
            ty1 = ty1.max(y1 / tile_h);
        }
        let out = RgbaImage::new(TILE_SIZE, TILE_SIZE);
        if !any {
            return Ok(out);
        }

        let mut coords = Vec::new();
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                coords.push((tx, ty));
            }
        }
        let grid_cols = tx1 - tx0 + 1;
        let grid_rows = ty1 - ty0 + 1;
        let mut decoded: Vec<Option<Arc<RawTile>>> =
            (0..grid_cols * grid_rows).map(|_| None).collect();
        let mut missing = Vec::new();
        {
            let cache = self.tile_cache.lock().unwrap_or_else(|e| e.into_inner());
            for &(tx, ty) in &coords {
                let key = (ifd_idx as u32, tx as u32, ty as u32);
                match cache.get(key) {
                    Some(tile) => {
                        decoded[(ty - ty0) * grid_cols + (tx - tx0)] = Some(tile);
                    }
                    None => missing.push((tx, ty)),
                }
            }
        }
        if !missing.is_empty() {
            let tiles = ifd.fetch_tiles(&missing, self.reader.as_ref()).await?;
            let mut fresh = Vec::with_capacity(tiles.len());
            for tile in tiles {
                let (tx, ty) = (tile.x(), tile.y());
                let array = tile.decode(&Default::default())?;
                let raw = Arc::new(normalize_tile(array, planar)?);
                decoded[(ty - ty0) * grid_cols + (tx - tx0)] = Some(Arc::clone(&raw));
                fresh.push(((ifd_idx as u32, tx as u32, ty as u32), raw));
            }
            let mut cache = self.tile_cache.lock().unwrap_or_else(|e| e.into_inner());
            for (key, tile) in fresh {
                cache.insert(key, tile);
            }
        }

        // Value range for non-u8 normalization.
        let (vmin, vmax) = if is_u8 {
            (0.0, 255.0)
        } else if let Some(r) = self.range {
            r
        } else {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for tile in decoded.iter().flatten() {
                for px in tile.pixels.chunks_exact(tile.bands) {
                    if ifd_nodata.is_some_and(|nd| {
                        let nd = nd as f32;
                        px.iter().all(|v| (*v - nd).abs() < 1e-6)
                    }) {
                        continue;
                    }
                    for c in 0..3 {
                        let v = px[channel(px.len(), c)];
                        if v.is_finite() {
                            lo = lo.min(v);
                            hi = hi.max(v);
                        }
                    }
                }
            }
            if lo > hi { (0.0, 1.0) } else if (hi - lo).abs() < f32::EPSILON { (lo, lo + 1.0) } else { (lo, hi) }
        };

        let to_u8 = |v: f32| -> u8 {
            if is_u8 {
                v.round().clamp(0.0, 255.0) as u8
            } else {
                (((v - vmin) / (vmax - vmin)) * 255.0).round().clamp(0.0, 255.0) as u8
            }
        };
        let mut buf = vec![0u8; size * size * 4];
        buf.par_chunks_mut(size * 4).enumerate().for_each(|(oy, row)| {
            for ox in 0..size {
                let (bx, by) = base_coords[oy * size + ox];
                if !bx.is_finite() || !by.is_finite() {
                    continue;
                }
                let (fx0, fy0, fx1, fy1) = footprint(&base_coords, size, ox, oy, scale_x, scale_y);
                let x0 = fx0.floor().max(0.0) as i64;
                let y0 = fy0.floor().max(0.0) as i64;
                let x1 = (fx1.ceil() as i64).min(ifd_w as i64 - 1);
                let y1 = (fy1.ceil() as i64).min(ifd_h as i64 - 1);
                if x0 > x1 || y0 > y1 {
                    continue;
                }
                let step_x = (((x1 - x0 + 1) as usize).div_ceil(8)).max(1) as i64;
                let step_y = (((y1 - y0 + 1) as usize).div_ceil(8)).max(1) as i64;
                let mut sum = [0.0f64; 3];
                let mut count = 0u32;
                let mut iy = y0;
                while iy <= y1 {
                    let mut ix = x0;
                    while ix <= x1 {
                        let tc = (ix as usize) / tile_w;
                        let tr = (iy as usize) / tile_h;
                        if tc >= tx0 && tr >= ty0 && tc <= tx1 && tr <= ty1 {
                            let idx = (tr - ty0) * grid_cols + (tc - tx0);
                            if let Some(tile) = decoded[idx].as_ref() {
                                let lx = ix as usize % tile_w;
                                let ly = iy as usize % tile_h;
                                let i = (ly * tile.width + lx) * tile.bands;
                                if i + tile.bands <= tile.pixels.len() {
                                    for c in 0..3 {
                                        sum[c] += tile.pixels[i + channel(tile.bands, c)] as f64;
                                    }
                                    count += 1;
                                }
                            }
                        }
                        ix += step_x;
                    }
                    iy += step_y;
                }
                if count == 0 {
                    continue;
                }
                let raw = [
                    (sum[0] / count as f64) as f32,
                    (sum[1] / count as f64) as f32,
                    (sum[2] / count as f64) as f32,
                ];
                if let Some(nd) = ifd_nodata {
                    let nd = nd as f32;
                    if (raw[0] - nd).abs() < 1e-6 && (raw[1] - nd).abs() < 1e-6 && (raw[2] - nd).abs() < 1e-6 {
                        continue;
                    }
                }
                let p = ox * 4;
                if self.ramp.is_empty() {
                    row[p] = to_u8(raw[0]);
                    row[p + 1] = to_u8(raw[1]);
                    row[p + 2] = to_u8(raw[2]);
                    row[p + 3] = 255;
                } else {
                    let rgba = ramp_color(&self.ramp, raw[0]);
                    row[p..p + 4].copy_from_slice(&rgba);
                }
            }
        });
        Ok(RgbaImage::from_raw(TILE_SIZE, TILE_SIZE, buf).expect("tile buffer has the right size"))
    }

    /// Sample all source bands over a bbox in EPSG:4326 or EPSG:3857 (nearest neighbour).
    pub async fn sample_bands(
        &self,
        bbox: [f64; 4],
        out_epsg: u16,
        width: u32,
        height: u32,
    ) -> Result<RawBands, BoxError> {
        if width == 0 || height == 0 || width > 2048 || height > 2048 {
            return Err("invalid WIDTH/HEIGHT".into());
        }
        if !bbox.iter().all(|v| v.is_finite()) || bbox[0] >= bbox[2] || bbox[1] >= bbox[3] {
            return Err("invalid BBOX".into());
        }
        let out_w = width as usize;
        let out_h = height as usize;
        let count = out_w * out_h;
        let mut src_pts = Vec::with_capacity(count);
        for oy in 0..out_h {
            let y = bbox[3] - (oy as f64 + 0.5) / out_h as f64 * (bbox[3] - bbox[1]);
            for ox in 0..out_w {
                let x = bbox[0] + (ox as f64 + 0.5) / out_w as f64 * (bbox[2] - bbox[0]);
                src_pts.push(if out_epsg == 3857 { crate::crs::merc_to_lonlat(x, y) } else { (x, y) });
            }
        }
        self.crs.from_lonlat_batch(&mut src_pts);
        let base_coords: Vec<(f64, f64)> = src_pts
            .iter()
            .map(|&(sx, sy)| self.affine.inverse(sx, sy))
            .collect();
        let (mut min_bx, mut max_bx, mut min_by, mut max_by) =
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for &(bx, by) in &base_coords {
            if bx.is_finite() && by.is_finite() {
                min_bx = min_bx.min(bx);
                max_bx = max_bx.max(bx);
                min_by = min_by.min(by);
                max_by = max_by.max(by);
            }
        }
        let fill = self.nodata.unwrap_or(f64::NAN) as f32;
        if min_bx > max_bx || min_by > max_by {
            return Err("bbox does not overlap coverage".into());
        }
        let ifds: Vec<(usize, usize, usize)> = self
            .tiff
            .ifds()
            .iter()
            .enumerate()
            .filter_map(|(i, ifd)| ifd.tile_width().map(|_| (i, ifd.image_width() as usize, ifd.image_height() as usize)))
            .collect();
        let span_x = (max_bx - min_bx).max(0.0);
        let span_y = (max_by - min_by).max(0.0);
        let frac = (span_x / self.base_w as f64).max(span_y / self.base_h as f64);
        let desired_w = if frac > 0.0 { (width as f64 / frac).max(1.0) } else { self.base_w as f64 };
        let (ifd_idx, ifd_w, ifd_h) = ifds
            .iter()
            .filter(|c| c.1 as f64 >= desired_w)
            .min_by_key(|c| c.1)
            .or_else(|| ifds.iter().max_by_key(|c| c.1))
            .copied()
            .ok_or("TIFF has no tiled IFD")?;
        let ifd = &self.tiff.ifds()[ifd_idx];
        let bands = ifd.samples_per_pixel().max(1) as usize;
        let tile_w = ifd.tile_width().unwrap() as usize;
        let tile_h = ifd.tile_height().unwrap_or(256) as usize;
        let planar = ifd.planar_configuration() == PlanarConfiguration::Planar;
        let scale_x = ifd_w as f64 / self.base_w as f64;
        let scale_y = ifd_h as f64 / self.base_h as f64;
        let (mut tx0, mut ty0, mut tx1, mut ty1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        let mut any = false;
        for &(bx, by) in &base_coords {
            if !bx.is_finite() || !by.is_finite() {
                continue;
            }
            let ix = bx * scale_x;
            let iy = by * scale_y;
            if ix < 0.0 || iy < 0.0 || ix >= ifd_w as f64 || iy >= ifd_h as f64 {
                continue;
            }
            let x = ix.floor() as usize;
            let y = iy.floor() as usize;
            any = true;
            tx0 = tx0.min(x / tile_w);
            ty0 = ty0.min(y / tile_h);
            tx1 = tx1.max(x / tile_w);
            ty1 = ty1.max(y / tile_h);
        }
        let mut out = vec![fill; count * bands];
        if !any {
            return Ok(RawBands { width, height, bands, pixels: out, nodata: self.nodata });
        }
        let mut coords = Vec::new();
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                coords.push((tx, ty));
            }
        }
        let grid_cols = tx1 - tx0 + 1;
        let grid_rows = ty1 - ty0 + 1;
        let mut decoded: Vec<Option<Arc<RawTile>>> = (0..grid_cols * grid_rows).map(|_| None).collect();
        let mut missing = Vec::new();
        {
            let cache = self.tile_cache.lock().unwrap_or_else(|e| e.into_inner());
            for &(tx, ty) in &coords {
                let key = (ifd_idx as u32, tx as u32, ty as u32);
                match cache.get(key) {
                    Some(tile) => decoded[(ty - ty0) * grid_cols + (tx - tx0)] = Some(tile),
                    None => missing.push((tx, ty)),
                }
            }
        }
        if !missing.is_empty() {
            let tiles = ifd.fetch_tiles(&missing, self.reader.as_ref()).await?;
            let mut fresh = Vec::with_capacity(tiles.len());
            for tile in tiles {
                let (tx, ty) = (tile.x(), tile.y());
                let array = tile.decode(&Default::default())?;
                let raw = Arc::new(normalize_tile(array, planar)?);
                decoded[(ty - ty0) * grid_cols + (tx - tx0)] = Some(Arc::clone(&raw));
                fresh.push(((ifd_idx as u32, tx as u32, ty as u32), raw));
            }
            let mut cache = self.tile_cache.lock().unwrap_or_else(|e| e.into_inner());
            for (key, tile) in fresh {
                cache.insert(key, tile);
            }
        }
        for (i, &(bx, by)) in base_coords.iter().enumerate() {
            if !bx.is_finite() || !by.is_finite() {
                continue;
            }
            let ix = bx * scale_x;
            let iy = by * scale_y;
            if ix < 0.0 || iy < 0.0 || ix >= ifd_w as f64 || iy >= ifd_h as f64 {
                continue;
            }
            let x = ix.floor() as usize;
            let y = iy.floor() as usize;
            let tx = x / tile_w;
            let ty = y / tile_h;
            let Some(tile) = decoded[(ty - ty0) * grid_cols + (tx - tx0)].as_ref() else {
                continue;
            };
            let lx = x % tile_w;
            let ly = y % tile_h;
            let src = (ly * tile.width + lx) * tile.bands;
            if src + tile.bands > tile.pixels.len() {
                continue;
            }
            let dst = i * bands;
            for b in 0..bands.min(tile.bands) {
                out[dst + b] = tile.pixels[src + b];
            }
        }
        Ok(RawBands { width, height, bands, pixels: out, nodata: self.nodata })
    }
}

fn channel(bands: usize, c: usize) -> usize {
    if bands <= 1 { 0 } else { c.min(bands - 1) }
}

pub(crate) struct RawBands {
    pub width: u32,
    pub height: u32,
    pub bands: usize,
    pub pixels: Vec<f32>,
    pub nodata: Option<f64>,
}

fn ramp_color(ramp: &[(f32, [u8; 4])], value: f32) -> [u8; 4] {
    if ramp.is_empty() {
        return [0, 0, 0, 255];
    }
    if value <= ramp[0].0 {
        return ramp[0].1;
    }
    let last = ramp[ramp.len() - 1];
    if value >= last.0 {
        return last.1;
    }
    for pair in ramp.windows(2) {
        let (v0, c0) = pair[0];
        let (v1, c1) = pair[1];
        if value >= v0 && value <= v1 {
            let t = if v1.is_infinite() {
                1.0
            } else if (v1 - v0).abs() < f32::EPSILON {
                0.0
            } else {
                (value - v0) / (v1 - v0)
            };
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8;
            return [mix(c0[0], c1[0]), mix(c0[1], c1[1]), mix(c0[2], c1[2]), mix(c0[3], c1[3])];
        }
    }
    last.1
}

fn grid(size: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..size).flat_map(move |oy| (0..size).map(move |ox| (ox, oy)))
}

/// Output pixel footprint in chosen IFD pixel coordinates (x0, y0, x1, y1).
fn footprint(
    base: &[(f64, f64)],
    size: usize,
    ox: usize,
    oy: usize,
    sx: f64,
    sy: f64,
) -> (f64, f64, f64, f64) {
    let (bx, by) = base[oy * size + ox];
    let get = |x: usize, y: usize| -> (f64, f64) {
        let p = base[y * size + x];
        if p.0.is_finite() && p.1.is_finite() { p } else { (bx, by) }
    };
    let left = if ox > 0 { get(ox - 1, oy) } else { get(ox, oy) };
    let right = if ox + 1 < size { get(ox + 1, oy) } else { (bx + (bx - left.0), by + (by - left.1)) };
    let up = if oy > 0 { get(ox, oy - 1) } else { get(ox, oy) };
    let down = if oy + 1 < size { get(ox, oy + 1) } else { (bx + (bx - up.0), by + (by - up.1)) };
    let hw = ((right.0 - left.0).abs() * 0.5).max(0.25);
    let hh = ((down.1 - up.1).abs() * 0.5).max(0.25);
    (
        (bx - hw) * sx,
        (by - hh) * sy,
        (bx + hw) * sx,
        (by + hh) * sy,
    )
}

fn affine_from(ifd: &async_tiff::ImageFileDirectory) -> Result<Affine, BoxError> {
    if let (Some(tp), Some(sc)) = (ifd.model_tiepoint(), ifd.model_pixel_scale()) {
        if tp.len() >= 6 && sc.len() >= 2 {
            return Ok(Affine {
                x0: tp[3] - tp[0] * sc[0],
                dxdx: sc[0],
                dxdy: 0.0,
                y0: tp[4] + tp[1] * sc[1],
                dydx: 0.0,
                dydy: -sc[1],
            });
        }
    }
    if let Some(m) = ifd.model_transformation() {
        if m.len() >= 8 {
            return Ok(Affine {
                x0: m[3],
                dxdx: m[0],
                dxdy: m[1],
                y0: m[7],
                dydx: m[4],
                dydy: m[5],
            });
        }
    }
    Err("missing georeferencing (ModelTiepoint/ModelPixelScale or ModelTransformation)".into())
}

pub(crate) struct RawTile {
    width: usize,
    bands: usize,
    pixels: Vec<f32>,
}

impl RawTile {
    pub(crate) fn byte_len(&self) -> usize {
        self.pixels.len() * std::mem::size_of::<f32>() + std::mem::size_of::<Self>()
    }
}

/// Normalize a decoded tile into interleaved f32, keeping every source band.
fn normalize_tile(array: async_tiff::Array, planar: bool) -> Result<RawTile, BoxError> {
    let shape = array.shape();
    let values: Vec<f32> = match array.data() {
        TypedArray::Bool(v) => v.iter().map(|&x| if x { 1.0 } else { 0.0 }).collect(),
        TypedArray::UInt8(v) => v.iter().map(|&x| x as f32).collect(),
        TypedArray::UInt16(v) => v.iter().map(|&x| x as f32).collect(),
        TypedArray::UInt32(v) => v.iter().map(|&x| x as f32).collect(),
        TypedArray::UInt64(v) => v.iter().map(|&x| x as f32).collect(),
        TypedArray::Int8(v) => v.iter().map(|&x| x as f32).collect(),
        TypedArray::Int16(v) => v.iter().map(|&x| x as f32).collect(),
        TypedArray::Int32(v) => v.iter().map(|&x| x as f32).collect(),
        TypedArray::Int64(v) => v.iter().map(|&x| x as f32).collect(),
        TypedArray::Float32(v) => v.clone(),
        TypedArray::Float64(v) => v.iter().map(|&x| x as f32).collect(),
    };
    let (w, h, bands, planar) = if planar {
        (shape[2], shape[1], shape[0].max(1), true)
    } else {
        (shape[1], shape[0], shape[2].max(1), false)
    };
    let mut pixels = Vec::with_capacity(w * h * bands);
    for i in 0..w * h {
        for c in 0..bands {
            let v = if planar {
                values[c * w * h + i]
            } else {
                values[i * bands + c]
            };
            pixels.push(v);
        }
    }
    Ok(RawTile { width: w, bands, pixels })
}
