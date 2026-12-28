import { ADMIN, api, setSessionToken } from '../api.js';
import { $, esc } from '../utils.js';

export function renderLogin(root) {
  root.hidden = false;
  root.innerHTML = `
    <div class="login-card">
      <a class="brand" href="${ADMIN}/">
        <span class="brand-mark brand-slot" aria-hidden="true">H</span>
        Hayaku <span class="brand-sub">admin</span>
      </a>
      <h1>Sign in</h1>
      <p class="muted">Sign in with your Hayaku account. First run login: <code>admin</code> / <code>123456</code> — change it under Settings → Users &amp; Roles.</p>
      <form id="login-form" class="form-grid" novalidate>
        <label class="field full"><span>Username</span><input name="username" required autocomplete="username" autofocus></label>
        <label class="field full"><span>Password</span><input name="password" type="password" required autocomplete="current-password"></label>
        <div class="field full form-actions"><button class="btn btn-primary" type="submit">Sign in</button></div>
      </form>
      <p class="form-error" id="login-error" role="alert"></p>
    </div>`;

  const form = $('#login-form');
  const error = $('#login-error');
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    error.textContent = '';
    const submit = form.querySelector('[type="submit"]');
    submit.disabled = true;
    try {
      const result = await api('/accounts/login', {
        method: 'POST',
        body: {
          username: form.elements.username.value.trim(),
          password: form.elements.password.value,
        },
      });
      setSessionToken(result.token);
      const here = location.pathname + location.search;
      location.href = here.startsWith(ADMIN) && here !== ADMIN && here !== `${ADMIN}/` ? here : `${ADMIN}/`;
    } catch (err) {
      error.textContent = err.message;
      submit.disabled = false;
    }
  });
}
