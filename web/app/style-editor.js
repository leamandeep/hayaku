import { esc } from './utils.js';

const STYLE_FIELDS = [
  { key: 'fill', label: 'Fill colour', placeholder: '#407dc8', hint: 'Polygons and points. Hex: #rgb, #rrggbb or #rrggbbaa.' },
  { key: 'stroke', label: 'Stroke colour', placeholder: '#19468c', hint: 'Lines, outlines and label colour.' },
  { key: 'width', label: 'Width', type: 'number', attrs: 'min="0.5" step="0.5"', placeholder: '1', hint: 'Line width and point size in pixels.' },
  { key: 'opacity', label: 'Opacity', type: 'number', attrs: 'min="0" max="1" step="0.05"', placeholder: '1', hint: '0–1 multiplier on all style colours.' },
  { key: 'min_zoom', label: 'Min zoom', type: 'number', attrs: 'min="0" max="24" step="1"', placeholder: '0', hint: 'Hide the layer below this zoom.' },
  { key: 'max_zoom', label: 'Max zoom', type: 'number', attrs: 'min="0" max="24" step="1"', placeholder: '24', hint: 'Hide the layer above this zoom.' },
  { key: 'label', label: 'Label field', placeholder: 'e.g. name', hint: 'Feature property rendered as an ASCII label.' },
];

const COLOR_RE = /^#?(?:[0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;

function fieldValue(style, key) {
  const value = style && style[key];
  return value == null ? '' : String(value);
}

export function styleEditorHtml(style = {}, { idPrefix = 'style' } = {}) {
  const fields = STYLE_FIELDS.map((field) => {
    const type = field.type || 'text';
    const attrs = field.attrs ? ` ${field.attrs}` : '';
    const value = esc(fieldValue(style, field.key));
    return `<label class="field"><span>${esc(field.label)}</span><input id="${esc(idPrefix)}-${esc(field.key)}" name="${esc(idPrefix)}_${esc(field.key)}" type="${type}"${attrs} data-style-field="${esc(field.key)}" value="${value}" placeholder="${esc(field.placeholder || '')}" autocomplete="off"><small>${esc(field.hint || '')}</small></label>`;
  }).join('');
  return `<div class="style-editor" data-style-editor>
    <div class="form-grid">${fields}</div>
    <div class="upload-row">
      <button type="button" class="btn" data-style-upload-btn>Import style JSON…</button>
      <input type="file" accept=".json,application/json" hidden data-style-file>
      <button type="button" class="btn" data-style-clear>Clear style</button>
      <span class="upload-status" data-style-status>Optional. Import a Hayaku style JSON file to fill these fields.</span>
    </div>
  </div>`;
}

export function wireStyleEditor(container, { onError } = {}) {
  if (!container) return;
  const uploadBtn = container.querySelector('[data-style-upload-btn]');
  const fileInput = container.querySelector('[data-style-file]');
  const clearBtn = container.querySelector('[data-style-clear]');
  const status = container.querySelector('[data-style-status]');
  const report = (message) => {
    if (onError) onError(message);
    else if (status) status.textContent = message;
  };
  uploadBtn.addEventListener('click', () => fileInput.click());
  fileInput.addEventListener('change', async () => {
    const file = (fileInput.files || [])[0];
    if (!file) return;
    try {
      const style = parseStyleJson(await file.text());
      fillStyleEditor(container, style);
      status.textContent = `Imported ${file.name}. Save the layer to apply it.`;
      if (onError) onError('');
    } catch (err) {
      report(err.message);
    } finally {
      fileInput.value = '';
    }
  });
  clearBtn.addEventListener('click', () => {
    fillStyleEditor(container, {});
    status.textContent = 'Style fields cleared. Save the layer to remove its style.';
    if (onError) onError('');
  });
}

export function fillStyleEditor(container, style = {}) {
  for (const input of container.querySelectorAll('[data-style-field]')) {
    const key = input.getAttribute('data-style-field');
    input.value = fieldValue(style, key);
  }
}

