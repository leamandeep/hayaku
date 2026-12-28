use std::sync::Arc;

use image::RgbaImage;

use crate::config::{BoxError, LayerConfig};
use crate::tiles::RasterLayer;
use crate::vector::VectorLayer;

pub enum Layer {
    Raster(RasterLayer),
    Vector(Arc<VectorLayer>),
    Group(Vec<(String, Arc<Layer>)>),
}

impl Layer {
    pub async fn open(cfg: &LayerConfig, base_dir: &std::path::Path) -> Result<Self, BoxError> {
        if !cfg.layers.is_empty() {
            let mut children = Vec::new();
            for child in &cfg.layers {
                let layer = Box::pin(Layer::open(child, base_dir)).await?;
                children.push((child.name.clone(), Arc::new(layer)));
            }
            return Ok(Self::Group(children));
        }
        let lower = cfg.source.to_ascii_lowercase();
        let is_vector = lower.ends_with(".gpkg")
            || lower.ends_with(".geojson")
            || lower.ends_with(".json")
            || lower.ends_with(".shp");
        if is_vector {
            Ok(Self::Vector(Arc::new(VectorLayer::open(cfg, base_dir)?)))
        } else {
            Ok(Self::Raster(RasterLayer::open(cfg, base_dir).await?))
        }
    }

    pub async fn render_xyz(&self, z: u32, x: u32, y: u32) -> Result<RgbaImage, BoxError> {
        match self {
            Self::Raster(layer) => layer.render_xyz(z, x, y).await,
            Self::Vector(layer) => {
                let layer = Arc::clone(layer);
                tokio::task::spawn_blocking(move || layer.render_xyz(z, x, y))
                    .await
                    .map_err(|e| -> BoxError { format!("vector render task failed: {e}").into() })?
            }
            Self::Group(children) => {
                let mut out = RgbaImage::new(256, 256);
                for (_, child) in children {
                    let tile = Box::pin(child.render_xyz(z, x, y)).await?;
                    composite(&mut out, &tile);
                }
                Ok(out)
            }
        }
    }

    pub fn as_vector(&self) -> Option<&VectorLayer> {
        match self {
            Self::Vector(layer) => Some(layer.as_ref()),
            _ => None,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Raster(_) => "raster",
            Self::Vector(_) => "vector",
            Self::Group(_) => "group",
        }
    }

    pub fn epsg(&self) -> Option<u16> {
        match self {
            Self::Raster(layer) => Some(layer.epsg()),
            Self::Vector(layer) => Some(layer.epsg()),
            Self::Group(_) => None,
        }
    }

    pub fn bounds_lonlat(&self) -> Option<[f64; 4]> {
        match self {
            Self::Raster(layer) => layer.bounds_lonlat(),
            Self::Vector(layer) => layer.bounds_lonlat(),
            Self::Group(children) => {
                let mut out: Option<[f64; 4]> = None;
                for (_, child) in children {
                    let Some(b) = child.bounds_lonlat() else { continue };
                    out = Some(match out {
                        None => b,
                        Some(a) => [
                            a[0].min(b[0]),
                            a[1].min(b[1]),
                            a[2].max(b[2]),
                            a[3].max(b[3]),
                        ],
                    });
                }
                out
            }
        }
    }
}

/// Src-over-dst alpha compositing.
pub(crate) fn composite(dst: &mut RgbaImage, src: &RgbaImage) {
    for (x, y, sp) in src.enumerate_pixels() {
        let sa = sp[3] as f32 / 255.0;
        if sa <= 0.0 {
            continue;
        }
        let dp = dst.get_pixel_mut(x, y);
        let da = dp[3] as f32 / 255.0;
        let oa = sa + da * (1.0 - sa);
        let mix = |s: u8, d: u8| -> u8 {
            ((s as f32 * sa + d as f32 * da * (1.0 - sa)) / oa)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        *dp = image::Rgba([
            mix(sp[0], dp[0]),
            mix(sp[1], dp[1]),
            mix(sp[2], dp[2]),
            (oa * 255.0).round().clamp(0.0, 255.0) as u8,
        ]);
    }
}
