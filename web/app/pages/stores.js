import { api, ADMIN, uploadFiles, primaryUploadedPath, fileStem, uploadListHtml, ACCEPT_UPLOAD } from '../api.js';
import { pageHeader, createDataTable, showFlash } from '../ui.js';
import { $, esc, kindBadge, storeType } from '../utils.js';
import { refreshHealth, refreshSearchIndex } from '../main.js';

export async function renderStores(root) {
  root.innerHTML =
    pageHeader({
      title: 'Stores',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Data' }, { label: 'Stores' }],
      actions: `<button class="btn btn-primary" id="new-store-btn" type="button">+ Upload data source</button>`,
    }) +
    `<section class="panel">
      <p class="muted" style="margin:0">In Hayaku, each layer reads directly from its source path or URL, so every source acts as the store for that layer. Upload files here to store them in a workspace's <code>data/</code> folder and create the layer, or edit a layer to change its source.</p>
    </section>
    <section class="panel" style="padding:16px"><div id="stores-table-slot"></div></section>
    <dialog id="store-dialog" class="modal wide">
      <form id="store-form">
        <h2>Upload data source</h2>
        <p>Upload a GeoTIFF/COG (<code>.tif</code>, <code>.tiff</code>), GeoPackage, GeoJSON, or Shapefile set. All files are stored in the workspace's <code>data/</code> folder and a layer is created for the main file.</p>
        <div class="form-grid">
          <label class="field"><span>Workspace</span><select name="workspace" required></select></label>
          <label class="field"><span>Layer name</span><input name="name" required pattern="[A-Za-z0-9_-]+" placeholder="auto from file" autocomplete="off"></label>
          <div class="field full">
            <span>Files</span>
            <div class="upload-row">
              <button type="button" class="btn btn-primary" id="store-upload-btn">Choose &amp; upload file(s)…</button>
              <input type="file" id="store-file" multiple hidden accept="${ACCEPT_UPLOAD}">
              <span class="upload-status" id="store-upload-status">No files uploaded yet</span>
            </div>
            <ul class="upload-list" id="store-upload-list" hidden></ul>
          </div>
          <label class="field full"><span>Layer source</span><input name="source" readonly placeholder="Filled automatically after upload"></label>
        </div>
        <p class="form-error" id="store-error" role="alert"></p>
        <div class="dialog-actions">
          <button type="button" class="btn" data-close>Cancel</button>
          <button type="submit" class="btn btn-primary">Upload &amp; create layer</button>
        </div>
      </form>
    </dialog>`;

  const dialog = $('#store-dialog');
  const form = $('#store-form');
  const errorEl = $('#store-error');
  const uploadBtn = $('#store-upload-btn');
  const fileInput = $('#store-file');
  const uploadStatus = $('#store-upload-status');
  const uploadList = $('#store-upload-list');
  const sourceInput = form.elements.source;
  let uploaded = [];

  const resetUpload = () => {
    uploaded = [];
    fileInput.value = '';
    sourceInput.value = '';
    uploadStatus.textContent = 'No files uploaded yet';
    uploadList.hidden = true;
    uploadList.innerHTML = '';
  };

  async function fillWorkspaces() {
    const res = await api('/workspaces');
    const names = res.workspaces || [];
    form.elements.workspace.innerHTML = names
      .map((n) => `<option value="${esc(n)}">${esc(n)}</option>`)
      .join('');
  }

  const openDialog = async () => {
    errorEl.textContent = '';
    form.reset();
    resetUpload();
    await fillWorkspaces();
    dialog.showModal();
  };
  $('#new-store-btn').addEventListener('click', openDialog);
  dialog.querySelector('[data-close]').addEventListener('click', () => dialog.close());
  form.elements.workspace.addEventListener('change', () => {
    resetUpload();
    errorEl.textContent = '';
  });
  uploadBtn.addEventListener('click', () => {
    if (!form.elements.workspace.value) {
      errorEl.textContent = 'Create a workspace first.';
      return;
    }
    errorEl.textContent = '';
    fileInput.click();
  });
  fileInput.addEventListener('change', async () => {
    const files = Array.from(fileInput.files || []);
    if (!files.length) return;
    const ws = form.elements.workspace.value;
    uploadBtn.disabled = true;
    uploadStatus.textContent = 'Uploading…';
    errorEl.textContent = '';
    try {
      const saved = await uploadFiles(ws, files);
      uploaded = saved;
      sourceInput.value = primaryUploadedPath(saved);
      if (!form.elements.name.value.trim()) {
        const primary = saved.find((f) => f.name.toLowerCase().endsWith('.shp')) || saved[0];
        form.elements.name.value = fileStem(primary.name);
      }
      uploadStatus.textContent = `Uploaded ${saved.length} file(s) to ${ws}/data/`;
      uploadList.hidden = false;
      uploadList.innerHTML = uploadListHtml(saved);
    } catch (err) {
      errorEl.textContent = err.message;
      uploadStatus.textContent = 'Upload failed';
      uploaded = [];
      sourceInput.value = '';
    } finally {
      uploadBtn.disabled = false;
      fileInput.value = '';
    }
  });
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    errorEl.textContent = '';
    if (!uploaded.length) {
      errorEl.textContent = 'Choose and upload at least one file first.';
      return;
    }
    const ws = form.elements.workspace.value;
    const name = form.elements.name.value.trim();
    try {
      await api(`/workspaces/${encodeURIComponent(ws)}/layers`, {
        method: 'POST',
        body: { name, source: sourceInput.value },
      });
      dialog.close();
      await refreshStores();
      await refreshSearchIndex();
      refreshHealth();
      showFlash('success', `Layer "${name}" created from uploaded source.`);
    } catch (err) {
      errorEl.textContent = err.message;
    }
  });

  const table = createDataTable({
    rowKey: (r) => `${r.workspace}/${r.name}`,
    selectable: false,
    searchPlaceholder: 'Search stores by name, source, type…',
    emptyText: 'No data sources yet. Upload a data source to register your first store.',
    columns: [
      { key: 'workspace', label: 'Workspace', render: (r) => esc(r.workspace) },
      {
        key: 'layer',
        label: 'Layer',
        value: (r) => r.name,
        render: (r) =>
          `<a href="${ADMIN}/data/layers/${encodeURIComponent(r.workspace)}/${encodeURIComponent(r.name)}" data-link>${esc(r.name)}</a>`,
      },
      {
        key: 'storeType',
        label: 'Store type',
        value: (r) => storeType(r.source),
        render: (r) => `<span class="badge badge-neutral">${esc(storeType(r.source))}</span>`,
      },
      {
        key: 'source',
        label: 'Source',
        render: (r) => `<span class="source-code">${esc(r.source || '—')}</span>`,
      },
      { key: 'kind', label: 'Layer type', render: (r) => kindBadge(r.kind) },
      { key: 'epsg', label: 'CRS', value: (r) => r.epsg || '', render: (r) => (r.epsg ? `EPSG:${r.epsg}` : '—') },
      {
        key: '__actions',
        label: 'Actions',
        sortable: false,
        searchable: false,
        className: 'actions-cell',
        render: (r) =>
          `<a class="btn btn-sm" href="${ADMIN}/data/layers/${encodeURIComponent(r.workspace)}/${encodeURIComponent(r.name)}" data-link>Edit layer</a>`,
      },
    ],
  });

  async function refreshStores() {
    const layers = (await api('/layers')) || [];
    table.setRows(layers.filter((l) => !l.group));
  }

  $('#stores-table-slot').appendChild(table.el);
  await refreshStores();
}
