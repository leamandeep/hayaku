import { api, setSessionToken, state } from '../api.js';
import { confirmDialog, pageHeader, showFlash } from '../ui.js';
import { $, esc } from '../utils.js';

const USER_KEY = 'hayaku.user';

export function signedInUser() {
  try {
    return sessionStorage.getItem(USER_KEY) || '';
  } catch {
    return '';
  }
}

export function applySignedInUser(username) {
  const name = $('#user-name');
  if (name) name.textContent = username || 'admin';
  try {
    if (username) sessionStorage.setItem(USER_KEY, username);
    else sessionStorage.removeItem(USER_KEY);
  } catch {
    // localStorage unavailable: sign-in still works for this page view.
  }
}

/* ---------- settings.toml section helpers (preserve the rest of the file) ---------- */

function sectionBounds(text, name) {
  const match = new RegExp(`^\\[${name}\\]\\s*$`, 'm').exec(text);
  if (!match) return null;
  const start = match.index;
  const afterHeader = start + match[0].length;
  const rest = text.slice(afterHeader);
  const next = /^\[/m.exec(rest);
  const end = next ? afterHeader + next.index : text.length;
  return { start, afterHeader, end, body: text.slice(afterHeader, end) };
}

function parseSection(text, name) {
  const body = sectionBounds(text, name)?.body || '';
  const str = (key, fallback = '') => {
    const match = new RegExp(`^${key}\\s*=\\s*("(?:[^"\\\\]|\\\\.)*")`, 'm').exec(body);
    if (!match) return fallback;
    try {
      return JSON.parse(match[1]);
    } catch {
      return fallback;
    }
  };
  const num = (key, fallback = 0) => {
    const match = new RegExp(`^${key}\\s*=\\s*(\\d+)`, 'm').exec(body);
    return match ? Number(match[1]) : fallback;
  };
  const bool = (key, fallback = false) => {
    const match = new RegExp(`^${key}\\s*=\\s*(true|false)`, 'm').exec(body);
    return match ? match[1] === 'true' : fallback;
  };
  const keys = (key) => {
    const match = new RegExp(`^${key}\\s*=\\s*(\\[[\\s\\S]*?\\])`, 'm').exec(body);
    if (!match) return [];
    try {
      const parsed = JSON.parse(match[1]);
      return Array.isArray(parsed) ? parsed.filter((k) => typeof k === 'string') : [];
    } catch {
      return [];
    }
  };
  return { str, num, bool, keys };
}

function setSectionFields(text, name, fields) {
  const lines = Object.entries(fields).map(([key, value]) => `${key} = ${value}`);
  const bounds = sectionBounds(text, name);
  if (!bounds) {
    const sep = text.endsWith('\n') ? '' : '\n';
    return `${text}${sep}\n[${name}]\n${lines.join('\n')}\n`;
  }
  let body = bounds.body;
  for (const line of lines) {
    const key = line.slice(0, line.indexOf(' '));
    const existing = new RegExp(`^${key}\\s*=.*$`, 'm');
    if (existing.test(body)) {
      body = body.replace(existing, line);
    } else {
      body = body.endsWith('\n') || body === '' ? `${body}${line}\n` : `${body}\n${line}\n`;
    }
  }
  return text.slice(0, bounds.afterHeader) + body + text.slice(bounds.end);
}

async function putSettings(updated) {
  return api('/settings/config', {
    method: 'PUT',
    headers: { 'Content-Type': 'text/toml' },
    body: updated,
  });
}

const SERVICE_LABELS = {
  wms: 'WMS',
  wmts: 'WMTS',
  wfs: 'WFS',
  wcs: 'WCS',
  ogcapi: 'OGC API',
  tiles: 'Tiles / Preview',
};
const LEVELS = ['none', 'read', 'write', 'delete'];

function serviceSelects(services, permissions = {}, prefix = 'perm') {
  return `<div class="perm-grid">${services
    .map((service) => {
      const current = permissions[service] || 'none';
      const options = LEVELS.map(
        (level) => `<option value="${level}"${level === current ? ' selected' : ''}>${level}</option>`,
      ).join('');
      return `<label class="field"><span>${esc(SERVICE_LABELS[service] || service)}</span><select name="${prefix}_${esc(service)}" aria-label="${esc(service)} access">${options}</select></label>`;
    })
    .join('')}</div>`;
}

function multiSelect(name, options, selected = [], label = name) {
  const chosen = new Set(selected || []);
  return `<select name="${esc(name)}" aria-label="${esc(label)}" multiple size="4" class="multi-select">${options
    .map((option) => `<option value="${esc(option)}"${chosen.has(option) ? ' selected' : ''}>${esc(option)}</option>`)
    .join('')}</select>`;
}

function serviceSummary(user, services) {
  if (user.role === 'admin') return '<span class="badge">Full administrator</span>';
  const granted = services.filter((service) => {
    const level = user.permissions?.[service];
    return level && level !== 'none';
  });
  if (!granted.length) return '<span class="muted">No service access</span>';
  return `<div class="access-summary">${granted
    .map(
      (service) =>
        `<span class="badge">${esc(SERVICE_LABELS[service] || service)}: ${esc(user.permissions[service])}</span>`,
    )
    .join('')}</div>`;
}

function workspaceSummary(user) {
  if (user.role === 'admin') return '<span class="badge">Full administrator</span>';
  const workspaces = user.workspaces || [];
  const layers = user.layers || [];
  if (!workspaces.length) return '<span class="muted">No workspaces</span>';
  const wsChips = workspaces.map((ws) => `<span class="badge">${esc(ws)}</span>`).join('');
  const layerText = layers.length
    ? `<div class="access-summary" style="margin-top:6px">${layers
        .map((layer) => `<span class="badge">${esc(layer)}</span>`)
        .join('')}</div>`
    : '<div class="muted small" style="margin-top:6px">All layers in the selected workspaces</div>';
  return `<div class="access-summary">${wsChips}</div>${layerText}`;
}

function serviceAccessRow(user, services) {
  return `<tr>
    <td><strong>${esc(user.username)}</strong></td>
    <td>${serviceSummary(user, services)}</td>
    <td>${
      user.role === 'admin'
        ? '<span class="muted small">Protected</span>'
        : `<button class="btn btn-sm edit-service" type="button" data-account-id="${user.id}">Edit</button>`
    }</td>
  </tr>`;
}

function workspaceAccessRow(user) {
  return `<tr>
    <td><strong>${esc(user.username)}</strong></td>
    <td>${workspaceSummary(user)}</td>
    <td>${
      user.role === 'admin'
        ? '<span class="muted small">Protected</span>'
        : `<button class="btn btn-sm edit-workspace" type="button" data-account-id="${user.id}">Edit</button>`
    }</td>
  </tr>`;
}

/* ---------- Unified settings page ---------- */

export async function renderSettings(root, query) {
  const tabFromUrl = query?.get?.('tab');
  return renderSettingsTab(root, tabFromUrl || 'server');
}

async function renderSettingsTab(root, activeTab, flash = null) {
  const [settingsText, accountsData] = await Promise.all([
    api('/settings/config'),
    api('/accounts').catch(() => ({ users: [] })),
  ]);
  const server = parseSection(settingsText, 'server');
  const cache = parseSection(settingsText, 'cache');
  const auth = parseSection(settingsText, 'auth');
  const users = accountsData.users || [];
  const services = accountsData.services || Object.keys(SERVICE_LABELS);
  const workspaces = accountsData.workspaces || [];
  const signedIn = signedInUser();
  const apiKeys = auth.keys('api_keys');
  const dbPath = auth.str('database', 'auth.sqlite');

  const tabs = [
    ['server', 'Server'],
    ['cache', 'Cache'],
    ['security', 'Security'],
    ['accounts', 'Users & Roles'],
    ['access', 'Access'],
  ];
  if (!tabs.some(([id]) => id === activeTab)) activeTab = 'server';

  root.innerHTML =
    pageHeader({
      title: 'Settings',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Settings' }],
    }) +
    `<div class="tabs" role="tablist" aria-label="Settings sections">
      ${tabs
        .map(
          ([id, label]) =>
            `<button type="button" class="tab-btn" role="tab" data-tab="${id}" aria-selected="${id === activeTab}">${label}</button>`,
        )
        .join('')}
    </div>

    <section data-panel="server"${activeTab === 'server' ? '' : ' hidden'}>
      <div class="panel">
        <h2>Server</h2>
        <form id="server-form" class="form-grid" novalidate>
          <label class="field"><span>Port</span><input name="port" type="number" min="1" max="65535" value="${server.num('port', 3000)}" required><small>Changing the port requires a restart.</small></label>
          <label class="field"><span>Max concurrency</span><input name="max_concurrency" type="number" min="1" value="${server.num('max_concurrency', 64)}" required><small>Concurrent data requests allowed.</small></label>
          <div class="field full form-actions"><button class="btn btn-primary" type="submit">Save server settings</button></div>
        </form>
        <p class="form-error" id="server-error" role="alert"></p>
      </div>
    </section>

    <section data-panel="cache"${activeTab === 'cache' ? '' : ' hidden'}>
      <div class="panel">
        <h2>Tile cache</h2>
        <form id="cache-form" class="form-grid" novalidate>
          <label class="field"><span>Max tiles in memory</span><input name="max_tiles" type="number" min="1" value="${cache.num('max_tiles', 512)}" required></label>
          <label class="field"><span>Max age (seconds)</span><input name="max_age_seconds" type="number" min="0" value="${cache.num('max_age_seconds', 300)}" required></label>
          <label class="field"><span>Disk cache max (MB)</span><input name="disk_max_mb" type="number" min="0" value="${cache.num('disk_max_mb', 128)}" required><small>0 disables the disk cache.</small></label>
          <div class="field full form-actions"><button class="btn btn-primary" type="submit">Save cache settings</button></div>
        </form>
        <p class="form-error" id="cache-error" role="alert"></p>
      </div>
    </section>

    <section data-panel="security"${activeTab === 'security' ? '' : ' hidden'}>
      <div class="two-col">
        <div class="panel">
          <h2>Authentication</h2>
          <p class="muted">Sign-in is always required for the admin UI and <code>/api/*</code>. When authentication is enabled, workspace data also requires credentials unless marked <code>[access] public = true</code>. When disabled, data routes are open. <code>/health</code> stays open.</p>
          <form id="security-form" class="form-grid" novalidate>
            <label class="field full checkbox"><input type="checkbox" name="enabled"${auth.bool('enabled') ? ' checked' : ''}><span>Require authentication for data</span></label>
            <label class="field full"><span>Shared username</span><input name="username" value="${esc(auth.str('username', 'admin'))}" required autocomplete="off"></label>
            <label class="field full"><span>Shared password</span><input name="password" type="password" value="${esc(auth.str('password'))}" autocomplete="new-password"><small>Stored in settings.toml as plain text — prefer local accounts or API keys. Leave empty to disable.</small></label>
            <label class="field full"><span>API keys</span><textarea name="api_keys" rows="3" spellcheck="false" placeholder="One key per line">${esc(apiKeys.join('\n'))}</textarea><small>Send as <code>X-API-Key</code> or <code>Authorization: Bearer &lt;key&gt;</code>.</small></label>
            <label class="field full"><span>Account database</span><input name="database" value="${esc(dbPath)}" required autocomplete="off"><small>SQLite path for local accounts; relative paths resolve under the workspaces folder.</small></label>
            <div class="field full form-actions"><button class="btn btn-primary" type="submit">Save security settings</button></div>
          </form>
          <p class="form-error" id="security-error" role="alert"></p>
        </div>
        <div class="panel">
          <h2>Protection overview</h2>
          <div class="table-wrap">
            <table class="data-table">
              <tbody>
                <tr><th scope="row">Admin &amp; API</th><td>Always protected</td></tr>
                <tr><th scope="row">Data routes</th><td>${auth.bool('enabled') ? 'Protected unless public' : 'Open while authentication is disabled'}</td></tr>
                <tr><th scope="row">Local accounts</th><td>${users.length}</td></tr>
                <tr><th scope="row">API keys</th><td>${apiKeys.filter((k) => k.trim()).length}</td></tr>
              </tbody>
            </table>
          </div>
          <p class="muted small">Users are managed in <strong>Users &amp; Roles</strong>; service, workspace, and layer permissions are managed in <strong>Access</strong>. OGC clients can send HTTP Basic credentials from a local account or send an API key.</p>
        </div>
      </div>
    </section>

    <section data-panel="accounts"${activeTab === 'accounts' ? '' : ' hidden'}>
      <div class="two-col">
        <div class="panel">
          <h2>Create user</h2>
          <p class="muted">Create a user here, then grant service and layer permissions in the <strong>Access</strong> tab.</p>
          <form id="account-create-form" class="form-grid" novalidate>
            <label class="field"><span>Username</span><input name="username" required minlength="3" maxlength="32" pattern="[A-Za-z0-9._-]+" placeholder="e.g. surveyor" autocomplete="off"><small>3–32 characters: letters, digits, dot, dash or underscore.</small></label>
            <label class="field"><span>Password</span><input name="password" type="password" required minlength="8" autocomplete="new-password"><small>At least 8 characters.</small></label>
            <label class="field"><span>Confirm password</span><input name="confirm" type="password" required minlength="8" autocomplete="new-password"></label>
            <div class="field full form-actions"><button class="btn btn-primary" type="submit">Create user</button></div>
          </form>
          <p class="form-error" id="account-create-error" role="alert"></p>
        </div>
        <div class="panel">
          <h2>Account</h2>
          <p class="muted">${signedIn ? `Signed in as <strong>${esc(signedIn)}</strong>.` : 'Not signed in.'}</p>
          <form id="account-password-form" class="form-grid" novalidate>
            <label class="field"><span>Current password</span><input name="current_password" type="password" required autocomplete="current-password"></label>
            <label class="field"><span>New password</span><input name="new_password" type="password" required minlength="8" autocomplete="new-password"></label>
            <div class="field full form-actions">
              <button class="btn btn-primary" type="submit">Change password</button>
              <button class="btn" type="button" id="account-signout-btn">Sign out</button>
            </div>
          </form>
          <p class="form-error" id="account-password-error" role="alert"></p>
        </div>
      </div>
      <div class="panel">
        <h2>Users</h2>
        <div class="table-wrap">
          <table class="data-table">
            <thead><tr><th scope="col">Username</th><th scope="col">Role</th><th scope="col">Created</th><th scope="col">Actions</th></tr></thead>
            <tbody>${
              users.length
                ? users
                    .map(
                      (user) => `<tr>
                        <td><strong>${esc(user.username)}</strong></td>
                        <td><span class="badge${user.role === 'admin' ? '' : ' badge-neutral'}">${esc(user.role || 'user')}</span></td>
                        <td class="mono">${esc(user.created_at)}</td>
                        <td>${
                          user.role === 'admin'
                            ? '<span class="muted small">Protected</span>'
                            : `<div class="cell-actions"><button class="btn btn-sm" type="button" data-open-access="${user.id}">Access</button><button class="btn btn-sm btn-ghost-danger delete-user" type="button" data-account-id="${user.id}" data-username="${esc(user.username)}">Delete</button></div>`
                        }</td>
                      </tr>`,
                    )
                    .join('')
                : '<tr><td colspan="4" class="muted">No accounts yet.</td></tr>'
            }</tbody>
          </table>
        </div>
      </div>
    </section>

    <section data-panel="access"${activeTab === 'access' ? '' : ' hidden'}>
      <div class="panel">
        <h2>Service access</h2>
        <p class="muted">Service levels are cumulative: read &lt; write &lt; delete. A user also needs workspace access below.</p>
        <div class="table-wrap">
          <table class="data-table">
            <thead><tr><th scope="col">User</th><th scope="col">Granted services</th><th scope="col">Action</th></tr></thead>
            <tbody>${
              users.length
                ? users.map((user) => serviceAccessRow(user, services)).join('')
                : '<tr><td colspan="3" class="muted">No accounts yet.</td></tr>'
            }</tbody>
          </table>
        </div>
      </div>
      <div class="panel">
        <h2>Workspace &amp; layer access</h2>
        <p class="muted">Workspaces a user can see. Layers restrict access inside those workspaces; empty means all layers.</p>
        <div class="table-wrap">
          <table class="data-table">
            <thead><tr><th scope="col">User</th><th scope="col">Allowed workspaces &amp; layers</th><th scope="col">Action</th></tr></thead>
            <tbody>${
              users.length
                ? users.map((user) => workspaceAccessRow(user)).join('')
                : '<tr><td colspan="3" class="muted">No accounts yet.</td></tr>'
            }</tbody>
          </table>
        </div>
      </div>
    </section>

    <dialog id="service-access-dialog" class="modal">
      <form id="service-access-form">
        <h2>Service access</h2>
        <p id="service-access-user" class="muted"></p>
        <div id="service-access-fields"></div>
        <p class="form-error" id="service-access-error" role="alert"></p>
        <div class="dialog-actions">
          <button type="button" class="btn" data-close>Cancel</button>
          <button type="submit" class="btn btn-primary">Save service access</button>
        </div>
      </form>
    </dialog>

    <dialog id="workspace-access-dialog" class="modal wide">
      <form id="workspace-access-form">
        <h2>Workspace access</h2>
        <p id="workspace-access-user" class="muted"></p>
        <div id="workspace-access-fields"></div>
        <p class="form-error" id="workspace-access-error" role="alert"></p>
        <div class="dialog-actions">
          <button type="button" class="btn" data-close>Cancel</button>
          <button type="submit" class="btn btn-primary">Save workspace access</button>
        </div>
      </form>
    </dialog>
`;

  if (flash) showFlash(flash.type, flash.message);

  const tabButtons = Array.from(root.querySelectorAll('.tab-btn'));
  const panels = Array.from(root.querySelectorAll('[data-panel]'));
  for (const btn of tabButtons) {
    btn.addEventListener('click', () => {
      const tab = btn.dataset.tab;
      for (const b of tabButtons) b.setAttribute('aria-selected', String(b.dataset.tab === tab));
      for (const panel of panels) panel.hidden = panel.dataset.panel !== tab;
      state.dirty = false;
      const url = new URL(location.href);
      if (tab === 'server') url.searchParams.delete('tab');
      else url.searchParams.set('tab', tab);
      history.replaceState({}, '', url);
    });
  }

  const rerender = (tab, type, message) => renderSettingsTab(root, tab, { type, message });

  /* Server */
  const serverForm = $('#server-form');
  const serverError = $('#server-error');
  serverForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    serverError.textContent = '';
    const port = Number(serverForm.elements.port.value);
    const maxConcurrency = Number(serverForm.elements.max_concurrency.value);
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      serverError.textContent = 'Port must be between 1 and 65535.';
      return;
    }
    if (!Number.isInteger(maxConcurrency) || maxConcurrency < 1) {
      serverError.textContent = 'Max concurrency must be at least 1.';
      return;
    }
    try {
      const updated = setSectionFields(settingsText, 'server', {
        port: String(port),
        max_concurrency: String(maxConcurrency),
      });
      const result = await putSettings(updated);
      if (result.restart_required) {
        await rerender('server', 'warning', 'Server settings saved. Restart Hayaku to apply the new port.');
      } else {
        await rerender('server', 'success', 'Server settings saved.');
      }
    } catch (err) {
      serverError.textContent = err.message;
    }
  });

  /* Cache */
  const cacheForm = $('#cache-form');
  const cacheError = $('#cache-error');
  cacheForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    cacheError.textContent = '';
    const maxTiles = Number(cacheForm.elements.max_tiles.value);
    const maxAge = Number(cacheForm.elements.max_age_seconds.value);
    const diskMax = Number(cacheForm.elements.disk_max_mb.value);
    if (!Number.isInteger(maxTiles) || maxTiles < 1) {
      cacheError.textContent = 'Max tiles must be at least 1.';
      return;
    }
    if (!Number.isInteger(maxAge) || maxAge < 0 || !Number.isInteger(diskMax) || diskMax < 0) {
      cacheError.textContent = 'Max age and disk cache values must be 0 or greater.';
      return;
    }
    try {
      const updated = setSectionFields(settingsText, 'cache', {
        max_tiles: String(maxTiles),
        max_age_seconds: String(maxAge),
        disk_max_mb: String(diskMax),
      });
      await putSettings(updated);
      await rerender('cache', 'success', 'Cache settings saved.');
    } catch (err) {
      cacheError.textContent = err.message;
    }
  });

  /* Security */
  const securityForm = $('#security-form');
  const securityError = $('#security-error');
  securityForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    securityError.textContent = '';
    const enabled = securityForm.elements.enabled.checked;
    const username = securityForm.elements.username.value.trim();
    const password = securityForm.elements.password.value;
    const keys = securityForm.elements.api_keys.value
      .split('\n')
      .map((k) => k.trim())
      .filter(Boolean);
    const database = securityForm.elements.database.value.trim();
    if (!username) {
      securityError.textContent = 'Username must not be empty.';
      return;
    }
    if (password && password.length < 8) {
      securityError.textContent = 'Password must be at least 8 characters (or leave it empty).';
      return;
    }
    if (!database) {
      securityError.textContent = 'Account database path must not be empty.';
      return;
    }
    if (enabled && !password && keys.length === 0 && users.length === 0) {
      securityError.textContent =
        'Set a password or API key, or create an account, before enabling authentication.';
      return;
    }
    try {
      const updated = setSectionFields(settingsText, 'auth', {
        enabled: String(enabled),
        username: JSON.stringify(username),
        password: JSON.stringify(password),
        api_keys: JSON.stringify(keys),
        database: JSON.stringify(database),
      });
      await putSettings(updated);
      await rerender('security', 'success', 'Security settings saved.');
    } catch (err) {
      securityError.textContent = err.message;
    }
  });

  /* Accounts */
  const createForm = $('#account-create-form');
  const createError = $('#account-create-error');
  createForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    createError.textContent = '';
    const username = createForm.elements.username.value.trim();
    const password = createForm.elements.password.value;
    if (password !== createForm.elements.confirm.value) {
      createError.textContent = 'Passwords do not match.';
      return;
    }
    const submit = createForm.querySelector('[type="submit"]');
    submit.disabled = true;
    try {
      const account = await api('/accounts', { method: 'POST', body: { username, password } });
      await rerender('accounts', 'success', `User ${account.username} created. Next: open the Access tab to grant service, workspace, and layer permissions.`);
    } catch (err) {
      createError.textContent = err.message;
      submit.disabled = false;
    }
  });

  const userById = new Map(users.map((user) => [String(user.id), user]));
  const serviceDialog = $('#service-access-dialog');
  const serviceForm = $('#service-access-form');
  const serviceFields = $('#service-access-fields');
  const serviceDialogError = $('#service-access-error');
  let serviceUserId = null;
  for (const btn of root.querySelectorAll('.edit-service')) {
    btn.addEventListener('click', () => {
      const user = userById.get(btn.dataset.accountId);
      if (!user) return;
      serviceUserId = user.id;
      $('#service-access-user').textContent = `Choose which services ${user.username} can use.`;
      serviceFields.innerHTML = serviceSelects(services, user.permissions || {});
      serviceDialogError.textContent = '';
      serviceDialog.showModal();
    });
  }
  serviceDialog.querySelector('[data-close]').addEventListener('click', () => serviceDialog.close());
  serviceForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    const permissions = {};
    for (const service of services) {
      const value = serviceForm.querySelector(`select[name="perm_${service}"]`)?.value || 'none';
      if (value !== 'none') permissions[service] = value;
    }
    try {
      await api(`/accounts/${serviceUserId}`, { method: 'PUT', body: { permissions } });
      serviceDialog.close();
      await rerender('access', 'success', 'Service access updated.');
    } catch (err) {
      serviceDialogError.textContent = err.message;
    }
  });

  const workspaceDialog = $('#workspace-access-dialog');
  const workspaceForm = $('#workspace-access-form');
  const workspaceFields = $('#workspace-access-fields');
  const workspaceDialogError = $('#workspace-access-error');
  const wsNames = workspaces.map((ws) => ws.name);
  const allLayers = workspaces.flatMap((ws) => (ws.layers || []).map((layer) => `${ws.name}/${layer}`));
  let workspaceUserId = null;
  for (const btn of root.querySelectorAll('.edit-workspace')) {
    btn.addEventListener('click', () => {
      const user = userById.get(btn.dataset.accountId);
      if (!user) return;
      workspaceUserId = user.id;
      $('#workspace-access-user').textContent = `Choose which workspaces and layers ${user.username} can access.`;
      workspaceFields.innerHTML = `<div class="form-grid">
        <label class="field"><span>Workspaces</span>${multiSelect('workspaces', wsNames, user.workspaces || [], 'Workspaces')}<small>Ctrl/Cmd-click to select multiple. Empty means no workspace access.</small></label>
        <label class="field"><span>Layers</span>${multiSelect('layers', allLayers, user.layers || [], 'Layers')}<small>Ctrl/Cmd-click to select multiple. Empty means every layer in the selected workspaces.</small></label>
      </div>`;
      workspaceDialogError.textContent = '';
      workspaceDialog.showModal();
    });
  }
  workspaceDialog.querySelector('[data-close]').addEventListener('click', () => workspaceDialog.close());
  workspaceForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    const selected = (name) =>
      Array.from(workspaceForm.querySelector(`select[name="${name}"]`)?.selectedOptions || []).map((o) => o.value);
    try {
      await api(`/accounts/${workspaceUserId}`, {
        method: 'PUT',
        body: { workspaces: selected('workspaces'), layers: selected('layers') },
      });
      workspaceDialog.close();
      await rerender('access', 'success', 'Workspace and layer access updated.');
    } catch (err) {
      workspaceDialogError.textContent = err.message;
    }
  });

  for (const btn of root.querySelectorAll('.delete-user')) {
    btn.addEventListener('click', async () => {
      const name = btn.dataset.username;
      const ok = await confirmDialog({
        title: `Delete user "${name}"?`,
        message: 'This removes the account and revokes its access immediately. This cannot be undone.',
        okText: 'Delete user',
      });
      if (!ok) return;
      btn.disabled = true;
      try {
        await api(`/accounts/${btn.dataset.accountId}`, { method: 'DELETE' });
        await rerender('accounts', 'success', `User ${name} deleted.`);
      } catch (err) {
        showFlash('error', err.message);
        btn.disabled = false;
      }
    });
  }

  for (const btn of root.querySelectorAll('[data-open-access]')) {
    btn.addEventListener('click', () => {
      const url = new URL(location.href);
      url.searchParams.set('tab', 'access');
      history.replaceState({}, '', url);
      renderSettingsTab(root, 'access');
    });
  }

  const passwordForm = $('#account-password-form');
  const passwordError = $('#account-password-error');
  passwordForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    passwordError.textContent = '';
    try {
      const result = await api('/accounts/password', {
        method: 'POST',
        body: {
          current_password: passwordForm.elements.current_password.value,
          new_password: passwordForm.elements.new_password.value,
        },
      });
      if (result.token) setSessionToken(result.token);
      await rerender('accounts', 'success', 'Password changed.');
    } catch (err) {
      passwordError.textContent = err.message;
    }
  });
  $('#account-signout-btn').addEventListener('click', async () => {
    try {
      await api('/accounts/logout', { method: 'POST' });
    } finally {
      setSessionToken('');
      applySignedInUser('');
      location.href = '/admin/';
    }
  });

}
