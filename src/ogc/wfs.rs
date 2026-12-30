use std::sync::Arc;

use axum::extract::{Path, RawQuery, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};

use crate::config::workspace::Workspace;
use crate::server::AppState;

use super::{kvp, parse_lonlat_bbox, xml_escape};

pub async fn handle(
    State(state): State<Arc<AppState>>,
    Path(ws): Path<String>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let params = kvp(raw_query.as_deref());
    let request = params.get("REQUEST").map(String::as_str).unwrap_or("GetCapabilities");
    let workspace = {
        let registry = state.registry.read().await;
        match registry.get(&ws) {
            Some(ws) => ws.clone(),
            None => return exception(StatusCode::NOT_FOUND, "InvalidParameterValue", "unknown workspace"),
        }
    };
    if !workspace.service_enabled("wfs") {
        return exception(StatusCode::NOT_FOUND, "ServiceNotEnabled", "WFS is disabled for this workspace");
    }
    match request.to_ascii_lowercase().as_str() {
        "getcapabilities" => capabilities(&ws, &workspace, &params),
        "describefeaturetype" => describe_feature_type(&ws, &workspace, &params),
        "getfeature" => get_feature(&ws, &workspace, &params),
        _ => exception(
            StatusCode::BAD_REQUEST,
            "OperationNotSupported",
            &format!("unsupported WFS request {request:?}"),
        ),
    }
}

fn vector_layers<'a>(workspace: &'a Workspace) -> Vec<(&'a String, &'a crate::vector::VectorLayer)> {
    let mut names: Vec<&String> = workspace.layers.keys().collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            workspace
                .layers
                .get(name)
                .and_then(|layer| layer.as_vector().map(|v| (name, v)))
        })
        .collect()
}

fn requested_layer<'a>(
    params: &std::collections::HashMap<String, String>,
    workspace: &'a Workspace,
) -> Result<(&'a str, &'a crate::vector::VectorLayer), String> {
    let raw = params
        .get("TYPENAMES")
        .or_else(|| params.get("TYPENAME"))
        .map(String::as_str)
        .unwrap_or("");
    let name = raw
        .split(',')
        .map(str::trim)
        .find(|s| !s.is_empty())
        .ok_or_else(|| "TYPENAMES/TYPENAME is required".to_string())?;
    let (key, layer) = workspace
        .layers
        .get_key_value(name)
        .ok_or_else(|| format!("unknown feature type {name:?}"))?;
    let vector = layer
        .as_vector()
        .ok_or_else(|| format!("layer {name:?} is not a vector feature type"))?;
    Ok((key.as_str(), vector))
}

fn capabilities(ws: &str, workspace: &Workspace, params: &std::collections::HashMap<String, String>) -> Response {
    let version = params.get("VERSION").map(String::as_str).unwrap_or("2.0.0");
    let mut types = String::new();
    for (name, vector) in vector_layers(workspace) {
        let esc = xml_escape(name);
        let mut bbox = String::new();
        if let Some(b) = vector.bounds_lonlat() {
            bbox = format!(
                "\n      <WGS84BoundingBox><ows:LowerCorner>{} {}</ows:LowerCorner><ows:UpperCorner>{} {}</ows:UpperCorner></WGS84BoundingBox>",
                b[0], b[1], b[2], b[3]
            );
        }
        types.push_str(&format!(
            "\n    <FeatureType>\n      <Name>{esc}</Name>\n      <Title>{esc}</Title>\n      <DefaultCRS>urn:ogc:def:crs:EPSG::4326</DefaultCRS>{bbox}\n    </FeatureType>"
        ));
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<wfs:WFS_Capabilities version=\"{version}\" xmlns:wfs=\"http://www.opengis.net/wfs/2.0\" xmlns:ows=\"http://www.opengis.net/ows/1.1\" xmlns:fes=\"http://www.opengis.net/fes/2.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\n  <ows:ServiceIdentification>\n    <ows:Title>Hayaku WFS — {ws_esc}</ows:Title>\n    <ows:ServiceType>WFS</ows:ServiceType>\n    <ows:ServiceTypeVersion>2.0.0</ows:ServiceTypeVersion>\n    <ows:ServiceTypeVersion>1.1.0</ows:ServiceTypeVersion>\n  </ows:ServiceIdentification>\n  <ows:OperationsMetadata>\n    <ows:Operation name=\"GetCapabilities\"><ows:DCP><ows:HTTP><ows:Get xlink:href=\"/ows/{ws}/wfs\"/></ows:HTTP></ows:DCP></ows:Operation>\n    <ows:Operation name=\"DescribeFeatureType\"><ows:DCP><ows:HTTP><ows:Get xlink:href=\"/ows/{ws}/wfs\"/></ows:HTTP></ows:DCP></ows:Operation>\n    <ows:Operation name=\"GetFeature\"><ows:DCP><ows:HTTP><ows:Get xlink:href=\"/ows/{ws}/wfs\"/></ows:HTTP></ows:DCP></ows:Operation>\n  </ows:OperationsMetadata>\n  <wfs:FeatureTypeList>{types}\n  </wfs:FeatureTypeList>\n</wfs:WFS_Capabilities>\n",
        version = xml_escape(version),
        ws = xml_escape(ws),
        ws_esc = xml_escape(ws),
    );
    xml_response(StatusCode::OK, "application/xml; charset=utf-8", xml)
}

