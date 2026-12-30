use std::sync::Arc;

use axum::extract::{Path, RawQuery, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use image::ImageFormat;

use crate::config::workspace::Workspace;
use crate::server::AppState;
use crate::tiles::encode::encode_tile;

use super::{kvp, xml_escape, WORLD};

const MAX_ZOOM: u32 = 22;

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
    if !workspace.service_enabled("wmts") {
        return exception(StatusCode::NOT_FOUND, "ServiceNotEnabled", "WMTS is disabled for this workspace");
    }
    match request.to_ascii_lowercase().as_str() {
        "getcapabilities" => capabilities(&ws, &workspace),
        "gettile" => get_tile(&workspace, &params).await,
        _ => exception(
            StatusCode::BAD_REQUEST,
            "OperationNotSupported",
            &format!("unsupported WMTS request {request:?}"),
        ),
    }
}

fn capabilities(ws: &str, workspace: &Workspace) -> Response {
    let mut names: Vec<&String> = workspace.layers.keys().collect();
    names.sort();
    let mut layers = String::new();
    for name in names {
        let name = xml_escape(name);
        layers.push_str(&format!(
            "\n    <Layer>\n      <ows:Title>{name}</ows:Title>\n      <ows:Identifier>{name}</ows:Identifier>\n      <Style isDefault=\"true\"><ows:Identifier>default</ows:Identifier></Style>\n      <Format>image/png</Format>\n      <Format>image/jpeg</Format>\n      <TileMatrixSetLink><TileMatrixSet>WebMercatorQuad</TileMatrixSet></TileMatrixSetLink>\n      <ResourceURL format=\"image/png\" resourceType=\"tile\" template=\"/w/{ws}/tiles/{name}/{{TileMatrix}}/{{TileCol}}/{{TileRow}}.png\"/>\n      <ResourceURL format=\"image/jpeg\" resourceType=\"tile\" template=\"/w/{ws}/tiles/{name}/{{TileMatrix}}/{{TileCol}}/{{TileRow}}.jpg\"/>\n    </Layer>"
        ));
    }
    let mut matrices = String::new();
    for z in 0..=MAX_ZOOM {
        let scale = 559_082_264.7 / 2f64.powi(z as i32);
        let n = 1u32 << z;
        matrices.push_str(&format!(
            "\n      <TileMatrix>\n        <ows:Identifier>{z}</ows:Identifier>\n        <ScaleDenominator>{scale:.6}</ScaleDenominator>\n        <TopLeftCorner>{neg_half} {half}</TopLeftCorner>\n        <TileWidth>256</TileWidth>\n        <TileHeight>256</TileHeight>\n        <MatrixWidth>{n}</MatrixWidth>\n        <MatrixHeight>{n}</MatrixHeight>\n      </TileMatrix>",
            half = WORLD / 2.0,
            neg_half = -(WORLD / 2.0),
        ));
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Capabilities xmlns=\"http://www.opengis.net/wmts/1.0\" xmlns:ows=\"http://www.opengis.net/ows/1.1\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"1.0.0\">\n  <ows:ServiceIdentification>\n    <ows:Title>Hayaku WMTS — {ws_esc}</ows:Title>\n    <ows:ServiceType>OGC WMTS</ows:ServiceType>\n    <ows:ServiceTypeVersion>1.0.0</ows:ServiceTypeVersion>\n  </ows:ServiceIdentification>\n  <ows:OperationsMetadata>\n    <ows:Operation name=\"GetCapabilities\"><ows:DCP><ows:HTTP><ows:Get xlink:href=\"/ows/{ws}/wmts\"/></ows:HTTP></ows:DCP></ows:Operation>\n    <ows:Operation name=\"GetTile\"><ows:DCP><ows:HTTP><ows:Get xlink:href=\"/ows/{ws}/wmts\"/></ows:HTTP></ows:DCP></ows:Operation>\n  </ows:OperationsMetadata>\n  <Contents>{layers}\n    <TileMatrixSet>\n      <ows:Identifier>WebMercatorQuad</ows:Identifier>\n      <ows:SupportedCRS>urn:ogc:def:crs:EPSG::3857</ows:SupportedCRS>\n      <ows:BoundingBox crs=\"urn:ogc:def:crs:EPSG::3857\"><ows:LowerCorner>{neg_half} {neg_half}</ows:LowerCorner><ows:UpperCorner>{half} {half}</ows:UpperCorner></ows:BoundingBox>{matrices}\n    </TileMatrixSet>\n  </Contents>\n  <ServiceMetadataURL xlink:href=\"/ows/{ws}/wmts?SERVICE=WMTS&amp;REQUEST=GetCapabilities\"/>\n</Capabilities>\n",
        ws = xml_escape(ws),
        ws_esc = xml_escape(ws),
        half = WORLD / 2.0,
        neg_half = -(WORLD / 2.0),
    );
    xml_response(StatusCode::OK, "application/xml; charset=utf-8", xml)
}

async fn get_tile(workspace: &Workspace, params: &std::collections::HashMap<String, String>) -> Response {
    let layer_name = params.get("LAYER").map(String::as_str).unwrap_or("");
    let Some(layer) = workspace.layers.get(layer_name) else {
        return exception(StatusCode::BAD_REQUEST, "TileOutOfRange", "unknown LAYER");
    };
    let matrix_raw = params.get("TILEMATRIX").map(String::as_str).unwrap_or("");
    let matrix = matrix_raw.rsplit(':').next().unwrap_or(matrix_raw);
    let Some(z) = matrix.parse::<u32>().ok() else {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "invalid TILEMATRIX");
    };
    if z > 24 {
        return exception(StatusCode::BAD_REQUEST, "TileOutOfRange", "zoom too high");
    }
    let Some(y) = params.get("TILEROW").and_then(|v| v.parse::<u32>().ok()) else {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "invalid TILEROW");
    };
    let Some(x) = params.get("TILECOL").and_then(|v| v.parse::<u32>().ok()) else {
        return exception(StatusCode::BAD_REQUEST, "InvalidParameterValue", "invalid TILECOL");
    };
    let max = 1u32 << z;
    if x >= max || y >= max {
        return exception(StatusCode::BAD_REQUEST, "TileOutOfRange", "tile row/col out of range");
    }
    let format = params.get("FORMAT").map(String::as_str).unwrap_or("image/png").to_ascii_lowercase();
    let (image_format, content_type) = if format.contains("jpeg") || format.contains("jpg") {
        (ImageFormat::Jpeg, "image/jpeg")
    } else {
        (ImageFormat::Png, "image/png")
    };
    let img = match layer.render_xyz(z, x, y).await {
        Ok(img) => img,
        Err(err) => return exception(StatusCode::INTERNAL_SERVER_ERROR, "NoApplicableCode", &err.to_string()),
    };
    match encode_tile(img, image_format) {
        Ok((ct, bytes)) => (StatusCode::OK, [(header::CONTENT_TYPE, ct.to_string())], bytes).into_response(),
        Err(_) => (StatusCode::OK, [(header::CONTENT_TYPE, content_type.to_string())], Vec::new()).into_response(),
    }
}

fn exception(status: StatusCode, code: &str, message: &str) -> Response {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ExceptionReport xmlns=\"http://www.opengis.net/ows/1.1\" version=\"1.0.0\"><Exception exceptionCode=\"{}\">{}</Exception></ExceptionReport>",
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
