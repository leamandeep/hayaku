import { api, state } from '../api.js';
import { pageHeader, showFlash } from '../ui.js';
import { $, esc } from '../utils.js';

const USER_KEY = 'hayaku.user';

export function signedInUser() {
  try {
    return localStorage.getItem(USER_KEY) || '';
  } catch {
    return '';
  }
}

export function applySignedInUser(username) {
  const chip = $('#user-chip');
  if (!chip) return;
  chip.textContent = username || 'Local admin';
  chip.title = username ? `Signed in as ${username}` : 'Local admin — create or sign in to an account';
  try {
    if (username) localStorage.setItem(USER_KEY, username);
    else localStorage.removeItem(USER_KEY);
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
  const signedIn = signedInUser();
  const apiKeys = auth.keys('api_keys');
  const dbPath = auth.str('database', 'auth.sqlite');

  const tabs = [
    ['server', 'Server'],
    ['cache', 'Cache'],
    ['security', 'Security'],
    ['accounts', 'Accounts'],
    ['file', 'settings.toml'],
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
          <p class="muted">When enabled, the admin UI and <code>/api/*</code> require credentials, and workspace data requires credentials unless marked <code>[access] public = true</code>. <code>/health</code> stays open.</p>
          <form id="security-form" class="form-grid" novalidate>
            <label class="field full checkbox"><input type="checkbox" name="enabled"${auth.bool('enabled') ? ' checked' : ''}><span>Require authentication</span></label>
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
                <tr><th scope="row">Status</th><td>${auth.bool('enabled') ? '<strong>Enabled</strong>' : '<span class="muted">Disabled — everything is open</span>'}</td></tr>
                <tr><th scope="row">Admin &amp; API</th><td>${auth.bool('enabled') ? 'Protected' : 'Open'}</td></tr>
                <tr><th scope="row">Private data</th><td>${auth.bool('enabled') ? 'Protected' : 'Open'}</td></tr>
                <tr><th scope="row">Local accounts</th><td>${users.length}</td></tr>
                <tr><th scope="row">API keys</th><td>${apiKeys.filter((k) => k.trim()).length}</td></tr>
              </tbody>
            </table>
          </div>
          <p class="muted small">Data access per workspace/layer is configured in each workspace and layer's <code>[access]</code> settings.</p>
        </div>
      </div>
    </section>

    <section data-panel="accounts"${activeTab === 'accounts' ? '' : ' hidden'}>
      <div class="two-col">
        <div class="panel">
          <h2>Create account</h2>
          <p class="muted">Local accounts are stored hashed in <code>${esc(dbPath)}</code> and work with HTTP Basic auth.</p>
          <form id="account-create-form" class="form-grid" novalidate>
            <label class="field"><span>Username</span><input name="username" required minlength="3" maxlength="32" pattern="[A-Za-z0-9._-]+" placeholder="e.g. surveyor" autocomplete="off"><small>3–32 characters: letters, digits, dot, dash or underscore.</small></label>
            <label class="field"><span>Password</span><input name="password" type="password" required minlength="8" autocomplete="new-password"><small>At least 8 characters.</small></label>
            <label class="field"><span>Confirm password</span><input name="confirm" type="password" required minlength="8" autocomplete="new-password"></label>
            <div class="field full form-actions"><button class="btn btn-primary" type="submit">Create account</button></div>
          </form>
          <p class="form-error" id="account-create-error" role="alert"></p>
        </div>
        <div class="panel">
          <h2>Sign in</h2>
          <p class="muted">${
            signedIn
              ? `Currently signed in as <strong>${esc(signedIn)}</strong>.`
              : 'No account is signed in. When authentication is enabled above, the browser prompts for credentials before the admin UI loads.'
          }</p>
          <form id="account-signin-form" class="form-grid" novalidate>
            <label class="field"><span>Username</span><input name="username" required autocomplete="username" value="${esc(signedIn)}"></label>
            <label class="field"><span>Password</span><input name="password" type="password" required autocomplete="current-password"></label>
            <div class="field full form-actions">
              <button class="btn btn-primary" type="submit">Sign in</button>
              <button class="btn" type="button" id="account-signout-btn"${signedIn ? '' : ' disabled'}>Sign out</button>
            </div>
          </form>
          <p class="form-error" id="account-signin-error" role="alert"></p>
        </div>
      </div>
      <div class="panel">
        <h2>Accounts</h2>
        <div class="table-wrap">
          <table class="data-table">
            <thead><tr><th scope="col">Username</th><th scope="col">Created</th></tr></thead>
            <tbody>${
              users.length
                ? users
                    .map(
                      (user) =>
                        `<tr><td><strong>${esc(user.username)}</strong></td><td class="mono">${esc(user.created_at)}</td></tr>`,
                    )
                    .join('')
                : '<tr><td colspan="2" class="muted">No accounts yet.</td></tr>'
            }</tbody>
          </table>
        </div>
      </div>
    </section>

    <section data-panel="file"${activeTab === 'file' ? '' : ' hidden'}>
      <div class="panel">
        <h2>Raw settings.toml</h2>
        <p class="muted">Edit the full settings file directly. Saving writes <code>settings.toml</code> and applies changes immediately; a <code>server.port</code> change takes effect after restart.</p>
        <label class="field"><span>settings.toml</span><textarea id="settings-text" rows="14" spellcheck="false" aria-label="settings.toml contents">${esc(settingsText)}</textarea></label>
        <p class="form-error" id="file-error" role="alert"></p>
        <div class="form-actions">
          <button class="btn btn-primary" id="file-save" type="button">Save settings</button>
          <button class="btn" id="file-reset" type="button">Reset</button>
        </div>
      </div>
    </section>`;

  if (flash) showFlash(flash.type, flash.message);

  const tabButtons = Array.from(root.querySelectorAll('.tab-btn'));
  const panels = Array.from(root.querySelectorAll('[data-panel]'));
  for (const btn of tabButtons) {
    btn.addEventListener('click', () => {
      const tab = btn.dataset.tab;
      for (const b of tabButtons) b.setAttribute('aria-selected', String(b.dataset.tab === tab));
      for (const panel of panels) panel.hidden = panel.dataset.panel !== tab;
      state.dirty = false;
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
      await rerender('accounts', 'success', `Account ${account.username} created.`);
    } catch (err) {
      createError.textContent = err.message;
      submit.disabled = false;
    }
  });

  const signinForm = $('#account-signin-form');
  const signinError = $('#account-signin-error');
  signinForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    signinError.textContent = '';
    try {
      const result = await api('/accounts/login', {
        method: 'POST',
        body: {
          username: signinForm.elements.username.value.trim(),
          password: signinForm.elements.password.value,
        },
      });
      applySignedInUser(result.username);
      await rerender('accounts', 'success', `Signed in as ${result.username}.`);
    } catch (err) {
      signinError.textContent = err.message;
    }
  });
  $('#account-signout-btn').addEventListener('click', async () => {
    applySignedInUser('');
    await rerender('accounts', 'success', 'Signed out.');
  });

  /* Raw file */
  const textarea = $('#settings-text');
  const fileError = $('#file-error');
  const fileSave = $('#file-save');
  const fileReset = $('#file-reset');
  let savedText = settingsText;
  textarea.addEventListener('input', () => {
    state.dirty = textarea.value !== savedText;
    fileError.textContent = '';
  });
  fileReset.addEventListener('click', () => {
    textarea.value = savedText;
    fileError.textContent = '';
    state.dirty = false;
  });
  fileSave.addEventListener('click', async () => {
    fileError.textContent = '';
    fileSave.disabled = true;
    try {
      const result = await putSettings(textarea.value);
      savedText = textarea.value;
      state.dirty = false;
      await rerender(
        'file',
        result.restart_required ? 'warning' : 'success',
        result.restart_required
          ? 'settings.toml saved. Restart Hayaku to apply the new server.port.'
          : result.changed
            ? 'settings.toml saved and applied.'
            : 'settings.toml saved.',
      );
    } catch (err) {
      fileError.textContent = err.message;
      fileSave.disabled = false;
    }
  });
}
