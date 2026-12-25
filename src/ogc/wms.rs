use std::sync::Arc;

use axum::extract::{Path, RawQuery, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use image::ImageFormat;
use serde_json::json;

use crate::config::workspace::Workspace;
use crate::crs::lonlat_to_merc;
use crate::server::AppState;
use crate::tiles::encode::encode_tile;

use super::{kvp, layer_info, parse_merc_bbox, pixel_to_lonlat, render_merc_bbox, xml_escape};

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
    match request.to_ascii_lowercase().as_str() {
        "getcapabilities" => capabilities(&ws, &workspace),
        "getmap" => get_map(&workspace, &params).await,
        "getfeatureinfo" => get_feature_info(&workspace, &params).await,
        _ => exception(
            StatusCode::BAD_REQUEST,
            "OperationNotSupported",
            &format!("unsupported WMS request {request:?}"),
        ),
    }
}

fn capabilities(ws: &str, workspace: &Workspace) -> Response {
    let mut names: Vec<&String> = workspace.layers.keys().collect();
    names.sort();
    let mut layers = String::new();
    for name in names {
        let layer = &workspace.layers[name];
        let mut bbox = String::new();
        if let Some(b) = layer.bounds_lonlat() {
            let (minx, miny) = lonlat_to_merc(b[0], b[1]);
            let (maxx, maxy) = lonlat_to_merc(b[2], b[3]);
            bbox = format!(
                "\n        <BoundingBox CRS=\"EPSG:3857\" minx=\"{minx:.6}\" miny=\"{miny:.6}\" maxx=\"{maxx:.6}\" maxy=\"{maxy:.6}\"/>\n        <EX_GeographicBoundingBox><westBoundLongitude>{}</westBoundLongitude><eastBoundLongitude>{}</eastBoundLongitude><southBoundLatitude>{}</southBoundLatitude><northBoundLatitude>{}</northBoundLatitude></EX_GeographicBoundingBox>",
                b[0], b[2], b[1], b[3]
            );
        }
        let name = xml_escape(name);
        layers.push_str(&format!(
            "\n      <Layer queryable=\"1\">\n        <Name>{name}</Name>\n        <Title>{name}</Title>\n        <CRS>EPSG:3857</CRS>\n        <CRS>EPSG:4326</CRS>{bbox}\n        <Style><Name>default</Name><Title>Default</Title></Style>\n      </Layer>"
        ));
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<WMS_Capabilities version=\"1.3.0\" xmlns=\"http://www.opengis.net/wms\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\n  <Service>\n    <Name>WMS</Name>\n    <Title>Hayaku WMS — {ws_esc}</Title>\n    <Abstract>Hayaku workspace {ws_esc}</Abstract>\n  </Service>\n  <Capability>\n    <Request>\n      <GetCapabilities><Format>application/vnd.ogc.wms_xml</Format><DCPType><HTTP><Get><OnlineResource xlink:href=\"/ows/{ws}/wms\"/></Get></HTTP></DCPType></GetCapabilities>\n      <GetMap>\n        <Format>image/png</Format>\n        <Format>image/jpeg</Format>\n        <DCPType><HTTP><Get><OnlineResource xlink:href=\"/ows/{ws}/wms\"/></Get></HTTP></DCPType>\n      </GetMap>\n      <GetFeatureInfo>\n        <Format>application/json</Format>\n        <DCPType><HTTP><Get><OnlineResource xlink:href=\"/ows/{ws}/wms\"/></Get></HTTP></DCPType>\n      </GetFeatureInfo>\n    </Request>\n    <Exception><Format>XML</Format></Exception>\n    <Layer>\n      <Name>{ws_esc}</Name>\n      <Title>{ws_esc}</Title>\n      <CRS>EPSG:3857</CRS>\n      <CRS>EPSG:4326</CRS>{layers}\n    </Layer>\n  </Capability>\n</WMS_Capabilities>\n",
        ws = xml_escape(ws),
        ws_esc = xml_escape(ws),
    );
    xml_response(StatusCode::OK, "application/xml; charset=utf-8", xml)
}

