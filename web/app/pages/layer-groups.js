import { api, ADMIN } from '../api.js';
import { pageHeader, createDataTable, confirmDialog, showFlash } from '../ui.js';
import { $, esc, formatBounds } from '../utils.js';
import { refreshSearchIndex } from '../main.js';

export async function renderLayerGroups(root) {
  root.innerHTML =
    pageHeader({
      title: 'Layer Groups',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Data' }, { label: 'Layer Groups' }],
      actions: `<button class="btn btn-primary" id="new-group-btn" type="button">+ New layer group</button>`,
    }) +
    `<section class="panel" style="padding:16px">
      <div id="groups-table-slot"></div>
    </section>
    <dialog id="group-dialog" class="modal wide">
      <form id="group-form">
        <h2>New layer group</h2>
        <p>Groups combine layers into one switchable or composited layer. Selected child layers are moved into the group.</p>
        <div class="form-grid">
          <label class="field"><span>Workspace</span><select name="workspace" required></select></label>
          <label class="field"><span>Group name</span><input name="name" required pattern="[A-Za-z0-9_-]+" placeholder="e.g. basemap" autocomplete="off"></label>
          <label class="field full"><span>Parent group (optional)</span><select name="parent"><option value="">— Top level —</option></select></label>
          <div class="field full"><span>Child layers</span><div class="checkbox-list" id="group-children"></div><small>Order is preserved as listed.</small></div>
        </div>
        <p class="form-error" id="group-error" role="alert"></p>
        <div class="dialog-actions">
          <button type="button" class="btn" data-close>Cancel</button>
          <button type="submit" class="btn btn-primary">Create group</button>
        </div>
      </form>
    </dialog>`;

  const dialog = $('#group-dialog');
  const form = $('#group-form');
  const errorEl = $('#group-error');
  let allLayers = [];
  let table;

  async function refreshFormOptions() {
    const wsRes = await api('/workspaces');
    const names = wsRes.workspaces || [];
    const current = form.elements.workspace.value;
    form.elements.workspace.innerHTML = names
      .map((n) => `<option value="${esc(n)}">${esc(n)}</option>`)
      .join('');
    if (current && names.includes(current)) form.elements.workspace.value = current;
    populateWorkspaceFields();
  }

  function populateWorkspaceFields() {
    const ws = form.elements.workspace.value;
    const wsLayers = allLayers.filter((l) => l.workspace === ws);
    const groups = wsLayers.filter((l) => l.group);
    const leaves = wsLayers.filter((l) => !l.group);
    const currentParent = form.elements.parent.value;
    form.elements.parent.innerHTML =
      `<option value="">— Top level —</option>` +
      groups.map((g) => `<option value="${esc(g.name)}">${esc(g.name)}</option>`).join('');
    if (groups.some((g) => g.name === currentParent)) form.elements.parent.value = currentParent;
    $('#group-children').innerHTML = leaves.length
      ? leaves
          .map(
            (l) =>
              `<label><input type="checkbox" name="child" value="${esc(l.name)}"> ${esc(l.name)} <span class="muted small">(${esc(l.kind)})</span></label>`,
          )
          .join('')
      : '<span class="muted small">No leaf layers in this workspace.</span>';
  }

  const openDialog = async () => {
    errorEl.textContent = '';
    form.reset();
    await refreshFormOptions();
    dialog.showModal();
    form.elements.name.focus();
  };
  $('#new-group-btn').addEventListener('click', openDialog);
  dialog.querySelector('[data-close]').addEventListener('click', () => dialog.close());
  form.elements.workspace.addEventListener('change', populateWorkspaceFields);
  form.elements.parent.addEventListener('change', () => {});
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    errorEl.textContent = '';
    const ws = form.elements.workspace.value;
    const name = form.elements.name.value.trim();
    const parent = form.elements.parent.value;
    const children = Array.from(form.querySelectorAll('input[name="child"]:checked')).map((c) => c.value);
    if (!children.length) {
      errorEl.textContent = 'Select at least one child layer.';
      return;
    }
    try {
      await api(`/workspaces/${encodeURIComponent(ws)}/layers`, {
        method: 'POST',
        body: { name, kind: 'group', parent: parent || null, children },
      });
      dialog.close();
      await load();
      await refreshSearchIndex();
      showFlash('success', `Layer group "${name}" created in workspace "${ws}".`);
    } catch (err) {
      errorEl.textContent = err.message;
    }
  });

  const deleteGroups = async (keys, tableApi) => {
    const rows = keys.map((k) => {
      const [workspace, name] = k.split('/');
      return { workspace, name };
    });
    const single = rows.length === 1;
    const ok = await confirmDialog({
      title: single ? `Delete group "${rows[0].name}"?` : `Delete ${rows.length} layer groups?`,
      message: 'Deleting a group also removes its child layers from the workspace configuration.',
      okText: single ? 'Delete group' : `Delete ${rows.length} groups`,
    });
    if (!ok) return;
    try {
      for (const row of rows) {
        await api(`/workspaces/${encodeURIComponent(row.workspace)}/layers/${encodeURIComponent(row.name)}`, {
          method: 'DELETE',
        });
      }
      tableApi.clearSelection();
      await load();
      await refreshSearchIndex();
      showFlash('success', single ? `Group "${rows[0].name}" deleted.` : `${rows.length} groups deleted.`);
    } catch (err) {
      showFlash('error', err.message);
    }
  };

  async function load() {
    allLayers = (await api('/layers')) || [];
    table.setRows(allLayers.filter((l) => l.group));
  }

  table = createDataTable({
    rowKey: (r) => `${r.workspace}/${r.name}`,
    searchPlaceholder: 'Search layer groups…',
    emptyText: 'No layer groups yet. Create one from existing layers.',
    bulkLabel: 'Delete selected groups',
    columns: [
      {
        key: 'name',
        label: 'Group',
        value: (r) => `${r.workspace}/${r.name}`,
        render: (r) => {
          const indent = '&nbsp;'.repeat(Math.max(0, r.depth || 0) * 3);
          return `${indent}<strong>${esc(r.name)}</strong>`;
        },
      },
      { key: 'workspace', label: 'Workspace', render: (r) => esc(r.workspace) },
      { key: 'children', label: 'Children', render: (r) => `${r.children ?? 0}` },
      { key: 'parent', label: 'Parent', value: (r) => r.parent || '', render: (r) => (r.parent ? esc(r.parent) : '—') },
      { key: 'bounds', label: 'Bounding box', value: (r) => formatBounds(r.bounds), render: (r) => `<span class="mono">${esc(formatBounds(r.bounds))}</span>` },
      {
        key: '__actions',
        label: 'Actions',
        sortable: false,
        searchable: false,
        className: 'actions-cell',
        render: (r) =>
          `<span class="cell-actions">
            <a class="btn btn-sm" href="${ADMIN}/data/preview?workspace=${encodeURIComponent(r.workspace)}&layer=${encodeURIComponent(r.name)}" data-link>Preview</a>
            <button class="btn btn-sm btn-ghost-danger" type="button" data-action="delete" data-key="${esc(r.workspace + '/' + r.name)}">Delete</button>
          </span>`,
      },
    ],
    onAction: (action, row) => {
      if (action === 'delete') deleteGroups([`${row.workspace}/${row.name}`], table);
    },
    onBulkDelete: deleteGroups,
  });
  $('#groups-table-slot').appendChild(table.el);
  await load();
}
