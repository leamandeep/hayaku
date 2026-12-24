import { api, state } from '../api.js';
import { pageHeader } from '../ui.js';
import { $, esc } from '../utils.js';

export async function renderLogs(root) {
  root.innerHTML =
    pageHeader({
      title: 'Logs',
      crumbs: [{ label: 'Home', href: '/' }, { label: 'Logs' }],
    }) +
    `<section class="panel">
      <div class="table-toolbar">
        <label class="field"><span>Level</span>
          <select id="log-level" aria-label="Filter by log level">
            <option value="">All levels</option>
            <option value="ERROR">ERROR</option>
            <option value="WARN">WARN</option>
            <option value="INFO">INFO</option>
            <option value="DEBUG">DEBUG</option>
          </select>
        </label>
        <label class="field search-field"><span>Search</span>
          <input type="search" id="log-search" placeholder="Filter log lines…" aria-label="Search log lines">
        </label>
        <label class="log-auto"><input type="checkbox" id="log-auto" checked> Auto-refresh</label>
        <button class="btn" id="log-refresh" type="button">Refresh</button>
        <span class="muted small" id="log-count"></span>
      </div>
      <div class="log-console" id="log-console" role="log" aria-live="polite" aria-label="Server log"></div>
    </section>`;

  const levelEl = $('#log-level');
  const searchEl = $('#log-search');
  const autoEl = $('#log-auto');
  const consoleEl = $('#log-console');
  const countEl = $('#log-count');
  let entries = [];
  let timer = null;

  function filtered() {
    const level = levelEl.value;
    const query = searchEl.value.trim().toLowerCase();
    return entries.filter((entry) => {
      if (level && entry.level !== level) return false;
      if (query && !entry.line.toLowerCase().includes(query)) return false;
      return true;
    });
  }

  function draw() {
    const list = filtered();
    const nearBottom = consoleEl.scrollHeight - consoleEl.scrollTop - consoleEl.clientHeight < 40;
    countEl.textContent = `${list.length} of ${entries.length} lines`;
    if (!list.length) {
      consoleEl.innerHTML = '<div class="empty-state">No log lines match the current filter.</div>';
      return;
    }
    consoleEl.innerHTML = list
      .map(
        (entry) =>
          `<div class="log-line log-${esc(entry.level.toLowerCase())}">${esc(entry.line)}</div>`,
      )
      .join('');
    if (nearBottom) consoleEl.scrollTop = consoleEl.scrollHeight;
  }

  async function refresh() {
    try {
      const data = await api('/logs');
      entries = data.entries || [];
      draw();
    } catch (err) {
      consoleEl.innerHTML = `<div class="empty-state">${esc(err.message)}</div>`;
    }
  }

  function updatePolling() {
    if (timer) {
      clearInterval(timer);
      timer = null;
    }
    if (autoEl.checked) {
      timer = setInterval(refresh, 1500);
    }
  }
  state.pageCleanup = () => {
    if (timer) clearInterval(timer);
    timer = null;
  };

  levelEl.addEventListener('change', draw);
  searchEl.addEventListener('input', draw);
  autoEl.addEventListener('change', updatePolling);
  $('#log-refresh').addEventListener('click', refresh);

  await refresh();
  consoleEl.scrollTop = consoleEl.scrollHeight;
  updatePolling();
}
