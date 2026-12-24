use std::path::Path;

use crate::config::BoxError;
use super::Geom;

pub(super) fn load(path: &Path) -> Result<Vec<Geom>, BoxError> {
    let text = std::fs::read_to_string(path)?;
    let gj: geojson::GeoJson = text.parse()?;
    let mut raw = Vec::new();
    match gj {
        geojson::GeoJson::FeatureCollection(fc) => {
            for feature in fc.features {
                if let Some(geom) = feature.geometry {
                    geojson_geometry(&geom, &mut raw);
                }
            }
        }
        geojson::GeoJson::Feature(feature) => {
            if let Some(geom) = feature.geometry {
                geojson_geometry(&geom, &mut raw);
            }
        }
        geojson::GeoJson::Geometry(geom) => geojson_geometry(&geom, &mut raw),
    }
    Ok(raw)
}

fn geojson_geometry(geom: &geojson::Geometry, out: &mut Vec<Geom>) {
    use geojson::GeometryValue as V;
    let pos = |p: &geojson::Position| [p[0], p[1]];
    match &geom.value {
        V::Point { coordinates } => out.push(Geom::Points(vec![pos(coordinates)])),
        V::MultiPoint { coordinates } => {
            out.push(Geom::Points(coordinates.iter().map(pos).collect()))
        }
        V::LineString { coordinates } => {
            out.push(Geom::Lines(vec![coordinates.iter().map(pos).collect()]))
        }
        V::MultiLineString { coordinates } => out.push(Geom::Lines(
            coordinates
                .iter()
                .map(|line| line.iter().map(pos).collect())
                .collect(),
        )),
        V::Polygon { coordinates } => out.push(Geom::Polygons(vec![coordinates
            .iter()
            .map(|ring| ring.iter().map(pos).collect())
            .collect()])),
        V::MultiPolygon { coordinates } => out.push(Geom::Polygons(
            coordinates
                .iter()
                .map(|poly| {
                    poly.iter()
                        .map(|ring| ring.iter().map(pos).collect())
                        .collect()
                })
                .collect(),
        )),
        V::GeometryCollection { geometries } => {
            for g in geometries {
                geojson_geometry(g, out);
            }
        }
    }
}
