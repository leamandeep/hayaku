use std::path::Path;

use serde_json::{Map, Value};
use shapefile::dbase::FieldValue;

use crate::config::BoxError;
use super::{Geom, RawFeature};

pub(super) fn load(path: &Path) -> Result<(Vec<RawFeature>, Option<u16>), BoxError> {
    use shapefile::record::traits::HasXY;
    use shapefile::Shape;
    let mut reader = shapefile::Reader::from_path(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut raw = Vec::new();
    for pair in reader.iter_shapes_and_records() {
        let (shape, record) = pair?;
        let geom = match shape {
            Shape::NullShape => None,
            Shape::Point(p) => Some(Geom::Points(vec![[p.x, p.y]])),
            Shape::PointM(p) => Some(Geom::Points(vec![[p.x, p.y]])),
            Shape::PointZ(p) => Some(Geom::Points(vec![[p.x, p.y]])),
            Shape::Multipoint(m) => Some(Geom::Points(m.points().iter().map(|p| [p.x(), p.y()]).collect())),
            Shape::MultipointM(m) => Some(Geom::Points(m.points().iter().map(|p| [p.x(), p.y()]).collect())),
            Shape::MultipointZ(m) => Some(Geom::Points(m.points().iter().map(|p| [p.x(), p.y()]).collect())),
            Shape::Polyline(l) => Some(Geom::Lines(polyline_to_lines(l.parts()))),
            Shape::PolylineM(l) => Some(Geom::Lines(polyline_to_lines(l.parts()))),
            Shape::PolylineZ(l) => Some(Geom::Lines(polyline_to_lines(l.parts()))),
            Shape::Polygon(p) => Some(Geom::Polygons(vec![rings_to_rings(p.rings())])),
            Shape::PolygonM(p) => Some(Geom::Polygons(vec![rings_to_rings(p.rings())])),
            Shape::PolygonZ(p) => Some(Geom::Polygons(vec![rings_to_rings(p.rings())])),
            Shape::Multipatch(_) => None,
        };
        if let Some(g) = geom {
            let mut properties = Map::new();
            for (name, value) in record {
                if let Some(value) = field_to_json(value) {
                    properties.insert(name, value);
                }
            }
            raw.push(RawFeature {
                geoms: vec![g],
                properties,
            });
        }
    }
    Ok((raw, epsg_from_prj(path)))
}

fn field_to_json(value: FieldValue) -> Option<Value> {
    Some(match value {
        FieldValue::Character(Some(s)) => Value::String(s.trim_end().to_string()),
        FieldValue::Character(None) => Value::Null,
        FieldValue::Numeric(Some(v)) | FieldValue::Double(v) | FieldValue::Currency(v) => {
            serde_json::Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
        }
        FieldValue::Numeric(None) => Value::Null,
        FieldValue::Float(Some(v)) => {
            serde_json::Number::from_f64(v as f64).map(Value::Number).unwrap_or(Value::Null)
        }
        FieldValue::Float(None) => Value::Null,
        FieldValue::Logical(Some(v)) => Value::Bool(v),
        FieldValue::Logical(None) => Value::Null,
        FieldValue::Integer(v) => Value::from(v),
        FieldValue::Date(Some(d)) => Value::String(d.to_string()),
        FieldValue::Date(None) => Value::Null,
        FieldValue::DateTime(v) => Value::from(v.to_unix_timestamp()),
        FieldValue::Memo(s) => Value::String(s),
    })
}

fn polyline_to_lines<P: shapefile::record::traits::HasXY>(parts: &[Vec<P>]) -> Vec<Vec<[f64; 2]>> {
    parts
        .iter()
        .map(|part| part.iter().map(|p| [p.x(), p.y()]).collect())
        .collect()
}

fn rings_to_rings<P: shapefile::record::traits::HasXY>(
    rings: &[shapefile::PolygonRing<P>],
) -> Vec<Vec<[f64; 2]>> {
    rings
        .iter()
        .map(|ring| ring.points().iter().map(|p| [p.x(), p.y()]).collect())
        .collect()
}

fn epsg_from_prj(shp: &Path) -> Option<u16> {
    let wkt = std::fs::read_to_string(shp.with_extension("prj")).ok()?;
    let upper = wkt.to_ascii_uppercase();
    let mut last: Option<u16> = None;
    let mut rest = upper.as_str();
    while let Some(pos) = rest.find("EPSG") {
        let tail = &rest[pos + 4..];
        let digits: String = tail
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(code) = digits.parse::<u16>() {
            last = Some(code);
        }
        rest = tail;
    }
    if last.is_some() {
        return last;
    }
    if upper.contains("WEB_MERCATOR") {
        return Some(3857);
    }
    if upper.contains("GEOGCS") && upper.contains("WGS") {
        return Some(4326);
    }
    None
}
