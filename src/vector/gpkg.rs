use std::path::Path;

use rusqlite::Connection;

use crate::config::BoxError;
use super::Geom;

pub(super) fn load(path: &Path) -> Result<(Vec<Geom>, u16), BoxError> {
    if !path.exists() {
        return Err(format!("{}: file not found", path.display()).into());
    }
    let conn = Connection::open(path)?;
    let (table, srs_id): (String, i32) = conn
        .query_row(
            "SELECT table_name, srs_id FROM gpkg_contents WHERE data_type = 'features' LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| format!("{}: no GeoPackage feature table ({e})", path.display()))?;
    let geom_col: String = conn
        .query_row(
            "SELECT column_name FROM gpkg_geometry_columns WHERE table_name = ?1 LIMIT 1",
            [&table],
            |row| row.get(0),
        )
        .unwrap_or_else(|_| "geom".into());
    let srs_id = if srs_id > 0 {
        srs_id
    } else {
        conn.query_row(
            "SELECT srs_id FROM gpkg_geometry_columns WHERE table_name = ?1 LIMIT 1",
            [&table],
            |row| row.get(0),
        )
        .unwrap_or(4326)
    };
    let epsg = u16::try_from(srs_id).unwrap_or(4326);
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let sql = format!(
        "SELECT {} FROM {} WHERE {} IS NOT NULL",
        quote(&geom_col),
        quote(&table),
        quote(&geom_col)
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| row.get::<_, Vec<u8>>(0))?;
    let mut raw = Vec::new();
    for blob in rows {
        let blob = blob?;
        raw.extend(parse_gpkg_geom(&blob)?);
    }
    Ok((raw, epsg))
}

fn parse_gpkg_geom(blob: &[u8]) -> Result<Vec<Geom>, BoxError> {
    if blob.len() < 8 || &blob[0..2] != b"GP" {
        return Err("invalid GeoPackage geometry blob".into());
    }
    let flags = blob[3];
    if flags & 0x20 != 0 {
        return Err("extended GeoPackage geometry not supported".into());
    }
    if flags & 0x10 != 0 {
        return Ok(Vec::new());
    }
    let env_doubles = match (flags >> 1) & 0x07 {
        0 => 0,
        1 => 4,
        2 | 3 => 6,
        _ => 8,
    };
    let offset = 8 + env_doubles * 8;
    if blob.len() < offset {
        return Err("truncated GeoPackage geometry".into());
    }
    let mut reader = WkbReader { b: &blob[offset..], pos: 0 };
    read_wkb(&mut reader)
}

struct WkbReader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> WkbReader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], BoxError> {
        if self.pos + n > self.b.len() {
            return Err("truncated WKB".into());
        }
        let s = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, BoxError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self, le: bool) -> Result<u32, BoxError> {
        let s = self.take(4)?;
        Ok(if le {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        })
    }
    fn f64(&mut self, le: bool) -> Result<f64, BoxError> {
        let s = self.take(8)?;
        let arr = [s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]];
        Ok(if le { f64::from_le_bytes(arr) } else { f64::from_be_bytes(arr) })
    }
    fn point(&mut self, le: bool, dims: usize) -> Result<[f64; 2], BoxError> {
        let x = self.f64(le)?;
        let y = self.f64(le)?;
        for _ in 2..dims {
            self.f64(le)?;
        }
        Ok([x, y])
    }
    fn point_list(&mut self, le: bool, dims: usize) -> Result<Vec<[f64; 2]>, BoxError> {
        let n = self.u32(le)? as usize;
        let mut pts = Vec::with_capacity(n);
        for _ in 0..n {
            pts.push(self.point(le, dims)?);
        }
        Ok(pts)
    }
}

fn read_wkb(r: &mut WkbReader) -> Result<Vec<Geom>, BoxError> {
    let le = r.u8()? == 1;
    let gtype = r.u32(le)?;
    let base = gtype % 1000;
    let dims = match gtype {
        0..=999 => 2,
        1000..=1999 | 2000..=2999 => 3,
        _ => 4,
    };
    match base {
        1 => Ok(vec![Geom::Points(vec![r.point(le, dims)?])]),
        2 => Ok(vec![Geom::Lines(vec![r.point_list(le, dims)?])]),
        3 => {
            let n = r.u32(le)? as usize;
            let mut rings = Vec::with_capacity(n);
            for _ in 0..n {
                rings.push(r.point_list(le, dims)?);
            }
            Ok(vec![Geom::Polygons(vec![rings])])
        }
        4 | 5 | 6 | 7 => {
            let n = r.u32(le)? as usize;
            let mut out = Vec::new();
            for _ in 0..n {
                let subs = read_wkb(r)?;
                for sub in subs {
                    if out.is_empty() {
                        out.push(sub);
                    } else {
                        out[0].extend(sub);
                    }
                }
            }
            Ok(out)
        }
        other => Err(format!("unsupported WKB geometry type {other}").into()),
    }
}