export function styleFormKey(container) {
  if (!container) return '';
  return Array.from(container.querySelectorAll('[data-style-field]'))
    .map((input) => input.value.trim())
    .join('|');
}

export function readStyleEditor(container) {
  const style = {};
  for (const input of container.querySelectorAll('[data-style-field]')) {
    const key = input.getAttribute('data-style-field');
    const raw = input.value.trim();
    if (!raw) continue;
    if (key === 'fill' || key === 'stroke') {
      if (!COLOR_RE.test(raw)) {
        throw new Error(`${key} must be a hex colour like #407dc8.`);
      }
      style[key] = raw;
    } else if (key === 'width') {
      const value = Number(raw);
      if (!Number.isFinite(value) || value <= 0) throw new Error('width must be greater than 0.');
      style.width = value;
    } else if (key === 'opacity') {
      const value = Number(raw);
      if (!Number.isFinite(value) || value < 0 || value > 1) {
        throw new Error('opacity must be between 0 and 1.');
      }
      style.opacity = value;
    } else if (key === 'min_zoom' || key === 'max_zoom') {
      const value = Number(raw);
      if (!Number.isInteger(value) || value < 0 || value > 24) {
        throw new Error(`${key} must be a whole number from 0 to 24.`);
      }
      style[key] = value;
    } else if (key === 'label') {
      style.label = raw;
    }
  }
  if (style.min_zoom != null && style.max_zoom != null && style.min_zoom > style.max_zoom) {
    throw new Error('min_zoom cannot exceed max_zoom.');
  }
  return Object.keys(style).length ? style : null;
}

export function parseStyleJson(text) {
  let raw;
  try {
    raw = JSON.parse(text);
  } catch {
    throw new Error('Style file is not valid JSON.');
  }
  const source = raw && typeof raw === 'object' && raw.style && typeof raw.style === 'object' ? raw.style : raw;
  if (!source || typeof source !== 'object' || Array.isArray(source)) {
    throw new Error('Style JSON must be an object.');
  }
  const aliases = {
    fill: ['fill'],
    stroke: ['stroke'],
    width: ['width'],
    opacity: ['opacity'],
    min_zoom: ['min_zoom', 'minZoom'],
    max_zoom: ['max_zoom', 'maxZoom'],
    label: ['label'],
  };
  const out = {};
  for (const [key, names] of Object.entries(aliases)) {
    const name = names.find((n) => source[n] != null && source[n] !== '');
    if (name) out[key] = source[name];
  }
  if (!Object.keys(out).length) {
    throw new Error('Style JSON has no recognised fields (fill, stroke, width, opacity, min_zoom, max_zoom, label).');
  }
  for (const key of ['fill', 'stroke']) {
    if (out[key] != null && (typeof out[key] !== 'string' || !COLOR_RE.test(out[key].trim()))) {
      throw new Error(`${key} in style JSON must be a hex colour.`);
    }
  }
  for (const key of ['width', 'opacity', 'min_zoom', 'max_zoom']) {
    if (out[key] != null) out[key] = Number(out[key]);
  }
  if (out.width != null && (!Number.isFinite(out.width) || out.width <= 0)) {
    throw new Error('width in style JSON must be greater than 0.');
  }
  if (out.opacity != null && (!Number.isFinite(out.opacity) || out.opacity < 0 || out.opacity > 1)) {
    throw new Error('opacity in style JSON must be between 0 and 1.');
  }
  for (const key of ['min_zoom', 'max_zoom']) {
    if (out[key] != null && (!Number.isInteger(out[key]) || out[key] < 0 || out[key] > 24)) {
      throw new Error(`${key} in style JSON must be a whole number from 0 to 24.`);
    }
  }
  if (out.min_zoom != null && out.max_zoom != null && out.min_zoom > out.max_zoom) {
    throw new Error('min_zoom cannot exceed max_zoom.');
  }
  return out;
}
