import { api, ADMIN, state, uploadFiles, primaryUploadedPath, uploadListHtml, ACCEPT_UPLOAD } from '../api.js';
import { navigate, parseLocation, refreshHealth, refreshSearchIndex } from '../main.js';
import { pageHeader, confirmDialog, showFlash } from '../ui.js';
import { $, esc, formatBounds } from '../utils.js';
import { styleEditorHtml, wireStyleEditor, styleFormKey, readStyleEditor } from '../style-editor.js';

export async function renderLayerEdit(root, ws, name, query) {
  let layers;
  try {
    layers = await api(`/layers?workspace=${encodeURIComponent(ws)}`);
  } catch (err) {
    root.innerHTML =
      pageHeader({ title: 'Layer', crumbs: [{ label: 'Home', href: '/' }, { label: 'Layers', href: '/data/layers' }] }) +
      `<section class="panel"><p class="form-error">${esc(err.message)}</p><p><a href="${ADMIN}/data/layers" data-link>Back to layers</a></p></section>`;
    return;
  }
  const layer = layers.find((l) => l.name === name);
  if (!layer) {
    root.innerHTML =
      pageHeader({
        title: 'Layer not found',
        crumbs: [{ label: 'Home', href: '/' }, { label: 'Data' }, { label: 'Layers', href: '/data/layers' }],
      }) +
      `<section class="panel"><p class="muted">No layer named <code>${esc(name)}</code> in workspace <code>${esc(ws)}</code>.</p><p><a href="${ADMIN}/data/layers" data-link>Back to layers</a></p></section>`;
    return;
  }
  if (layer.group) {
    root.innerHTML =
      pageHeader({
        title: name,
        crumbs: [{ label: 'Home', href: '/' }, { label: 'Data' }, { label: 'Layers', href: '/data/layers' }, { label: name }],
      }) +
      `<section class="panel"><p>This entry is a layer group with ${layer.children} child layers.</p><p><a class="btn" href="${ADMIN}/data/layer-groups" data-link>Manage layer groups</a></p></section>`;
    return;
  }

  const activeTab = ['data', 'publishing', 'dimensions', 'caching'].includes(query.get('tab'))
    ? query.get('tab')
    : 'data';

  root.innerHTML =
    pageHeader({
      title: layer.name,
      crumbs: [
        { label: 'Home', href: '/' },
        { label: 'Data' },
        { label: 'Layers', href: '/data/layers' },
        { label: layer.name },
      ],
      actions: `<a class="btn" href="${ADMIN}/data/layers?workspace=${encodeURIComponent(ws)}" data-link id="cancel-btn">Cancel</a><button class="btn btn-primary" type="submit" form="layer-edit-form" id="save-btn">Save</button>`,
    }) +
    `<section class="panel">
      <div class="tabs" role="tablist" aria-label="Layer sections">
        <button type="button" class="tab-btn" role="tab" data-tab="data">Data</button>
        <button type="button" class="tab-btn" role="tab" data-tab="publishing">Publishing</button>
        <button type="button" class="tab-btn" role="tab" data-tab="dimensions">Dimensions</button>
        <button type="button" class="tab-btn" role="tab" data-tab="caching">Tile Caching</button>
      </div>
      <form id="layer-edit-form" novalidate>
        <div data-panel="data">
          <div class="form-grid">
            <label class="field"><span>Name</span><input name="name" required pattern="[A-Za-z0-9_-]+" value="${esc(layer.name)}"></label>
            <label class="field"><span>Workspace</span><input value="${esc(layer.workspace)}" disabled></label>
            <label class="field"><span>Type</span><input value="${esc(layer.kind)}" disabled></label>
            <label class="field"><span>CRS override (EPSG)</span><input name="epsg" type="number" min="1" max="65535" value="${layer.epsg ?? ''}" placeholder="auto"><small>Optional. Used for vector sources without CRS metadata.</small></label>
            <div class="field"><span>Public access</span><label class="check-inline"><input type="checkbox" name="public_access"${layer.access?.public ? ' checked' : ''}> Allow anonymous data requests</label><small>When authentication is enabled, unchecked layers require Basic auth or an API key (workspace must also be public).</small></div>
            <div class="field full">
              <span>Source</span>
              <div class="upload-row">
                <input name="source" required value="${esc(layer.source)}">
                <button type="button" class="btn" id="edit-upload-btn">Upload replacement…</button>
                <input type="file" id="edit-upload-file" multiple hidden accept="${ACCEPT_UPLOAD}">
              </div>
              <span class="upload-status" id="edit-upload-status"></span>
              <ul class="upload-list" id="edit-upload-list" hidden></ul>
            </div>
          </div>
          <h3>Derived metadata</h3>
          <div class="kv-grid">
            <div class="kv-item"><span class="label">Native CRS</span><span class="value">${layer.epsg ? `EPSG:${layer.epsg}` : '—'}</span></div>
            <div class="kv-item"><span class="label">Bounding box (WGS84)</span><span class="value mono">${esc(formatBounds(layer.bounds))}</span></div>
            <div class="kv-item"><span class="label">Parent group</span><span class="value">${esc(layer.parent || '—')}</span></div>
          </div>
          <p class="form-error" id="layer-edit-error" role="alert"></p>
        </div>
        <div data-panel="publishing" hidden>
          <h2>Style</h2>
          <p class="muted">Declarative Hayaku styling saved inline as <code>[layers.style]</code> in <code>workspace.toml</code>. Import a Hayaku style JSON file, fill the fields, or import a GeoServer SLD.</p>
          ${styleEditorHtml(layer.style || {}, { idPrefix: 'layer-style' })}
          <div class="upload-row">
            <button type="button" class="btn" id="sld-import-btn">Import GeoServer SLD…</button>
            <input type="file" id="sld-import-file" hidden accept=".sld,.xml,application/xml,text/xml">
            <a class="btn" id="sld-export-btn" href="/api/workspaces/${encodeURIComponent(ws)}/layers/${encodeURIComponent(name)}/style/export" download>Export GeoServer SLD</a>
            <span class="upload-status" id="sld-status">SLD is converted to <code>[layers.style]</code> in <code>workspace.toml</code>.</span>
          </div>
          <p class="muted small">Applies to vector layers. Raster contrast handling stays automatic.</p>
          <h3>Output</h3>
          <p class="muted">Endpoints serving this layer. Open them directly or use them in a client.</p>
          <div class="kv-grid">
            <div class="kv-item"><span class="label">XYZ tiles</span><span class="value mono"><a href="/w/${encodeURIComponent(ws)}/tiles/${encodeURIComponent(layer.name)}/{z}/{x}/{y}.png" target="_blank" rel="noopener">/w/${esc(ws)}/tiles/${esc(layer.name)}/{z}/{x}/{y}.png</a></span></div>
            <div class="kv-item"><span class="label">WMS GetMap</span><span class="value mono"><a href="/ows/${encodeURIComponent(ws)}/wms?SERVICE=WMS&VERSION=1.1.1&REQUEST=GetMap&LAYERS=${encodeURIComponent(layer.name)}&FORMAT=image%2Fpng&CRS=EPSG%3A3857&BBOX=0,0,20037508,20037508&SRS=EPSG%3A3857&WIDTH=256&HEIGHT=256&STYLES=" target="_blank" rel="noopener">/ows/${esc(ws)}/wms</a></span></div>
            <div class="kv-item"><span class="label">WMTS GetTile</span><span class="value mono">/ows/${esc(ws)}/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=${esc(layer.name)}&STYLE=default&TILEMATRIXSET=WebMercatorQuad&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}&FORMAT=image/png</span></div>
            ${
              layer.kind === 'vector'
                ? `<div class="kv-item"><span class="label">GeoJSON</span><span class="value mono"><a href="/ogc/${encodeURIComponent(ws)}/collections/${encodeURIComponent(layer.name)}/items" target="_blank" rel="noopener">/ogc/${esc(ws)}/collections/${esc(layer.name)}/items</a></span></div>
            <div class="kv-item"><span class="label">CSV</span><span class="value mono"><a href="/ogc/${encodeURIComponent(ws)}/collections/${encodeURIComponent(layer.name)}/items?f=csv" target="_blank" rel="noopener">/ogc/${esc(ws)}/collections/${esc(layer.name)}/items?f=csv</a></span></div>
            <div class="kv-item"><span class="label">WFS GetFeature</span><span class="value mono"><a href="/ows/${encodeURIComponent(ws)}/wfs?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=${encodeURIComponent(layer.name)}&OUTPUTFORMAT=application%2Fgeo%2Bjson" target="_blank" rel="noopener">/ows/${esc(ws)}/wfs</a></span></div>`
                : `<div class="kv-item"><span class="label">WCS GetCoverage</span><span class="value mono"><a href="/ows/${encodeURIComponent(ws)}/wcs?SERVICE=WCS&VERSION=1.0.0&REQUEST=GetCoverage&COVERAGE=${encodeURIComponent(layer.name)}&CRS=EPSG%3A3857&BBOX=0,0,20037508,20037508&WIDTH=256&HEIGHT=256&FORMAT=image%2Fpng" target="_blank" rel="noopener">/ows/${esc(ws)}/wcs</a></span></div>`
            }
          </div>
          <h3>Publication</h3>
          <div class="kv-grid">
            <div class="kv-item"><span class="label">Style source</span><span class="value">${layer.style ? 'Custom <code>[layers.style]</code>' : 'Built-in default'}</span></div>
            <div class="kv-item"><span class="label">Preview URL</span><span class="value"><a href="/w/${encodeURIComponent(ws)}/" target="_blank" rel="noopener">/w/${esc(ws)}/</a></span></div>
            <div class="kv-item"><span class="label">Tile URL</span><span class="value mono">/w/${esc(ws)}/tiles/${esc(layer.name)}/{z}/{x}/{y}.png</span></div>
          </div>
        </div>
        <div data-panel="dimensions" hidden>
          <h2>Dimensions</h2>
          <p class="muted">No time or elevation dimensions are configured. Dimension support is not available yet.</p>
        </div>
        <div data-panel="caching" hidden>
          <h2>Tile Caching</h2>
          <p class="muted">Tiles are cached in memory with a bounded FIFO cache. Disk caching, seeding and custom gridsets are planned for Phase 4.</p>
          <div class="kv-grid">
            <div class="kv-item"><span class="label">Cache-Control</span><span class="value">public, max-age from <code>settings.toml</code></span></div>
            <div class="kv-item"><span class="label">ETag</span><span class="value">Enabled (If-None-Match → 304)</span></div>
            <div class="kv-item"><span class="label">Server cache cap</span><span class="value"><code>cache.max_tiles</code> in <code>settings.toml</code></span></div>
          </div>
        </div>
      </form>
    </section>`;

  const form = $('#layer-edit-form');
  const errorEl = $('#layer-edit-error');
  const styleEditor = root.querySelector('[data-style-editor]');
  wireStyleEditor(styleEditor, {
    onError: (message) => {
      if (message) errorEl.textContent = message;
      else errorEl.textContent = '';
    },
  });
  const sldImportBtn = $('#sld-import-btn');
  const sldFile = $('#sld-import-file');
  const sldStatus = $('#sld-status');
  sldImportBtn.addEventListener('click', () => sldFile.click());
  sldFile.addEventListener('change', async () => {
    const file = (sldFile.files || [])[0];
    if (!file) return;
    if (state.dirty) {
      const ok = await confirmDialog({
        title: 'Import SLD and discard unsaved edits?',
        message: 'Importing an SLD saves it to workspace.toml immediately and reloads the layer, discarding unsaved form changes.',
        okText: 'Import SLD',
      });
      if (!ok) {
        sldFile.value = '';
        return;
      }
    }
    sldImportBtn.disabled = true;
    sldStatus.textContent = 'Importing SLD…';
    errorEl.textContent = '';
    try {
      const xml = await file.text();
      await api(`/workspaces/${encodeURIComponent(ws)}/layers/${encodeURIComponent(name)}/style/import`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/xml' },
        body: xml,
      });
      state.dirty = false;
      await renderLayerEdit($('#page-root'), ws, name, new URLSearchParams({ tab: 'publishing' }));
      showFlash('success', `Imported ${file.name} into ${ws}/${name} style.`);
    } catch (err) {
      errorEl.textContent = err.message;
      sldStatus.textContent = 'Import failed';
      sldImportBtn.disabled = false;
    } finally {
      sldFile.value = '';
    }
  });
  const tabs = Array.from(root.querySelectorAll('.tab-btn'));
  const panels = Array.from(root.querySelectorAll('[data-panel]'));
  const initial = {
    name: form.elements.name.value,
    source: form.elements.source.value,
    epsg: form.elements.epsg.value,
    public_access: form.elements.public_access.checked,
    style: styleFormKey(styleEditor),
  };
  const isDirty = () =>
    form.elements.name.value !== initial.name ||
    form.elements.source.value !== initial.source ||
    form.elements.epsg.value !== initial.epsg ||
    form.elements.public_access.checked !== initial.public_access ||
    styleFormKey(styleEditor) !== initial.style;
  const updateDirty = () => {
    state.dirty = isDirty();
  };
  form.addEventListener('input', updateDirty);
  form.addEventListener('change', updateDirty);

  const editUploadBtn = $('#edit-upload-btn');
  const editFileInput = $('#edit-upload-file');
  const editUploadStatus = $('#edit-upload-status');
  const editUploadList = $('#edit-upload-list');
  editUploadBtn.addEventListener('click', () => editFileInput.click());
  editFileInput.addEventListener('change', async () => {
    const files = Array.from(editFileInput.files || []);
    if (!files.length) return;
    editUploadBtn.disabled = true;
    editUploadStatus.textContent = 'Uploading…';
    errorEl.textContent = '';
    try {
      const saved = await uploadFiles(ws, files);
      form.elements.source.value = primaryUploadedPath(saved);
      updateDirty();
      editUploadStatus.textContent = `Uploaded ${saved.length} file(s) to ${ws}/data/`;
      editUploadList.hidden = false;
      editUploadList.innerHTML = uploadListHtml(saved);
    } catch (err) {
      errorEl.textContent = err.message;
      editUploadStatus.textContent = 'Upload failed';
    } finally {
      editUploadBtn.disabled = false;
      editFileInput.value = '';
    }
  });

  function selectTab(tab, replaceUrl = true) {
    tabs.forEach((btn) => {
      const selected = btn.getAttribute('data-tab') === tab;
      btn.setAttribute('aria-selected', String(selected));
      btn.tabIndex = selected ? 0 : -1;
    });
    panels.forEach((panel) => {
      panel.hidden = panel.getAttribute('data-panel') !== tab;
    });
    if (replaceUrl) {
      const url = new URL(location.href);
      url.searchParams.set('tab', tab);
      history.replaceState({}, '', url);
    }
  }
  tabs.forEach((btn, idx) => {
    btn.setAttribute('aria-selected', 'false');
    btn.addEventListener('click', () => selectTab(btn.getAttribute('data-tab')));
    btn.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
        e.preventDefault();
        const next = (idx + (e.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length;
        tabs[next].focus();
        selectTab(tabs[next].getAttribute('data-tab'));
      }
    });
  });
  selectTab(activeTab, false);

  $('#cancel-btn').addEventListener('click', async (e) => {
    if (state.dirty) {
      e.preventDefault();
      e.stopImmediatePropagation();
      const ok = await confirmDialog({
        title: 'Discard unsaved changes?',
        message: 'Your edits to this layer have not been saved.',
        okText: 'Discard changes',
      });
      if (!ok) return;
      state.dirty = false;
      navigate(`/data/layers?workspace=${encodeURIComponent(ws)}`);
    }
  });

  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    errorEl.textContent = '';
    const saveBtn = $('#save-btn');
    saveBtn.disabled = true;
    const newName = form.elements.name.value.trim();
    const source = form.elements.source.value.trim();
    const epsgRaw = form.elements.epsg.value.trim();
    const body = {
      name: newName,
      source,
      access: { public: form.elements.public_access.checked },
    };
    if (epsgRaw) body.epsg = Number(epsgRaw);
    if (!newName || !source) {
      errorEl.textContent = 'Name and source are required.';
      saveBtn.disabled = false;
      selectTab('data');
      return;
    }
    try {
      body.style = readStyleEditor(styleEditor);
      const ramp = layer.style?.color_ramp;
      if (ramp && ramp.length) {
        body.style = { ...(body.style || {}), color_ramp: ramp };
      }
    } catch (err) {
      errorEl.textContent = err.message;
      saveBtn.disabled = false;
      selectTab('publishing');
      return;
    }
    try {
      await api(`/workspaces/${encodeURIComponent(ws)}/layers/${encodeURIComponent(name)}`, {
        method: 'PUT',
        body,
      });
      state.dirty = false;
      await refreshSearchIndex();
      refreshHealth();
      if (newName !== name) {
        navigate(`/data/layers/${encodeURIComponent(ws)}/${encodeURIComponent(newName)}?tab=${activeTab}`, { replace: true });
      } else {
        showFlash('success', 'Layer saved to workspace.toml.');
        // reload page without prompting about dirty state
        state.dirty = false;
        await renderLayerEdit($('#page-root'), ws, name, parseLocation().query);
        showFlash('success', 'Layer saved to workspace.toml.');
      }
    } catch (err) {
      errorEl.textContent = err.message;
      selectTab('data');
    } finally {
      saveBtn.disabled = false;
    }
  });
}
