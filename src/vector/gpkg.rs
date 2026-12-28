use std::path::Path;
use std::sync::Mutex;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};
use serde_json::{Map, Value};

use crate::config::BoxError;
use super::{Geom, RawFeature};

pub(super) struct GpkgSource {
    conn: Mutex<Connection>,
    table: String,
    geom_col: String,
    cols: Vec<String>,
    epsg: u16,
    rtree: Option<String>,
    count: usize,
    schema: Vec<(String, &'static str)>,
    bounds_src: Option<[f64; 4]>,
}

impl GpkgSource {
    pub(super) fn open(path: &Path) -> Result<Self, BoxError> {
        if !path.exists() {
            return Err(format!("{}: file not found", path.display()).into());
        }
        let conn = Connection::open(path)?;
        let (table, srs_id, bounds_src): (String, i32, Option<[f64; 4]>) = conn
            .query_row(
                "SELECT table_name, srs_id, min_x, min_y, max_x, max_y \
                 FROM gpkg_contents WHERE data_type = 'features' LIMIT 1",
                [],
                |row| {
                    let min_x: Option<f64> = row.get(2)?;
                    let min_y: Option<f64> = row.get(3)?;
                    let max_x: Option<f64> = row.get(4)?;
                    let max_y: Option<f64> = row.get(5)?;
                    let bbox = match (min_x, min_y, max_x, max_y) {
                        (Some(a), Some(b), Some(c), Some(d)) => Some([a, b, c, d]),
                        _ => None,
                    };
                    Ok((row.get(0)?, row.get(1)?, bbox))
                },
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
        let cols: Vec<String> = conn
            .prepare(&format!("PRAGMA table_info({})", quote(&table)))?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        if cols.is_empty() {
            return Err(format!("{}: table {table:?} has no columns", path.display()).into());
        }
        let schema = conn
            .prepare(&format!("PRAGMA table_info({})", quote(&table)))?
            .query_map([], |row| Ok((row.get::<_, String>(1)?, row.get::<_, String>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|(name, _)| name != &geom_col)
            .map(|(name, decl)| (name, xsd_type(&decl)))
            .collect();

        let candidate = format!("rtree_{}_{}", table, geom_col);
        let rtree: Option<String> = conn
            .query_row(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [&candidate],
                |row| row.get(0),
            )
            .ok();
        let geom_q = quote(&geom_col);
        let table_q = quote(&table);
        let count: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM {table_q} WHERE {geom_q} IS NOT NULL"),
            [],
            |row| row.get(0),
        )?;
        let bounds_src = bounds_src.or_else(|| {
            let rtree = rtree.as_ref()?;
            let rq = quote(rtree);
            conn.query_row(
                &format!(
                    "SELECT MIN(minx), MIN(miny), MAX(maxx), MAX(maxy) FROM {rq}"
                ),
                [],
                |row| {
                    let a: Option<f64> = row.get(0)?;
                    let b: Option<f64> = row.get(1)?;
                    let c: Option<f64> = row.get(2)?;
                    let d: Option<f64> = row.get(3)?;
                    Ok(match (a, b, c, d) {
                        (Some(a), Some(b), Some(c), Some(d)) => Some([a, b, c, d]),
                        _ => None,
                    })
                },
            )
            .ok()
            .flatten()
        });
        if rtree.is_none() {
            tracing::warn!(table = %table, "GeoPackage has no R-tree index; per-tile queries will scan the table");
        }
        Ok(Self {
            conn: Mutex::new(conn),
            table,
            geom_col,
            cols,
            epsg,
            rtree,
            count: usize::try_from(count).unwrap_or(0),
            schema,
            bounds_src,
        })
    }

    pub(super) fn epsg(&self) -> u16 {
        self.epsg
    }

    pub(super) fn count(&self) -> usize {
        self.count
    }

    pub(super) fn schema(&self) -> Vec<(String, &'static str)> {
        self.schema.clone()
    }

    pub(super) fn bounds_src(&self) -> Option<[f64; 4]> {
        self.bounds_src
    }

    /// Read features whose R-tree envelope intersects the source-CRS bbox.
    pub(super) fn features_in_bbox(&self, bbox: [f64; 4]) -> Result<Vec<RawFeature>, BoxError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let select_cols = self
            .cols
            .iter()
            .map(|c| quote(c))
            .collect::<Vec<_>>()
            .join(", ");
        let select_cols_t = self
            .cols
            .iter()
            .map(|c| format!("t.{}", quote(c)))
            .collect::<Vec<_>>()
            .join(", ");
        let table_q = quote(&self.table);
        let geom_q = quote(&self.geom_col);
        let mut raw = Vec::new();
        if let Some(rtree) = &self.rtree {
            let rq = quote(rtree);
            let sql = format!(
                "SELECT {select_cols_t} FROM {table_q} t \
                 JOIN {rq} r ON t.rowid = r.id \
                 WHERE t.{geom_q} IS NOT NULL \
                   AND r.maxx >= ?1 AND r.minx <= ?3 \
                   AND r.maxy >= ?2 AND r.miny <= ?4"
            );
            let mut stmt = conn.prepare(&sql)?;
            let mut rows = stmt.query([bbox[0], bbox[1], bbox[2], bbox[3]])?;
            while let Some(row) = rows.next()? {
                if let Some(feature) = row_to_raw(row, &self.cols, &self.geom_col)? {
                    raw.push(feature);
                }
            }
        } else {
            let sql = format!("SELECT {select_cols} FROM {table_q} WHERE {geom_q} IS NOT NULL");
            let mut stmt = conn.prepare(&sql)?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                if let Some(feature) = row_to_raw(row, &self.cols, &self.geom_col)? {
                    raw.push(feature);
                }
            }
        }
        Ok(raw)
    }