fn describe_feature_type(
    ws: &str,
    workspace: &Workspace,
    params: &std::collections::HashMap<String, String>,
) -> Response {
    let (name, vector) = match requested_layer(params, workspace) {
        Ok(found) => found,
        Err(msg) => return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", &msg),
    };
    let local = xml_name(name);
    let target_ns = xml_escape(&format!("http://hayaku.local/{ws}/{name}"));
    let mut elements = String::new();
    elements.push_str("\n        <xsd:element name=\"geom\" type=\"gml:GeometryPropertyType\" minOccurs=\"0\" maxOccurs=\"1\"/>");
    for (prop, kind) in vector.property_schema() {
        elements.push_str(&format!(
            "\n        <xsd:element name=\"{}\" type=\"{}\" minOccurs=\"0\" maxOccurs=\"1\"/>",
            xml_escape(&xml_name(&prop)),
            kind
        ));
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xsd:schema xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:gml=\"http://www.opengis.net/gml/3.2\" xmlns:f=\"{target_ns}\" targetNamespace=\"{target_ns}\" elementFormDefault=\"qualified\">\n  <xsd:import namespace=\"http://www.opengis.net/gml/3.2\" schemaLocation=\"http://schemas.opengis.net/gml/3.2.1/gml.xsd\"/>\n  <xsd:complexType name=\"{local}Type\">\n    <xsd:complexContent>\n      <xsd:extension base=\"gml:AbstractFeatureType\">\n        <xsd:sequence>{elements}\n        </xsd:sequence>\n      </xsd:extension>\n    </xsd:complexContent>\n  </xsd:complexType>\n  <xsd:element name=\"{local}\" type=\"f:{local}Type\" substitutionGroup=\"gml:AbstractFeature\"/>\n</xsd:schema>\n"
    );
    xml_response(StatusCode::OK, "application/xml; charset=utf-8", xml)
}

