use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};

use crate::layer::Layer;
use super::AppState;

pub(super) async fn preview(State(state): State<Arc<AppState>>, Path(ws_name): Path<String>) -> Response {
    let registry = state.registry.read().await;
    let Some(ws) = registry.get(&ws_name) else {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    };
    let js_layers = ws
        .roots
        .iter()
        .map(|(name, layer)| layer_json(name, layer))
        .collect::<Vec<_>>()
        .join(",");
    let html = PREVIEW
        .replace("__WORKSPACE__", &ws.name)
        .replace("__VERSION__", &ws.config_hash.to_string())
        .replace("__LAYERS__", &format!("[{js_layers}]"));
    Html(html).into_response()
}

fn layer_json(name: &str, layer: &Layer) -> String {
    let bounds = match layer.bounds_lonlat() {
        Some(b) if b.iter().all(|v| v.is_finite()) => {
            format!("[{:.6},{:.6},{:.6},{:.6}]", b[0], b[1], b[2], b[3])
        }
        _ => "null".to_string(),
    };
    let children = match layer {
        Layer::Group(children) => children
            .iter()
            .map(|(child_name, child)| layer_json(child_name, child))
            .collect::<Vec<_>>()
            .join(","),
        _ => String::new(),
    };
    format!("{{name:\"{name}\",bounds:{bounds},children:[{children}]}}")
}

const PREVIEW: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>__WORKSPACE__ · Hayaku</title>
<link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/ol@10.11.0/ol.css">
<style>
  html, body, #map { height: 100%; margin: 0; }
  body { font-family: system-ui, sans-serif; }
  #layers { position: absolute; top: 10px; left: 50px; z-index: 1000; background: rgba(255,255,255,.92);
    padding: 8px 12px; border-radius: 6px; box-shadow: 0 1px 4px rgba(0,0,0,.25); font-size: 14px; }
  #layers label { display: block; cursor: pointer; }
  #layers .children { margin-left: 16px; }
  #layers .group > label { font-weight: 600; }
  .empty { color: #777; }
</style>
</head>
<body>
<div id="layers"></div>
<div id="map"></div>
<script type="importmap">
{"imports": {
  "ol": "https://cdn.jsdelivr.net/npm/ol@10.11.0/index.js",
  "ol/": "https://cdn.jsdelivr.net/npm/ol@10.11.0/",
  "ol-mapbox-style": "https://esm.sh/ol-mapbox-style@13.11.0?external=ol",
  "rbush": "https://esm.sh/rbush@4",
  "earcut": "https://esm.sh/earcut@3",
  "pbf": "https://esm.sh/pbf@5.1.2",
  "geotiff": "https://esm.sh/geotiff@3.1.0-beta.0",
  "zarrita": "https://esm.sh/zarrita@0.7.1"
}}
</script>
<script type="module">
import Map from 'ol/Map.js';
import View from 'ol/View.js';
import TileLayer from 'ol/layer/Tile.js';
import XYZ from 'ol/source/XYZ.js';
import LayerGroup from 'ol/layer/Group.js';
import { apply } from 'ol-mapbox-style';
import { transformExtent } from 'ol/proj.js';
import { createEmpty, extend, isEmpty } from 'ol/extent.js';

const workspace = '__WORKSPACE__';
const layers = __LAYERS__;
const map = new Map({ target: 'map', view: new View({ center: [0, 0], zoom: 2 }) });
const base = new LayerGroup();
map.addLayer(base);
apply(base, 'https://tiles.openfreemap.org/styles/positron');

const panel = document.getElementById('layers');
const extent = createEmpty();
const leafLayers = {};

function buildTree(node) {
  if (node.bounds) {
    extend(extent, transformExtent(node.bounds, 'EPSG:4326', 'EPSG:3857'));
  }
  if (!node.children || node.children.length === 0) {
    const layer = new TileLayer({
      source: new XYZ({ url: '/w/' + workspace + '/tiles/' + node.name + '/{z}/{x}/{y}.png?v=__VERSION__', maxZoom: 22 }),
    });
    map.addLayer(layer);
    leafLayers[node.name] = layer;
    const label = document.createElement('label');
    const input = document.createElement('input');
    input.type = 'checkbox';
    input.checked = true;
    input.onchange = () => layer.setVisible(input.checked);
    label.appendChild(input);
    label.appendChild(document.createTextNode(' ' + node.name));
    return { el: label, leaves: [node.name] };
  }
  const leaves = [];
  const childBox = document.createElement('div');
  childBox.className = 'children';
  for (const child of node.children) {
    const result = buildTree(child);
    childBox.appendChild(result.el);
    leaves.push(...result.leaves);
  }
  const wrap = document.createElement('div');
  wrap.className = 'group';
  const label = document.createElement('label');
  const input = document.createElement('input');
  input.type = 'checkbox';
  input.checked = true;
  input.onchange = () => leaves.forEach((name) => leafLayers[name].setVisible(input.checked));
  label.appendChild(input);
  label.appendChild(document.createTextNode(' ' + node.name));
  wrap.appendChild(label);
  wrap.appendChild(childBox);
  return { el: wrap, leaves };
}

for (const node of layers) {
  panel.appendChild(buildTree(node).el);
}
if (!layers.length) {
  const p = document.createElement('div');
  p.className = 'empty';
  p.textContent = 'No layers configured';
  panel.appendChild(p);
}
if (!isEmpty(extent)) {
  map.getView().fit(extent, { padding: [40, 40, 40, 40], maxZoom: 18 });
}
</script>
</body>
</html>
"#;