async fn get_map(workspace: &Workspace, params: &std::collections::HashMap<String, String>) -> Response {
    let version = params.get("VERSION").map(String::as_str).unwrap_or("1.3.0");
    let layers_param = params.get("LAYERS").map(String::as_str).unwrap_or("");
    let crs = params
        .get("CRS")
        .or_else(|| params.get("SRS"))
        .map(String::as_str)
        .unwrap_or("EPSG:3857");
    let Some(bbox) = params
        .get("BBOX")
        .and_then(|raw| parse_merc_bbox(raw, crs, version))
    else {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "invalid BBOX or CRS");
    };
    let width = params.get("WIDTH").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let height = params.get("HEIGHT").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    if width == 0 || height == 0 || width > 2048 || height > 2048 {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "WIDTH/HEIGHT must be 1..2048");
    }
    let layers: Vec<&str> = layers_param.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if layers.is_empty() {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "LAYERS is required");
    }
    let mut out = image::RgbaImage::new(width, height);
    for name in layers {
        let Some(layer) = workspace.layers.get(name) else {
            return exception(StatusCode::BAD_REQUEST, "LayerNotDefined", &format!("unknown layer {name:?}"));
        };
        match render_merc_bbox(layer.as_ref(), bbox, width, height).await {
            Ok(img) => crate::layer::composite(&mut out, &img),
            Err(err) => return exception(StatusCode::INTERNAL_SERVER_ERROR, "NoApplicableCode", &err.to_string()),
        }
    }
    let format = params.get("FORMAT").map(String::as_str).unwrap_or("image/png");
    let image_format = if format.to_ascii_lowercase().contains("jpeg") || format.to_ascii_lowercase().contains("jpg") {
        ImageFormat::Jpeg
    } else {
        ImageFormat::Png
    };
    match encode_tile(out, image_format) {
        Ok((content_type, bytes)) => (StatusCode::OK, [(header::CONTENT_TYPE, content_type.to_string())], bytes).into_response(),
        Err(err) => exception(StatusCode::INTERNAL_SERVER_ERROR, "NoApplicableCode", &err.to_string()),
    }
}

async fn get_feature_info(workspace: &Workspace, params: &std::collections::HashMap<String, String>) -> Response {
    let version = params.get("VERSION").map(String::as_str).unwrap_or("1.3.0");
    let crs = params
        .get("CRS")
        .or_else(|| params.get("SRS"))
        .map(String::as_str)
        .unwrap_or("EPSG:3857");
    let Some(bbox) = params.get("BBOX").and_then(|raw| parse_merc_bbox(raw, crs, version)) else {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "invalid BBOX or CRS");
    };
    let width = params.get("WIDTH").and_then(|v| v.parse::<u32>().ok()).unwrap_or(256);
    let height = params.get("HEIGHT").and_then(|v| v.parse::<u32>().ok()).unwrap_or(256);
    if width == 0 || height == 0 {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "invalid WIDTH/HEIGHT");
    }
    let px = params
        .get("I")
        .or_else(|| params.get("X"))
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(-1.0);
    let py = params
        .get("J")
        .or_else(|| params.get("Y"))
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(-1.0);
    if px < 0.0 || py < 0.0 || px > width as f64 || py > height as f64 {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "I/J (or X/Y) out of range");
    }
    let (lon, lat) = pixel_to_lonlat(bbox, width, height, px, py);
    let query_layers = params
        .get("QUERY_LAYERS")
        .or_else(|| params.get("LAYERS"))
        .map(String::as_str)
        .unwrap_or("");
    let tolerance = params.get("TOLERANCE").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.01).clamp(0.0, 10.0);
    let mut results = Vec::new();
    for name in query_layers.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some(layer) = workspace.layers.get(name) else {
            continue;
        };
        let info = layer_info(layer.as_ref(), lon, lat, tolerance, 20).await;
        results.push(json!({ "layer": name, "info": info }));
    }
    Json(json!({ "lon": lon, "lat": lat, "results": results })).into_response()
}

fn exception(status: StatusCode, code: &str, message: &str) -> Response {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ServiceExceptionReport version=\"1.3.0\" xmlns=\"http://www.opengis.net/ogc\"><ServiceException code=\"{}\">{}</ServiceException></ServiceExceptionReport>",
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
