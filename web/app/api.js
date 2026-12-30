import { esc, formatBytes } from './utils.js';

export const ADMIN = '/admin';

export const state = {
  pageCleanup: null,
  dirty: false,
  me: null,
  status: null,
  previewMap: null,
  previewTileSource: null,
  previewLayer: null,
};
const TOKEN_KEY = 'hayaku.token';

export function getSessionToken() {
  try {
    return sessionStorage.getItem(TOKEN_KEY) || '';
  } catch {
    return '';
  }
}

export function setSessionToken(token) {
  try {
    if (token) sessionStorage.setItem(TOKEN_KEY, token);
    else sessionStorage.removeItem(TOKEN_KEY);
  } catch {
    // sessionStorage unavailable: the HttpOnly cookie still carries the session.
  }
}

export async function api(path, options = {}) {
  const opts = { ...options };
  if (opts.body != null && typeof opts.body !== 'string') {
    opts.headers = { 'Content-Type': 'application/json', ...(opts.headers || {}) };
    opts.body = JSON.stringify(opts.body);
  }
  const token = getSessionToken();
  if (token) opts.headers = { ...(opts.headers || {}), 'X-Session-Token': token };
  const res = await fetch('/api' + path, opts);
  const ct = res.headers.get('content-type') || '';
  const data = ct.includes('application/json') ? await res.json() : await res.text();
  if (!res.ok) {
    const message =
      typeof data === 'string' ? data : data.error || data.message || JSON.stringify(data);
    throw new Error(message || `Request failed (${res.status})`);
  }
  return data;
}

export function escapeHtmlEntities(s) {
  return esc(s);
}

export const ACCEPT_UPLOAD = '.tif,.tiff,.gpkg,.geojson,.json,.shp,.shx,.dbf,.prj,.cpg,.qix,.sbn,.sbx,.zip';

export async function uploadFiles(ws, files) {
  const fd = new FormData();
  for (const file of files) fd.append('files', file, file.name);
  const token = getSessionToken();
  const res = await fetch(`/api/workspaces/${encodeURIComponent(ws)}/upload`, {
    method: 'POST',
    headers: token ? { 'X-Session-Token': token } : {},
    body: fd,
  });
  const ct = res.headers.get('content-type') || '';
  const data = ct.includes('application/json') ? await res.json() : await res.text();
  if (!res.ok) {
    const message = typeof data === 'string' ? data : data.error || data.message || JSON.stringify(data);
    throw new Error(message || `Upload failed (${res.status})`);
  }
  return data.files || [];
}

export function primaryUploadedPath(files) {
  const shp = files.find((f) => f.name.toLowerCase().endsWith('.shp'));
  return (shp || files[0]).path;
}

export function fileStem(name) {
  return name.replace(/\.[^.]+$/, '');
}

export function uploadListHtml(files) {
  return files
    .map((f) => `<li><code>${esc(f.path)}</code> (${esc(formatBytes(f.size))})</li>`)
    .join('');
}


export function parseLocation() {
  let path = location.pathname;
  if (path.startsWith(ADMIN)) path = path.slice(ADMIN.length);
  if (!path) path = '/';
  return { path, query: new URLSearchParams(location.search) };
}
