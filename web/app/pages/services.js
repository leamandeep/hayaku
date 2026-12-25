import { api } from '../api.js';
import { pageHeader } from '../ui.js';
import { $, esc } from '../utils.js';

const SERVICES = {
  wms: {
    title: 'WMS',
    full: 'Web Map Service',
    endpoint: (ws) => `/ows/${ws}/wms`,
    capabilities: (ws) => `/ows/${ws}/wms?SERVICE=WMS&REQUEST=GetCapabilities`,
    requests: [
      ['GetCapabilities', 'WMS 1.3.0 capabilities XML'],
      ['GetMap', 'Render layers over BBOX into PNG/JPEG (up to 2048×2048)'],
      ['GetFeatureInfo', 'Query vector features or raster pixel at I/J'],
    ],
    example: (ws) => `/ows/${ws}/wms?SERVICE=WMS&REQUEST=GetMap&VERSION=1.3.0&LAYERS=<layer>&STYLES=&CRS=EPSG:3857&BBOX=-20037508,-20037508,20037508,20037508&WIDTH=512&HEIGHT=512&FORMAT=image/png`,
  },
  wmts: {
    title: 'WMTS',
    full: 'Web Map Tile Service',
    endpoint: (ws) => `/ows/${ws}/wmts`,
    capabilities: (ws) => `/ows/${ws}/wmts?SERVICE=WMTS&REQUEST=GetCapabilities`,
    requests: [
      ['GetCapabilities', 'WMTS 1.0.0 capabilities with WebMercatorQuad'],
      ['GetTile', 'Serve XYZ-equivalent tiles via KVP'],
    ],
    example: (ws) => `/ows/${ws}/wmts?SERVICE=WMTS&REQUEST=GetTile&LAYER=<layer>&STYLE=default&TILEMATRIXSET=WebMercatorQuad&TILEMATRIX=2&TILEROW=1&TILECOL=2&FORMAT=image/png`,
  },
  wfs: {
    title: 'WFS',
    full: 'Web Feature Service',
    endpoint: (ws) => `/ows/${ws}/wfs`,
    capabilities: (ws) => `/ows/${ws}/wfs?SERVICE=WFS&REQUEST=GetCapabilities`,
    requests: [
      ['GetCapabilities', 'WFS 2.0.0 capabilities XML'],
      ['DescribeFeatureType', 'XML schema with geometry and inferred property types'],
      ['GetFeature', 'Filter by BBOX, COUNT/MAXFEATURES and STARTINDEX; GeoJSON or GML 3.2'],
    ],
    example: (ws) => `/ows/${ws}/wfs?SERVICE=WFS&REQUEST=GetFeature&TYPENAMES=<layer>&COUNT=100&OUTPUTFORMAT=application/geo%2Bjson`,
  },
  wcs: {
    title: 'WCS',
    full: 'Web Coverage Service',
    endpoint: (ws) => `/ows/${ws}/wcs`,
    capabilities: (ws) => `/ows/${ws}/wcs?SERVICE=WCS&REQUEST=GetCapabilities`,
    requests: [
      ['GetCapabilities', 'WCS 1.0.0 coverages for raster layers'],
      ['DescribeCoverage', 'Coverage metadata and supported CRS/formats'],
      ['GetCoverage', 'Render raster coverage over BBOX as PNG/JPEG'],
    ],
    example: (ws) => `/ows/${ws}/wcs?SERVICE=WCS&REQUEST=GetCoverage&COVERAGE=<raster>&CRS=EPSG:4326&BBOX=0,0,10,10&WIDTH=512&HEIGHT=512&FORMAT=image/png`,
  },
  ogcapi: {
    title: 'OGC API - Features',
    full: 'OGC API - Features (JSON/GeoJSON)',
    endpoint: (ws) => `/ogc/${ws}`,
    capabilities: (ws) => `/ogc/${ws}/collections`,
    requests: [
      ['Collections', 'List vector collections with extents and feature counts'],
      ['Items', 'GeoJSON features with bbox, limit and offset'],
    ],
    example: (ws) => `/ogc/${ws}/collections/<layer>/items?limit=10`,
  },
};

export function servicePage(key) {
  return async (root, query) => {
    const svc = SERVICES[key];
    if (!svc) return;
    const wsRes = await api('/workspaces');
    const names = wsRes.workspaces || [];
    root.innerHTML =
      pageHeader({
        title: svc.title,
        crumbs: [{ label: 'Home', href: '/' }, { label: 'Services' }, { label: svc.title }],
      }) +
      `<section class="panel">
        <h2>${esc(svc.full)}</h2>
        <p class="muted">Workspace-scoped OGC endpoint. Layer access rules and Basic auth / API keys apply to these requests.</p>
        ${
          names.length
            ? `<div class="form-grid">
                <label class="field"><span>Workspace</span><select id="svc-workspace">${names
                  .map((n) => `<option value="${esc(n)}">${esc(n)}</option>`)
                  .join('')}</select></label>
              </div>
              <div class="kv-grid" style="margin-top:14px">
                <div class="kv-item"><span class="label">KVP endpoint</span><span class="value mono" id="svc-endpoint"></span></div>
                <div class="kv-item"><span class="label">Capabilities URL</span><span class="value mono" id="svc-capabilities"></span></div>
              </div>
              <div class="action-row">
                <a class="btn btn-primary" id="svc-caps-link" target="_blank" rel="noopener">Open GetCapabilities</a>
                <a class="btn" id="svc-endpoint-link" target="_blank" rel="noopener">Open endpoint</a>
              </div>
              <h3>Example request</h3>
              <p class="muted mono" id="svc-example" style="overflow-wrap:anywhere"></p>`
            : `<p class="muted">Create a workspace first to use ${esc(svc.title)}.</p>`
        }
      </section>
      <section class="panel">
        <h2>Supported requests</h2>
        <div class="kv-grid">
          ${svc.requests
            .map(
              ([name, desc]) =>
                `<div class="kv-item"><span class="label">${esc(name)}</span><span class="value">${esc(desc)}</span></div>`,
            )
            .join('')}
        </div>
      </section>`;

    if (!names.length) return;
    const select = $('#svc-workspace');
    const initial = query?.get('workspace');
    if (initial && names.includes(initial)) select.value = initial;
    const update = () => {
      const ws = encodeURIComponent(select.value);
      const endpoint = svc.endpoint(ws);
      const caps = svc.capabilities(ws);
      const example = svc.example(ws);
      $('#svc-endpoint').textContent = endpoint;
      $('#svc-capabilities').textContent = caps;
      $('#svc-example').textContent = example;
      $('#svc-caps-link').href = caps;
      $('#svc-endpoint-link').href = endpoint;
    };
    select.addEventListener('change', update);
    update();
  };
}