fn get_feature(
    ws: &str,
    workspace: &Workspace,
    params: &std::collections::HashMap<String, String>,
) -> Response {
    let (name, vector) = match requested_layer(params, workspace) {
        Ok(found) => found,
        Err(msg) => return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", &msg),
    };
    let bbox = match params.get("BBOX").map(String::as_str) {
        Some(raw) => match parse_lonlat_bbox(raw) {
            Some(b) => Some(b),
            None => {
                return exception(
                    StatusCode::BAD_REQUEST,
                    "InvalidParameterValue",
                    "BBOX must be minLon,minLat,maxLon,maxLat",
                );
            }
        },
        None => None,
    };
    let count = params
        .get("COUNT")
        .or_else(|| params.get("MAXFEATURES"))
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1000)
        .min(5000);
    let start = params
        .get("STARTINDEX")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let (matched, features) = vector.feature_collection(bbox, start, count);
    let output = params
        .get("OUTPUTFORMAT")
        .map(String::as_str)
        .unwrap_or("application/gml+xml; version=3.2");
    let output_lower = output.to_ascii_lowercase();
    if output_lower.contains("csv") {
        let csv = vector.features_csv(&features);
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
                (header::CONTENT_DISPOSITION, "inline".to_string()),
            ],
            csv,
        )
            .into_response();
    }
    if output_lower.contains("json") {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/geo+json; charset=utf-8".to_string()),
                (header::CONTENT_DISPOSITION, "inline".to_string()),
            ],
            json!({
                "type": "FeatureCollection",
                "numberMatched": matched,
                "numberReturned": features.len(),
                "features": features,
            })
            .to_string(),
        )
            .into_response();
    }
    let local = xml_name(name);
    let namespace = format!("http://hayaku.local/{ws}/{}", xml_escape(name));
    let mut members = String::new();
    for (idx, feature) in features.iter().enumerate() {
        let id = feature
            .get("id")
            .map(value_text)
            .unwrap_or_else(|| (start + idx + 1).to_string());
        members.push_str(&format!(
            "\n  <wfs:member><f:{} gml:id=\"{}.{}\">",
            local,
            local,
            xml_escape(&id)
        ));
        if let Some(props) = feature.get("properties").and_then(Value::as_object) {
            for (key, value) in props {
                if value.is_null() {
                    continue;
                }
                members.push_str(&format!(
                    "\n    <f:{}>{}</f:{}>",
                    xml_name(key),
                    xml_escape(&value_text(value)),
                    xml_name(key)
                ));
            }
        }
        if let Some(geom) = feature.get("geometry") {
            members.push_str("\n    <f:geom>");
            members.push_str(&gml_geometry(geom));
            members.push_str("</f:geom>");
        }
        members.push_str(&format!("\n  </f:{}></wfs:member>", local));
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<wfs:FeatureCollection xmlns:wfs=\"http://www.opengis.net/wfs/2.0\" xmlns:gml=\"http://www.opengis.net/gml/3.2\" xmlns:f=\"{}\" numberMatched=\"{}\" numberReturned=\"{}\">{}\n</wfs:FeatureCollection>\n",
        xml_escape(&namespace),
        matched,
        features.len(),
        members
    );
    xml_response(StatusCode::OK, "application/xml; charset=utf-8", xml)
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn xml_name(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

fn pair(value: &Value) -> (f64, f64) {
    let arr = value.as_array();
    let x = arr.and_then(|a| a.first()).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let y = arr.and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
    (x, y)
}

fn pos_list(value: &Value) -> String {
    value
        .as_array()
        .map(|pts| {
            pts.iter()
                .map(|p| {
                    let (x, y) = pair(p);
                    format!("{x} {y}")
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

fn gml_geometry(geom: &Value) -> String {
    let kind = geom.get("type").and_then(Value::as_str).unwrap_or("");
    let coords = geom.get("coordinates").unwrap_or(&Value::Null);
    match kind {
        "Point" => {
            let (x, y) = pair(coords);
            format!("<gml:Point srsName=\"EPSG:4326\"><gml:pos>{x} {y}</gml:pos></gml:Point>")
        }
        "MultiPoint" => {
            let items = coords
                .as_array()
                .map(|pts| {
                    pts.iter()
                        .map(|p| {
                            let (x, y) = pair(p);
                            format!("<gml:pointMember><gml:Point srsName=\"EPSG:4326\"><gml:pos>{x} {y}</gml:pos></gml:Point></gml:pointMember>")
                        })
                        .collect::<Vec<_>>()
                        .join("")
                })
                .unwrap_or_default();
            format!("<gml:MultiPoint>{items}</gml:MultiPoint>")
        }
        "LineString" => format!(
            "<gml:LineString srsName=\"EPSG:4326\"><gml:posList>{}</gml:posList></gml:LineString>",
            pos_list(coords)
        ),
        "MultiLineString" => {
            let items = coords
                .as_array()
                .map(|lines| {
                    lines
                        .iter()
                        .map(|line| {
                            format!("<gml:curveMember><gml:LineString srsName=\"EPSG:4326\"><gml:posList>{}</gml:posList></gml:LineString></gml:curveMember>", pos_list(line))
                        })
                        .collect::<Vec<_>>()
                        .join("")
                })
                .unwrap_or_default();
            format!("<gml:MultiCurve>{items}</gml:MultiCurve>")
        }
        "Polygon" => gml_polygon(coords),
        "MultiPolygon" => {
            let items = coords
                .as_array()
                .map(|polys| {
                    polys
                        .iter()
                        .map(|poly| format!("<gml:surfaceMember>{}</gml:surfaceMember>", gml_polygon(poly)))
                        .collect::<Vec<_>>()
                        .join("")
                })
                .unwrap_or_default();
            format!("<gml:MultiSurface>{items}</gml:MultiSurface>")
        }
        "GeometryCollection" => {
            let items = geom
                .get("geometries")
                .and_then(Value::as_array)
                .map(|gs| gs.iter().map(gml_geometry).collect::<Vec<_>>().join(""))
                .unwrap_or_default();
            format!("<gml:MultiGeometry>{items}</gml:MultiGeometry>")
        }
        _ => String::new(),
    }
}

fn gml_polygon(rings: &Value) -> String {
    let mut out = String::from("<gml:Polygon srsName=\"EPSG:4326\">");
    if let Some(rings) = rings.as_array() {
        for (idx, ring) in rings.iter().enumerate() {
            let tag = if idx == 0 { "exterior" } else { "interior" };
            out.push_str(&format!(
                "<gml:{tag}><gml:LinearRing><gml:posList>{}</gml:posList></gml:LinearRing></gml:{tag}>",
                pos_list(ring)
            ));
        }
    }
    out.push_str("</gml:Polygon>");
    out
}

fn exception(status: StatusCode, code: &str, message: &str) -> Response {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ows:ExceptionReport xmlns:ows=\"http://www.opengis.net/ows/1.1\" version=\"2.0.0\"><ows:Exception exceptionCode=\"{}\"><ows:ExceptionText>{}</ows:ExceptionText></ows:Exception></ows:ExceptionReport>",
        xml_escape(code),
        xml_escape(message)
    );
    xml_response(status, "application/xml; charset=utf-8", xml)
}

fn xml_response(status: StatusCode, content_type: &'static str, xml: String) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (header::CONTENT_DISPOSITION, "inline".to_string()),
        ],
        xml,
    )
        .into_response()
}