    pub(super) fn has_rtree(&self) -> bool {
        self.rtree.is_some()
    }

    /// Count and read one page of features intersecting a source-CRS bbox.
    pub(super) fn page_bbox(
        &self,
        bbox: [f64; 4],
        offset: usize,
        limit: usize,
    ) -> Result<(usize, Vec<RawFeature>), BoxError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let select_cols_t = self
            .cols
            .iter()
            .map(|c| format!("t.{}", quote(c)))
            .collect::<Vec<_>>()
            .join(", ");
        let table_q = quote(&self.table);
        let geom_q = quote(&self.geom_col);
        let Some(rtree) = &self.rtree else {
            return Ok((0, Vec::new()));
        };
        let rq = quote(rtree);
        let where_sql = format!(
            "t.{geom_q} IS NOT NULL AND r.maxx >= ?1 AND r.minx <= ?3 \
             AND r.maxy >= ?2 AND r.miny <= ?4"
        );
        // Count from the R-tree alone (no table lookup) and avoid ORDER BY, which
        // forces SQLite to materialize/sort every matching row before LIMIT.
        let count: i64 = conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM {rq} WHERE maxx >= ?1 AND minx <= ?3 \
                 AND maxy >= ?2 AND miny <= ?4"
            ),
            [bbox[0], bbox[1], bbox[2], bbox[3]],
            |row| row.get(0),
        )?;
        let sql = format!(
            "SELECT {select_cols_t} FROM {table_q} t JOIN {rq} r ON t.rowid = r.id \
             WHERE {where_sql} LIMIT ?5 OFFSET ?6"
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params![
            bbox[0],
            bbox[1],
            bbox[2],
            bbox[3],
            limit as i64,
            offset as i64,
        ])?;
        let mut raw = Vec::new();
        while let Some(row) = rows.next()? {
            if let Some(feature) = row_to_raw(row, &self.cols, &self.geom_col)? {
                raw.push(feature);
            }
        }
        Ok((usize::try_from(count).unwrap_or(0), raw))
    }

    /// Count all features and read one page for unqualified GetFeature requests.
    pub(super) fn page(&self, offset: usize, limit: usize) -> Result<(usize, Vec<RawFeature>), BoxError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let select_cols = self
            .cols
            .iter()
            .map(|c| quote(c))
            .collect::<Vec<_>>()
            .join(", ");
        let table_q = quote(&self.table);
        let geom_q = quote(&self.geom_col);
        let sql = format!(
            "SELECT {select_cols} FROM {table_q} WHERE {geom_q} IS NOT NULL \
             ORDER BY rowid LIMIT ?1 OFFSET ?2"
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([limit as i64, offset as i64])?;
        let mut raw = Vec::new();
        while let Some(row) = rows.next()? {
            if let Some(feature) = row_to_raw(row, &self.cols, &self.geom_col)? {
                raw.push(feature);
            }
        }
        Ok((self.count, raw))
    }
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn xsd_type(decl: &str) -> &'static str {
    let upper = decl.to_ascii_uppercase();
    if upper.contains("BOOL") {
        "xsd:boolean"
    } else if upper.contains("INT")
        || upper.contains("REAL")
        || upper.contains("DOUB")
        || upper.contains("NUM")
        || upper.contains("DEC")
        || upper.contains("FLOA")
    {
        "xsd:decimal"
    } else {
        "xsd:string"
    }
}

fn row_to_raw(row: &Row, cols: &[String], geom_col: &str) -> Result<Option<RawFeature>, BoxError> {
    let mut properties = Map::new();
    let mut geoms = Vec::new();
    for (idx, col) in cols.iter().enumerate() {
        let value = row.get_ref(idx)?;
        if col == geom_col {
            if let ValueRef::Blob(blob) = value {
                geoms = parse_gpkg_geom(blob)?;
            }
        } else if let Some(value) = value_to_json(value) {
            properties.insert(col.clone(), value);
        }
    }
    Ok((!geoms.is_empty()).then_some(RawFeature { geoms, properties }))
}

fn value_to_json(value: ValueRef) -> Option<Value> {
    Some(match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(v) => Value::from(v),
        ValueRef::Real(v) => serde_json::Number::from_f64(v)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        ValueRef::Text(bytes) => Value::String(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(_) => return None,
    })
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
