use std::sync::Arc;

use axum::extract::{Path, RawQuery, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use image::ImageFormat;

use crate::config::workspace::Workspace;
use crate::layer::Layer;
use crate::server::AppState;
use crate::tiles::encode::encode_tile;

use super::{kvp, parse_merc_bbox, render_merc_bbox, xml_escape};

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
        "describecoverage" => describe_coverage(&workspace, &params),
        "getcoverage" => get_coverage(&workspace, &params).await,
        _ => exception(
            StatusCode::BAD_REQUEST,
            "OperationNotSupported",
            &format!("unsupported WCS request {request:?}"),
        ),
    }
}

fn raster_layers<'a>(workspace: &'a Workspace) -> Vec<(&'a String, &'a Layer)> {
    let mut names: Vec<&String> = workspace.layers.keys().collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            workspace
                .layers
                .get(name)
                .filter(|layer| matches!(layer.as_ref(), Layer::Raster(_)))
                .map(|layer| (name, layer.as_ref()))
        })
        .collect()
}

fn capabilities(ws: &str, workspace: &Workspace) -> Response {
    let mut coverages = String::new();
    for (name, layer) in raster_layers(workspace) {
        let esc = xml_escape(name);
        let mut envelope = String::new();
        if let Some(b) = layer.bounds_lonlat() {
            envelope = format!(
                "\n      <lonLatEnvelope srsName=\"urn:ogc:def:crs:OGC:1.3:CRS84\"><gml:pos>{} {}</gml:pos><gml:pos>{} {}</gml:pos></lonLatEnvelope>",
                b[0], b[1], b[2], b[3]
            );
        }
        coverages.push_str(&format!(
            "\n    <CoverageOfferingBrief><name>{esc}</name><label>{esc}</label>{envelope}</CoverageOfferingBrief>"
        ));
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<WCS_Capabilities version=\"1.0.0\" xmlns=\"http://www.opengis.net/wcs\" xmlns:gml=\"http://www.opengis.net/gml\">\n  <Service><description>Hayaku WCS — {ws_esc}</description><name>WCS</name><label>Hayaku WCS</label></Service>\n  <Capability><Request>\n    <GetCapabilities><DCPType><HTTP><Get><OnlineResource xlink:href=\"/ows/{ws}/wcs\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"/></Get></HTTP></DCPType></GetCapabilities>\n    <DescribeCoverage><DCPType><HTTP><Get><OnlineResource xlink:href=\"/ows/{ws}/wcs\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"/></Get></HTTP></DCPType></DescribeCoverage>\n    <GetCoverage><DCPType><HTTP><Get><OnlineResource xlink:href=\"/ows/{ws}/wcs\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"/></Get></HTTP></DCPType></GetCoverage>\n  </Request></Capability>\n  <ContentMetadata>{coverages}\n  </ContentMetadata>\n</WCS_Capabilities>\n",
        ws = xml_escape(ws),
        ws_esc = xml_escape(ws),
    );
    xml_response(StatusCode::OK, "application/xml; charset=utf-8", xml)
}

fn requested_raster<'a>(
    workspace: &'a Workspace,
    params: &std::collections::HashMap<String, String>,
) -> Result<(&'a String, &'a Layer), String> {
    let name = params
        .get("COVERAGE")
        .map(String::as_str)
        .unwrap_or("")
        .split(',')
        .next()
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        return Err("COVERAGE is required".into());
    }
    let (key, layer) = workspace
        .layers
        .get_key_value(name)
        .ok_or_else(|| format!("unknown coverage {name:?}"))?;
    if !matches!(layer.as_ref(), Layer::Raster(_)) {
        return Err(format!("coverage {name:?} is not a raster layer"));
    }
    Ok((key, layer.as_ref()))
}

fn describe_coverage(workspace: &Workspace, params: &std::collections::HashMap<String, String>) -> Response {
    let (_name, layer) = match requested_raster(workspace, params) {
        Ok(found) => found,
        Err(msg) => return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", &msg),
    };
    let Some(b) = layer.bounds_lonlat() else {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "coverage has no bounds");
    };
    let name = params.get("COVERAGE").cloned().unwrap_or_default();
    let name = xml_escape(name.split(',').next().unwrap_or("").trim());
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<CoverageDescription version=\"1.0.0\" xmlns=\"http://www.opengis.net/wcs\" xmlns:gml=\"http://www.opengis.net/gml\">\n  <CoverageOffering><name>{name}</name><label>{name}</label>\n    <lonLatEnvelope srsName=\"urn:ogc:def:crs:OGC:1.3:CRS84\"><gml:pos>{} {}</gml:pos><gml:pos>{} {}</gml:pos></lonLatEnvelope>\n    <supportedCRS>urn:ogc:def:crs:EPSG::4326</supportedCRS>\n    <supportedCRS>urn:ogc:def:crs:EPSG::3857</supportedCRS>\n    <supportedFormats><format>image/png</format><format>image/jpeg</format></supportedFormats>\n  </CoverageOffering>\n</CoverageDescription>\n",
        b[0], b[1], b[2], b[3]
    );
    xml_response(StatusCode::OK, "application/xml; charset=utf-8", xml)
}

async fn get_coverage(workspace: &Workspace, params: &std::collections::HashMap<String, String>) -> Response {
    let (_name, layer) = match requested_raster(workspace, params) {
        Ok(found) => found,
        Err(msg) => return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", &msg),
    };
    let crs = params.get("CRS").map(String::as_str).unwrap_or("EPSG:4326");
    let Some(bbox) = params
        .get("BBOX")
        .and_then(|raw| parse_merc_bbox(raw, crs, "1.0.0"))
    else {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "invalid BBOX or CRS");
    };
    let width = params.get("WIDTH").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let height = params.get("HEIGHT").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    if width == 0 || height == 0 || width > 2048 || height > 2048 {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "WIDTH/HEIGHT must be 1..2048");
    }
    let img = match render_merc_bbox(layer, bbox, width, height).await {
        Ok(img) => img,
        Err(err) => return exception(StatusCode::INTERNAL_SERVER_ERROR, "NoApplicableCode", &err.to_string()),
    };
    let format = params.get("FORMAT").map(String::as_str).unwrap_or("image/png").to_ascii_lowercase();
    let image_format = if format.contains("jpeg") || format.contains("jpg") {
        ImageFormat::Jpeg
    } else {
        ImageFormat::Png
    };
    match encode_tile(img, image_format) {
        Ok((content_type, bytes)) => (StatusCode::OK, [(header::CONTENT_TYPE, content_type.to_string())], bytes).into_response(),
        Err(err) => exception(StatusCode::INTERNAL_SERVER_ERROR, "NoApplicableCode", &err.to_string()),
    }
}

fn exception(status: StatusCode, code: &str, message: &str) -> Response {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ServiceExceptionReport xmlns=\"http://www.opengis.net/ogc\" version=\"1.0.0\"><ServiceException code=\"{}\">{}</ServiceException></ServiceExceptionReport>",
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
