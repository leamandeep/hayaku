import { api, ADMIN } from '../api.js';
import { pageHeader } from '../ui.js';
import { $, esc, formatBounds } from '../utils.js';

export async function renderPreview(root, query) {
  root.innerHTML =
    pageHeader({
      title: 'Layer Preview',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Data' }, { label: 'Layer Preview' }],
    }) +
    `<section class="panel">
      <div class="map-toolbar">
        <label class="field"><span>Workspace</span><select id="preview-workspace" aria-label="Preview workspace"></select></label>
        <label class="field"><span>Layer</span><select id="preview-layer" aria-label="Preview layer"></select></label>
        <a class="btn" id="preview-open" target="_blank" rel="noopener">Open standalone map</a>
      </div>
      <div id="preview-map" class="map-panel"></div>
      <p class="muted small" id="preview-info"></p>
    </section>`;

  const wsSelect = $('#preview-workspace');
  const layerSelect = $('#preview-layer');
  const info = $('#preview-info');
  const openLink = $('#preview-open');

  const [wsRes, layers] = await Promise.all([api('/workspaces'), api('/layers')]);
  const names = wsRes.workspaces || [];
  wsSelect.innerHTML = names.map((n) => `<option value="${esc(n)}">${esc(n)}</option>`).join('');

  const initWs = query.get('workspace');
  const initLayer = query.get('layer');
  if (initWs && names.includes(initWs)) wsSelect.value = initWs;

  let map = null;
  let vectorTileSource = null;

  function fillLayerOptions() {
    const ws = wsSelect.value;
    const list = (layers || []).filter((l) => l.workspace === ws);
    layerSelect.innerHTML = list
      .map((l) => `<option value="${esc(l.name)}">${esc(l.name)} (${l.group ? 'group' : l.kind})</option>`)
      .join('');
    if (initLayer && list.some((l) => l.name === initLayer)) layerSelect.value = initLayer;
  }

  async function ensureMap() {
    if (map) return map;
    const [{ default: Map }, { default: View }, { default: TileLayer }, { default: XYZ }, { default: LayerGroup }, { apply }, { createEmpty, extend, isEmpty }] =
      await Promise.all([
        import('ol/Map.js'),
        import('ol/View.js'),
        import('ol/layer/Tile.js'),
        import('ol/source/XYZ.js'),
        import('ol/layer/Group.js'),
        import('ol-mapbox-style'),
        import('ol/extent.js'),
      ]);
    document.getElementById('preview-map').innerHTML = '';
    map = new Map({
      target: 'preview-map',
      view: new View({ center: [0, 0], zoom: 2 }),
      layers: [new LayerGroup()],
    });
    const base = new LayerGroup();
    apply(base, 'https://tiles.openfreemap.org/styles/positron');
    map.addLayer(base);
    const source = new XYZ({ url: '', maxZoom: 22 });
    vectorTileSource = source;
    const layer = new TileLayer({ source });
    map.addLayer(layer);
    window.__previewExtentHelpers = { createEmpty, extend, isEmpty };
    return map;
  }

  async function updatePreview() {
    const ws = wsSelect.value;
    const layerName = layerSelect.value;
    if (!ws || !layerName) return;
    const layer = (layers || []).find((l) => l.workspace === ws && l.name === layerName);
    openLink.href = `/w/${encodeURIComponent(ws)}/`;
    openLink.classList.remove('hidden');
    const url = `/w/${encodeURIComponent(ws)}/tiles/${encodeURIComponent(layerName)}/{z}/{x}/{y}.png?v=${Date.now()}`;
    const params = new URLSearchParams({ workspace: ws, layer: layerName });
    history.replaceState({}, '', `${ADMIN}/data/preview?${params.toString()}`);

    await ensureMap();
    vectorTileSource.setUrl(url);
    info.textContent = layer
      ? `${layer.group ? 'Group' : layer.kind} · ${layer.epsg ? `EPSG:${layer.epsg}` : 'mixed CRS'} · bounds ${formatBounds(layer.bounds)}`
      : '';
    if (layer && layer.bounds) {
      const { transformExtent } = await import('ol/proj.js');
      const extent = transformExtent(layer.bounds, 'EPSG:4326', 'EPSG:3857');
      const { isEmpty } = window.__previewExtentHelpers;
      if (!isEmpty(extent)) {
        map.getView().fit(extent, { padding: [40, 40, 40, 40], maxZoom: 18 });
      }
    }
  }

  wsSelect.addEventListener('change', () => {
    fillLayerOptions();
    updatePreview();
  });
  layerSelect.addEventListener('change', updatePreview);

  fillLayerOptions();
  await updatePreview();
}
