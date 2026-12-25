use std::path::Path;

use serde_json::Map;

use crate::config::BoxError;
use super::{Geom, RawFeature};

pub(super) fn load(path: &Path) -> Result<Vec<RawFeature>, BoxError> {
    let text = std::fs::read_to_string(path)?;
    let gj: geojson::GeoJson = text.parse()?;
    let mut raw = Vec::new();
    match gj {
        geojson::GeoJson::FeatureCollection(fc) => {
            for feature in fc.features {
                push_feature(feature, &mut raw);
            }
        }
        geojson::GeoJson::Feature(feature) => push_feature(feature, &mut raw),
        geojson::GeoJson::Geometry(geom) => {
            let geoms = geojson_geometry(&geom);
            if !geoms.is_empty() {
                raw.push(RawFeature { geoms, properties: Map::new() });
            }
        }
    }
    Ok(raw)
}

fn push_feature(feature: geojson::Feature, out: &mut Vec<RawFeature>) {
    let Some(geom) = feature.geometry else { return };
    let geoms = geojson_geometry(&geom);
    if geoms.is_empty() {
        return;
    }
    out.push(RawFeature {
        geoms,
        properties: feature.properties.unwrap_or_default(),
    });
}

fn geojson_geometry(geom: &geojson::Geometry) -> Vec<Geom> {
    use geojson::GeometryValue as V;
    let pos = |p: &geojson::Position| [p[0], p[1]];
    match &geom.value {
        V::Point { coordinates } => vec![Geom::Points(vec![pos(coordinates)])],
        V::MultiPoint { coordinates } => {
            vec![Geom::Points(coordinates.iter().map(pos).collect())]
        }
        V::LineString { coordinates } => {
            vec![Geom::Lines(vec![coordinates.iter().map(pos).collect()])]
        }
        V::MultiLineString { coordinates } => vec![Geom::Lines(
            coordinates
                .iter()
                .map(|line| line.iter().map(pos).collect())
                .collect(),
        )],
        V::Polygon { coordinates } => vec![Geom::Polygons(vec![coordinates
            .iter()
            .map(|ring| ring.iter().map(pos).collect())
            .collect()])],
        V::MultiPolygon { coordinates } => vec![Geom::Polygons(
            coordinates
                .iter()
                .map(|poly| {
                    poly.iter()
                        .map(|ring| ring.iter().map(pos).collect())
                        .collect()
                })
                .collect(),
        )],
        V::GeometryCollection { geometries } => {
            let mut out = Vec::new();
            for g in geometries {
                out.extend(geojson_geometry(g));
            }
            out
        }
    }
}
