import { api } from '../api.js';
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

function setAuthDatabase(text, value) {
  const line = `database = ${JSON.stringify(value)}`;
  const sectionStart = text.search(/^\[auth\]\s*$/m);
  if (sectionStart === -1) {
    const sep = text.endsWith('\n') ? '' : '\n';
    return `${text}${sep}\n[auth]\n${line}\n`;
  }
  const afterSection = text.slice(sectionStart);
  const nextSection = afterSection.slice(1).search(/^\[/m);
  const sectionEnd = nextSection === -1 ? text.length : sectionStart + 1 + nextSection;
  const section = text.slice(sectionStart, sectionEnd);
  const updated = /^database\s*=.*$/m.test(section)
    ? section.replace(/^database\s*=.*$/m, line)
    : section.replace(/^\[auth\]\s*$/m, `[auth]\n${line}`);
  return text.slice(0, sectionStart) + updated + text.slice(sectionEnd);
}

function currentDatabase(text) {
  const match = text.match(/^\[\s*auth\s*\][\s\S]*?^database\s*=\s*"([^"]*)"/m);
  return match ? match[1] : 'auth.sqlite';
}

export async function renderAccounts(root) {
  const [data, settingsText] = await Promise.all([api('/accounts'), api('/settings/config')]);
  const users = data.users || [];
  const signedIn = signedInUser();
  root.innerHTML =
    pageHeader({
      title: 'Users & Accounts',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Security' }, { label: 'Users & Accounts' }],
    }) +
    `<div class="two-col">
      <section class="panel">
        <h2>Create account</h2>
        <p class="muted">Local accounts are stored in the SQLite database below. Passwords are hashed before saving and can be used for Basic auth on protected data requests.</p>
        <form id="account-create-form" class="form-grid" novalidate>
          <label class="field"><span>Username</span><input name="username" required minlength="3" maxlength="32" pattern="[A-Za-z0-9._-]+" placeholder="e.g. surveyor" autocomplete="off"><small>3–32 characters: letters, digits, dot, dash or underscore.</small></label>
          <label class="field"><span>Password</span><input name="password" type="password" required minlength="8" autocomplete="new-password"><small>At least 8 characters.</small></label>
          <label class="field"><span>Confirm password</span><input name="confirm" type="password" required minlength="8" autocomplete="new-password"></label>
          <div class="field full form-actions">
            <button class="btn btn-primary" type="submit">Create account</button>
          </div>
        </form>
        <p class="form-error" id="account-create-error" role="alert"></p>
      </section>
      <section class="panel">
        <h2>Sign in</h2>
        <p class="muted">${
          signedIn
            ? `Currently signed in as <strong>${esc(signedIn)}</strong>.`
            : 'No account is signed in. Local admin remains available without sign-in.'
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
      </section>
    </div>
    <div class="two-col">
      <section class="panel">
        <h2>Account database</h2>
        <p class="muted">Saved as <code>[auth] database</code> in <code>settings.toml</code>. Relative paths resolve under the workspaces folder; absolute paths are used as-is.</p>
        <div class="form-grid">
          <label class="field full"><span>SQLite path</span><input id="auth-db-input" value="${esc(currentDatabase(settingsText))}" placeholder="auth.sqlite" autocomplete="off"><small>Current file: <code>${esc(data.database || 'auth.sqlite')}</code></small></label>
        </div>
        <p class="form-error" id="auth-db-error" role="alert"></p>
        <div class="form-actions">
          <button class="btn btn-primary" id="auth-db-save" type="button">Save database path</button>
        </div>
      </section>
      <section class="panel">
        <h2>Accounts</h2>
        <p class="muted">${users.length ? `${users.length} account${users.length === 1 ? '' : 's'} in the active database.` : 'No accounts in the active database yet.'}</p>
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
      </section>
    </div>`;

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
      showFlash('success', `Account ${account.username} created.`);
      await renderAccounts(root);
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
      showFlash('success', `Signed in as ${result.username}.`);
      await renderAccounts(root);
    } catch (err) {
      signinError.textContent = err.message;
    }
  });
  $('#account-signout-btn').addEventListener('click', async () => {
    applySignedInUser('');
    showFlash('success', 'Signed out.');
    await renderAccounts(root);
  });

  const dbInput = $('#auth-db-input');
  const dbError = $('#auth-db-error');
  const dbSave = $('#auth-db-save');
  dbSave.addEventListener('click', async () => {
    dbError.textContent = '';
    const value = dbInput.value.trim();
    if (!value) {
      dbError.textContent = 'Database path must not be empty.';
      return;
    }
    dbSave.disabled = true;
    try {
      const latest = await api('/settings/config');
      const updated = setAuthDatabase(latest, value);
      await api('/settings/config', {
        method: 'PUT',
        headers: { 'Content-Type': 'text/toml' },
        body: updated,
      });
      state.dirty = false;
      showFlash('success', `Account database set to ${value}.`);
      await renderAccounts(root);
    } catch (err) {
      dbError.textContent = err.message;
      dbSave.disabled = false;
    }
  });
}
