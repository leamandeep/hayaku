use std::f64::consts::PI;

use proj4rs::adaptors::transform_vertex_2d;
use proj4rs::Proj;

use crate::config::BoxError;

pub const WEB_MERC_MAX: f64 = 20037508.342789244;

pub fn merc_to_lonlat(x: f64, y: f64) -> (f64, f64) {
    let lon = x / WEB_MERC_MAX * 180.0;
    let lat = (2.0 * (y / WEB_MERC_MAX * PI).exp().atan() - PI / 2.0).to_degrees();
    (lon, lat)
}

pub fn lonlat_to_merc(lon: f64, lat: f64) -> (f64, f64) {
    let lat = lat.clamp(-85.05112878, 85.05112878).to_radians();
    let x = lon * WEB_MERC_MAX / 180.0;
    let y = WEB_MERC_MAX * (lat.tan() + 1.0 / lat.cos()).ln() / PI;
    (x, y)
}

pub struct Crs {
    epsg: u16,
    src: Proj,
    merc: Proj,
    wgs: Proj,
}

impl Crs {
    pub fn from_epsg(epsg: u16) -> Result<Self, BoxError> {
        let src = Proj::from_epsg_code(epsg)
            .map_err(|e| format!("unsupported CRS EPSG:{epsg}: {e}"))?;
        let merc = Proj::from_epsg_code(3857)?;
        let wgs = Proj::from_epsg_code(4326)?;
        Ok(Self { epsg, src, merc, wgs })
    }

    pub fn epsg(&self) -> u16 {
        self.epsg
    }

    pub fn to_mercator(&self, x: f64, y: f64) -> Result<(f64, f64), BoxError> {
        match self.epsg {
            4326 => Ok(lonlat_to_merc(x, y)),
            3857 => Ok((x, y)),
            _ => self.run(&self.src, &self.merc, (x, y)),
        }
    }

    /// Batch version of `from_mercator`; failed points become NaN.
    pub fn from_mercator_batch(&self, pts: &mut [(f64, f64)]) {
        match self.epsg {
            4326 => {
                for p in pts.iter_mut() {
                    *p = merc_to_lonlat(p.0, p.1);
                }
            }
            3857 => {}
            _ => {
                let source_is_latlong = self.src.is_latlong();
                let original = pts.to_vec();
                if proj4rs::transform::transform(&self.merc, &self.src, pts).is_err() {
                    for (slot, orig) in pts.iter_mut().zip(original) {
                        *slot = self
                            .run(&self.merc, &self.src, orig)
                            .unwrap_or((f64::NAN, f64::NAN));
                    }
                } else if source_is_latlong {
                    for p in pts.iter_mut() {
                        *p = (p.0.to_degrees(), p.1.to_degrees());
                    }
                }
            }
        }
    }

    /// Batch convert lon/lat degrees into this CRS; failed points become NaN.
    pub fn from_lonlat_batch(&self, pts: &mut [(f64, f64)]) {
        match self.epsg {
            4326 => {}
            3857 => {
                for p in pts.iter_mut() {
                    *p = lonlat_to_merc(p.0, p.1);
                }
            }
            _ => {
                let source_is_latlong = self.src.is_latlong();
                let original = pts.to_vec();
                if proj4rs::transform::transform(&self.wgs, &self.src, pts).is_err() {
                    for (slot, orig) in pts.iter_mut().zip(original) {
                        *slot = self
                            .run(&self.wgs, &self.src, orig)
                            .unwrap_or((f64::NAN, f64::NAN));
                    }
                } else if source_is_latlong {
                    for p in pts.iter_mut() {
                        *p = (p.0.to_degrees(), p.1.to_degrees());
                    }
                }
            }
        }
    }

    pub fn to_lonlat(&self, x: f64, y: f64) -> Result<(f64, f64), BoxError> {
        match self.epsg {
            4326 => Ok((x, y)),
            3857 => Ok(merc_to_lonlat(x, y)),
            _ => self.run(&self.src, &self.wgs, (x, y)),
        }
    }

    fn run(&self, src: &Proj, dst: &Proj, p: (f64, f64)) -> Result<(f64, f64), BoxError> {
        let p = if src.is_latlong() {
            (p.0.to_radians(), p.1.to_radians())
        } else {
            p
        };
        let (x, y) = transform_vertex_2d(src, dst, p)?;
        let (x, y) = if dst.is_latlong() {
            (x.to_degrees(), y.to_degrees())
        } else {
            (x, y)
        };
        Ok((x, y))
    }
}
