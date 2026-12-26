"use strict";
// Stock Metadata Studio UI. State lives server-side (/api/workspace); previews live in the
// server cache (/api/assets/{uid}/...), so the page never holds base64 images in memory.
// The web version (webapp/) runs the same UI: webapp/web-backend.js answers /api/* inside the
// browser and sets window.SMS_WEB (thumbnails, file access).

const WEB = window.SMS_WEB || null;
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const LEGACY_ITEMS = 'sms.v2.items', LEGACY_OPTS = 'sms.v2.options';
const PREVIEW_PX = 1024;
const VECTOR_EXT = ['eps', 'ai'], VIDEO_EXT = ['mp4', 'mov', 'webm', 'm4v'], IMAGE_EXT = ['jpg', 'jpeg', 'png', 'webp', 'gif', 'bmp', 'avif', 'tif', 'tiff'];
const PROVIDERS = {
  // ID model diverifikasi 25 Des 2026 dari dokumentasi resmi penyedia. Rilis setelah itu: tombol "Ambil daftar terbaru".
  gemini: { label: 'Gemini', link: 'https://aistudio.google.com/apikey', hint: 'Untuk ratusan file: 3.8 Flash (seimbang) atau 3.5 Flash-Lite (paling murah). Helium paling baru, harganya 2× 3.8 Flash.',
    models: [
      { id: 'gemini-helium', note: 'Terbaru (18 Des 2026) · penerus 4 Hydrogen', group: 'Terbaru' },
      { id: 'gemini-3.8-flash', note: 'Rekomendasi · seimbang cepat/akurat', group: 'Untuk batch' },
      { id: 'gemini-3.5-flash-lite', note: 'Paling murah, untuk batch besar', group: 'Untuk batch' },
      { id: 'gemini-4-carbon', note: 'Penalaran berat · tier berbayar', group: 'Gemini 4' },
      { id: 'gemini-4-neon', note: 'Penalaran berat, lebih cepat · tier berbayar', group: 'Gemini 4' },
      { id: 'gemini-4-hydrogen', note: 'Digantikan Helium', group: 'Gemini 4' },
      { id: 'gemini-3.6-flash', note: 'Generasi sebelumnya', group: 'Generasi sebelumnya' },
    ] },
  openai: { label: 'OpenAI', link: 'https://platform.openai.com/api-keys', hint: 'GPT-6 Luna paling murah dan cukup untuk metadata. GPT-4o/4.1 dimatikan OpenAI 14 Jan 2027.',
    models: [
      { id: 'gpt-6-luna', note: 'Rekomendasi · paling murah, untuk batch', group: 'GPT-6' },
      { id: 'gpt-6.1-terra', note: 'Menengah', group: 'GPT-6' },
      { id: 'gpt-6.2-sol', note: 'Lebih akurat', group: 'GPT-6' },
      { id: 'gpt-6.3-astra', note: 'Paling cerdas · paling mahal', group: 'GPT-6' },
    ] },
  anthropic: { label: 'Claude', link: 'https://console.anthropic.com/settings/keys', hint: 'Opus 5.6 akurat; Haiku 5.5 sekitar 40× lebih murah per token untuk batch besar.',
    models: [
      { id: 'claude-opus-5-6', note: 'Terbaru · akurat', group: 'Terbaru' },
      { id: 'claude-sonnet-5-6', note: 'Terbaru · seimbang', group: 'Terbaru' },
      { id: 'claude-haiku-5-5', note: 'Paling murah, untuk batch besar', group: 'Terbaru' },
      { id: 'claude-fable-5-2', note: 'Paling cerdas · paling mahal', group: 'Terbaru' },
      { id: 'claude-opus-5-5', note: 'Generasi sebelumnya', group: 'Generasi sebelumnya' },
      { id: 'claude-sonnet-5-5', note: 'Generasi sebelumnya', group: 'Generasi sebelumnya' },
    ] },
  // Penyedia OpenAI-compatible. Pilih model yang menerima input gambar.
  meta: { label: 'Meta Muse', sub: 'Muse Spark · Ember · Wonder', link: 'https://dev.meta.ai', hint: 'Ember 1.1 paling murah untuk batch besar. Ketersediaan Meta Model API berbeda per negara.',
    models: [
      { id: 'muse-spark-1.3', note: 'Terbaru · seimbang', group: 'Muse' },
      { id: 'muse-ember-1.1', note: 'Paling murah, untuk batch besar', group: 'Muse' },
      { id: 'muse-wonder-1.0', note: 'Paling cerdas · paling mahal', group: 'Muse' },
    ] },
  openrouter: { label: 'OpenRouter', sub: 'Ratusan model, 1 key', link: 'https://openrouter.ai/keys', models: ['openai/gpt-6-luna', 'anthropic/claude-haiku-5.5', 'google/gemini-helium'],
    hint: 'Satu key untuk banyak penyedia. Daftar dari API hanya menampilkan model yang menerima gambar.' },
  xai: { label: 'xAI Grok', sub: 'Grok 4.7 vision', link: 'https://console.x.ai', hint: 'Grok 4.3 lebih murah untuk batch besar.',
    models: [{ id: 'grok-4.7', note: 'Terbaru', group: 'Grok' }, { id: 'grok-4.3', note: 'Lebih murah, untuk batch besar', group: 'Grok' }] },
  mistral: { label: 'Mistral', sub: 'Large 4 / Small 4 vision', link: 'https://console.mistral.ai/api-keys', hint: 'Small 4 paling murah untuk batch besar. Medium 3.5 dihentikan Mistral 30 Apr 2027.',
    models: [{ id: 'mistral-large-4', note: 'Terbaru · paling akurat', group: 'Mistral' }, { id: 'mistral-small-latest', note: 'Small 4 · paling murah', group: 'Mistral' }] },
  groq: { label: 'Groq', sub: 'Qwen 3.8 · sangat cepat', link: 'https://console.groq.com/keys', hint: 'Inferensi sangat cepat; kuota gratisnya punya rate limit ketat. Llama 4 sudah dimatikan Groq.',
    models: [{ id: 'qwen/qwen3.8-27b', note: 'Rekomendasi · vision', group: 'Groq' }, { id: 'meta-models/muse-spark-open', note: 'Muse Spark Open · vision', group: 'Groq' }] },
  ollama: { label: 'Ollama', sub: 'Lokal · gratis', link: 'https://ollama.com/search?c=vision', hint: 'Berjalan di komputer Anda, tanpa key dan tanpa biaya. Unduh modelnya dulu, mis.: ollama pull qwen3-vl',
    models: [
      { id: 'qwen3-vl', note: 'Rekomendasi · ±6 GB', group: 'Vision' },
      { id: 'gemma4', note: 'Google Gemma 4', group: 'Vision' },
      { id: 'qwen3.5', note: 'Qwen 3.5 multimodal', group: 'Vision' },
      { id: 'qwen2.5vl', note: 'Generasi sebelumnya', group: 'Vision' },
    ] },
  custom: { label: 'Kustom', sub: 'LM Studio, vLLM, dll.', link: '', models: [], hint: 'Endpoint apa pun yang kompatibel dengan OpenAI Chat Completions (mis. LM Studio http://localhost:1234/v1).' },
};
const SUBS = { gemini: 'Ada kuota gratis', openai: 'GPT-6 vision', anthropic: 'Opus · Sonnet · Haiku' };
const provLabel = (p) => PROVIDERS[p]?.label || settings?.providers?.[p]?.label || p;
const PRESET_KEYS = ['language', 'assetType', 'style', 'background', 'keywordTarget', 'titleMax', 'extraKeywords', 'hintTemplate', 'aiGenerated', 'aiModel'];
const EXTRA_FORMATS = [{ id: 'generic', label: 'Semua kolom (Excel)' }, { id: 'custom', label: 'Template kustom…' }];

let items = [];
let presets = [];
let batches = []; // jobs at a provider: {id, provider, model, at, done, cancelling, note, items: [{uid, has_image, options}]}
let sales = []; // imported reports: {name, kind: 'sales' | 'catalog', assets: [{t, f, k, n}]}
let selected = null;
let categories = [], platforms = [];
let settings = null, health = null;
let running = false, stopRequested = false, embedding = false;
let opts = {
  engine: 'ai', language: 'en', assetType: 'auto', style: 'none', background: 'none', keywordTarget: 45, titleMax: 70, extraKeywords: '', hintTemplate: '',
  aiGenerated: false, aiModel: '', exportFormat: 'adobe', vecteezyLicense: 'pro', queueFilter: 'all',
  useSales: true,
  folderPath: '', scanRecursive: false, scanEmbedded: true,
  customColumns: 'Filename = {filename}\nTitle = {title}\nDescription = {description_or_title}\nKeywords = {keywords}\nCategory = {category}', customDelim: ',', customBom: false,
};

// ------------------------------------------------------------------ utils
const uid = () => 'd' + Math.random().toString(36).slice(2, 10) + Date.now().toString(36);
const sleep = (ms) => new Promise(r => setTimeout(r, ms));
const extOf = (name) => (name.includes('.') ? name.split('.').pop().toLowerCase() : '');
const stemOf = (name) => (name.includes('.') ? name.slice(0, name.lastIndexOf('.')) : name).toLowerCase();
const kindFromExt = (ext) => VECTOR_EXT.includes(ext) || ext === 'svg' ? 'vector' : VIDEO_EXT.includes(ext) ? 'video' : 'photo';
const fmtNum = (n) => n >= 1e6 ? (n / 1e6).toFixed(2) + 'M' : n >= 1e4 ? Math.round(n / 1e3) + 'K' : n >= 1e3 ? (n / 1e3).toFixed(1) + 'K' : String(Math.round(n));
const fmtUsd = (v) => v >= 1 ? '$' + v.toFixed(2) : v >= 0.01 ? '$' + v.toFixed(3) : '$' + v.toFixed(4);
function el(tag, attrs = {}, ...children) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null) continue;
    if (k === 'class') n.className = v; else if (k === 'text') n.textContent = v; else if (k.startsWith('on')) n.addEventListener(k.slice(2), v); else n.setAttribute(k, v);
  }
  children.flat().forEach(c => c != null && n.append(c));
  return n;
}
function notify(msg, kind = 'success', target = '#notice') {
  const n = $(target); n.textContent = msg; n.className = `notice show ${kind}`;
  clearTimeout(n._t); if (kind !== 'error') n._t = setTimeout(() => n.className = 'notice', 7000);
}
async function api(path, body, method) {
  const init = body === undefined && !method ? {} : { method: method || 'POST', headers: { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) };
  const res = await fetch(path, init);
  const ct = res.headers.get('content-type') || '';
  const data = ct.includes('json') ? await res.json().catch(() => ({})) : null;
  if (!res.ok) { const e = new Error((data && data.error) || `HTTP ${res.status}`); e.status = res.status; e.quota = data?.quota || ''; e.retryAfter = data?.retry_after_ms || 0; throw e; }
  return data ?? res;
}
async function copyText(text, label) {
  try { await navigator.clipboard.writeText(text); }
  catch { const a = el('textarea'); a.value = text; a.style.cssText = 'position:fixed;opacity:0'; document.body.append(a); a.select(); document.execCommand('copy'); a.remove(); }
  notify(`${label} disalin.`);
}
const platformById = (id) => platforms.find(p => p.id === id);
const currentPlatform = () => platformById(opts.exportFormat) || platformById('adobe');

// ------------------------------------------------------------------ persistence (server)
let saveTimer = null, saving = false, dirty = false;
function slimItem(i) {
  const { retries, ...rest } = i;
  return { ...rest, status: rest.status === 'working' ? 'pending' : rest.status };
}
function workspaceDoc() { return { version: 3, items: items.map(slimItem), opts, presets, batches, sales: sales.map(({ name, kind, assets }) => ({ name, kind, assets })) }; }
function persist() { dirty = true; clearTimeout(saveTimer); saveTimer = setTimeout(flush, 500); }
async function flush() {
  if (saving) { clearTimeout(saveTimer); saveTimer = setTimeout(flush, 300); return; }
  if (!dirty) return;
  dirty = false; saving = true;
  try { await api('/api/workspace', workspaceDoc(), 'PUT'); }
  catch (e) { dirty = true; console.warn('Gagal menyimpan workspace', e); notify('Gagal menyimpan workspace: ' + e.message, 'error'); }
  finally { saving = false; }
}
async function restore() {
  const doc = await api('/api/workspace');
  if (Array.isArray(doc.items)) {
    items = doc.items.filter(i => i && i.uid);
    presets = Array.isArray(doc.presets) ? doc.presets : [];
    batches = Array.isArray(doc.batches) ? doc.batches.filter(b => b && b.id && Array.isArray(b.items)) : [];
    for (const i of items) if (i.status === 'batch' && !batches.some(b => b.id === i.batch)) leaveBatch(i);
    sales = Array.isArray(doc.sales) ? doc.sales.filter(s => s && Array.isArray(s.assets)) : [];
    Object.assign(opts, doc.opts || {});
    return false;
  }
  // First start on v0.4: import the v0.3 browser storage (metadata only; previews were never kept).
  let migrated = false;
  try {
    const old = JSON.parse(localStorage.getItem(LEGACY_ITEMS) || '[]');
    if (Array.isArray(old) && old.length) {
      items = old.filter(i => i && i.uid).map(i => ({ ...i, uid: /^[A-Za-z0-9_-]{4,64}$/.test(i.uid) ? i.uid : uid(), thumb: undefined, image: undefined, hasPreview: false, source: i.files?.length ? 'drop' : 'text' }));
      migrated = true;
    }
    Object.assign(opts, JSON.parse(localStorage.getItem(LEGACY_OPTS) || '{}'));
  } catch { /* ignore broken legacy data */ }
  dirty = true; await flush();
  if (migrated && !dirty) { localStorage.removeItem(LEGACY_ITEMS); localStorage.removeItem(LEGACY_OPTS); }
  return migrated;
}

// ------------------------------------------------------------------ media → JPEG preview
function drawToBlob(source, w, h, maxPx, quality) {
  const scale = Math.min(1, maxPx / Math.max(w, h));
  const cw = Math.max(1, Math.round(w * scale)), ch = Math.max(1, Math.round(h * scale));
  const c = el('canvas'); c.width = cw; c.height = ch;
  const ctx = c.getContext('2d'); ctx.fillStyle = '#fff'; ctx.fillRect(0, 0, cw, ch); ctx.drawImage(source, 0, 0, cw, ch);
  return new Promise((resolve, reject) => c.toBlob(b => b ? resolve(b) : reject(new Error('Gagal membuat pratinjau')), 'image/jpeg', quality));
}
function loadSvg(blob) {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(blob); const img = new Image();
    img.onload = () => resolve({ src: img, w: img.naturalWidth || 1024, h: img.naturalHeight || 1024, done: () => URL.revokeObjectURL(url) });
    img.onerror = () => { URL.revokeObjectURL(url); reject(new Error('SVG tidak bisa dirender')); };
    img.src = url;
  });
}
const BLANK_DETAIL = 0.15;
/** How much there is to see: mean edge strength on a small copy. ~0 for a plain or softly graded background. */
function detailOf(source, w, h) {
  const k = Math.min(1, 160 / Math.max(w, h)), cw = Math.max(2, Math.round(w * k)), ch = Math.max(2, Math.round(h * k));
  const c = el('canvas'); c.width = cw; c.height = ch;
  const g = c.getContext('2d', { willReadFrequently: true }); g.fillStyle = '#fff'; g.fillRect(0, 0, cw, ch); g.drawImage(source, 0, 0, cw, ch);
  const d = g.getImageData(0, 0, cw, ch).data, y = new Float32Array(cw * ch);
  for (let i = 0; i < y.length; i++) y[i] = 0.299 * d[i * 4] + 0.587 * d[i * 4 + 1] + 0.114 * d[i * 4 + 2];
  let sum = 0;
  for (let r = 1; r < ch; r++) for (let x = 1; x < cw; x++) {
    const i = r * cw + x;
    sum += Math.max(0, Math.abs(y[i] - y[i - 1]) - 12) + Math.max(0, Math.abs(y[i] - y[i - cw]) - 12);
  }
  return sum / y.length;
}
/** The most detailed of several moments: animations often open on an empty background and build up. */
async function loadVideoFrame(src, isUrl = false) {
  const url = isUrl ? src : URL.createObjectURL(src); const v = el('video'); v.muted = true; v.playsInline = true; v.preload = 'auto';
  const wait = (event, ms, start) => new Promise((resolve, reject) => {
    const end = (fn, arg) => { clearTimeout(t); v.removeEventListener(event, ok); v.removeEventListener('error', bad); fn(arg); };
    const ok = () => end(resolve), bad = () => end(reject, new Error('Codec video tidak didukung browser'));
    const t = setTimeout(() => end(reject, new Error('Video timeout')), ms);
    v.addEventListener(event, ok); v.addEventListener('error', bad); start();
  });
  const seek = (t, ms) => wait('seeked', ms, () => { v.currentTime = t; });
  try {
    await wait('loadedmetadata', 30000, () => { v.src = url; });
    // Recorded WebM has no duration until the end has been visited.
    if (!Number.isFinite(v.duration)) await seek(1e7, 15000).catch(() => {});
    const dur = Number.isFinite(v.duration) ? v.duration : v.currentTime || 2;
    const best = el('canvas'); let detail = -1; const stop = performance.now() + 20000;
    for (const t of [Math.min(1.5, dur * 0.3), dur * 0.25, dur * 0.5, dur * 0.7, dur * 0.85, dur * 0.95]) {
      const left = stop - performance.now();
      if (detail >= 0 && left <= 0) break;
      try { await seek(t, detail < 0 ? 30000 : left); } catch (e) { if (detail < 0) throw e; break; }
      // Audio plays but the picture codec is unknown: some browsers report success with a 0x0 frame.
      if (!v.videoWidth) throw new Error('Codec video tidak didukung browser');
      const score = detailOf(v, v.videoWidth, v.videoHeight);
      if (score <= detail) continue;
      const k = Math.min(1, PREVIEW_PX / Math.max(v.videoWidth, v.videoHeight));
      best.width = Math.max(1, Math.round(v.videoWidth * k)); best.height = Math.max(1, Math.round(v.videoHeight * k));
      best.getContext('2d').drawImage(v, 0, 0, best.width, best.height); detail = score;
    }
    return { src: best, w: best.width, h: best.height, detail, done: () => {} };
  } finally {
    // Detach the file first: a player still reading a revoked URL logs errors and keeps its buffers.
    v.removeAttribute('src'); v.load();
    if (!isUrl) URL.revokeObjectURL(url);
  }
}
/** The browser's own player first (hardware, instant); on the web, the bundled decoder for the rest. */
async function videoMedia(blob, rawUrl) {
  let native = null, error = null;
  try { native = await loadVideoFrame(rawUrl || blob, !!rawUrl); if (native.detail >= BLANK_DETAIL) return native; }
  catch (e) { error = e; }
  if (WEB && blob) {
    try {
      const c = await WEB.videoFrame(blob, PREVIEW_PX), detail = detailOf(c, c.width, c.height);
      if (!native || detail > native.detail) return { src: c, w: c.width, h: c.height, detail, done: () => {} };
    } catch (e) { error = e; }
  }
  if (native) return native;
  throw error;
}
async function makePreviewBlob(blob, ext, rawUrl) {
  let media;
  if (ext === 'svg') media = await loadSvg(blob);
  else if (VIDEO_EXT.includes(ext) || blob?.type?.startsWith('video/')) media = await videoMedia(blob, rawUrl);
  else { const bmp = await createImageBitmap(blob); media = { src: bmp, w: bmp.width, h: bmp.height, done: () => bmp.close() }; }
  try { return { blob: await drawToBlob(media.src, media.w, media.h, PREVIEW_PX, 0.88), width: media.w, height: media.h }; }
  finally { media.done(); }
}
/** A video whose saved preview is an empty background (taken by an older version): worth taking again. */
function hasBlankVideoPreview(item) {
  const src = item.hasPreview && VIDEO_EXT.includes(extOf(item.filename)) ? thumbUrl(item) : null;
  if (!src) return Promise.resolve(false);
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => resolve(detailOf(img, img.naturalWidth, img.naturalHeight) < BLANK_DETAIL); img.onerror = () => resolve(false);
    img.src = src;
  });
}
async function uploadPreview(item, blob) {
  const res = await fetch(`/api/assets/${item.uid}/preview`, { method: 'POST', headers: { 'Content-Type': 'image/jpeg' }, body: blob });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
  item.hasPreview = true; item.dhash = data.dhash || ''; item.thumbV = (item.thumbV || 0) + 1; item.previewFrom = 'browser'; item.previewError = '';
}
/** Server-side fallback for files the browser cannot decode: TIFF etc., or EPS/AI (embedded thumbnail). */
async function uploadSource(item, file) {
  const res = await fetch(`/api/assets/${item.uid}/source`, { method: 'POST', headers: { 'Content-Type': 'application/octet-stream' }, body: file });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || (res.status === 413 ? 'File terlalu besar untuk dibuat pratinjau.' : `HTTP ${res.status}`));
  item.hasPreview = true; item.dhash = data.dhash || ''; item.thumbV = (item.thumbV || 0) + 1; item.previewError = '';
  item.previewFrom = data.source === 'image' ? 'server' : (data.source || 'server'); // or ghostscript / embedded
}
/** Video with a codec WebView2 cannot play (HEVC, ProRes...): FFmpeg on the server takes a frame. */
async function uploadVideo(item, file) {
  const res = await fetch(`/api/assets/${item.uid}/video`, { method: 'POST', headers: { 'Content-Type': 'application/octet-stream' }, body: file });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
  item.hasPreview = true; item.dhash = data.dhash || ''; item.thumbV = (item.thumbV || 0) + 1; item.previewError = ''; item.previewFrom = 'ffmpeg';
}
const CODEC_HELP = WEB ? 'Video ini tidak bisa dibaca.' : 'Codec video ini (mis. HEVC/H.265 atau ProRes) tidak bisa dibaca WebView2.';
/** Thumbnail URL: the local server's cache, or (web) an object URL from browser storage. */
const thumbUrl = (item) => WEB ? WEB.thumbUrl(item.uid) : `/api/assets/${item.uid}/thumb?v=${item.thumbV || 0}`;

// ------------------------------------------------------------------ adding assets
function newItem(fields) {
  return { uid: uid(), filename: '', files: [], kind: 'photo', hint: '', hasPreview: false, dhash: '', orientation: 'none', status: 'pending', error: '',
    meta: null, releases: '', prompt: '', usage: {}, qc: null, source: 'drop', thumbV: 0, ...fields };
}
let adding = 0;
async function addFiles(fileList) { adding++; try { await importFiles(fileList); } finally { adding--; } }
async function importFiles(fileList) {
  const files = [...fileList].filter(f => f.size > 0);
  if (!files.length) return;
  const groups = new Map();
  for (const f of files) { const k = stemOf(f.name); if (!groups.has(k)) groups.set(k, []); groups.get(k).push(f); }
  const rank = (f) => { const e = extOf(f.name); return VECTOR_EXT.includes(e) ? 0 : e === 'svg' ? 1 : VIDEO_EXT.includes(e) ? 2 : 3; };
  const previewRank = (f) => { const e = extOf(f.name); return IMAGE_EXT.includes(e) ? 0 : e === 'svg' ? 1 : VIDEO_EXT.includes(e) ? 2 : 9; };
  let added = 0, attached = 0, noPreview = 0, failed = 0, n = 0;
  for (const [stem, group] of groups) {
    n++; if (n % 5 === 1) notify(`Menyiapkan pratinjau ${n}/${groups.size}…`, 'info');
    const main = [...group].sort((a, b) => rank(a) - rank(b))[0];
    const previewFile = [...group].sort((a, b) => previewRank(a) - previewRank(b))[0];
    const canPreview = previewRank(previewFile) < 9;
    const queued = items.find(i => i.filename === main.name && i.source !== 'folder');
    if (queued?.hasPreview && !await hasBlankVideoPreview(queued)) continue; // already in queue
    // A preview dropped later for an existing EPS item is attached to it (also replacing a low-res embedded thumbnail).
    const existing = items.find(i => stemOf(i.filename) === stem && (!i.hasPreview || i.previewFrom === 'embedded') && [...VECTOR_EXT, ...VIDEO_EXT].includes(extOf(i.filename)) && IMAGE_EXT.includes(extOf(main.name)));
    let prev = null, browserError = '';
    if (canPreview) { try { prev = await makePreviewBlob(previewFile, extOf(previewFile.name)); } catch (e) { browserError = e.message; console.warn(e); } }
    if (existing && prev) { try { await uploadPreview(existing, prev.blob); attached++; renderQueueItem(existing); } catch { failed++; } continue; }
    if (existing && canPreview && IMAGE_EXT.includes(extOf(previewFile.name))) { try { await uploadSource(existing, previewFile); attached++; renderQueueItem(existing); } catch { failed++; } continue; }
    // In the queue without a (useful) preview: dropping the file again retries it, keeping its metadata.
    const item = queued || newItem({ filename: main.name, files: group.map(f => f.name), kind: kindFromExt(extOf(main.name)) });
    if (prev) item.orientation = prev.width > prev.height * 1.05 ? 'landscape' : prev.height > prev.width * 1.05 ? 'portrait' : 'square';
    if (WEB) WEB.keepFile(item.uid, main); // web: the original, for "Tulis ke file" (download as ZIP)
    if (prev) { try { await uploadPreview(item, prev.blob); } catch (e) { failed++; console.warn(e); } }
    // Browser could not decode it (TIFF, CMYK oddities, EPS/AI): let the server try the original file.
    const sourceFile = !item.hasPreview && (canPreview && IMAGE_EXT.includes(extOf(previewFile.name)) ? previewFile : VECTOR_EXT.includes(extOf(main.name)) ? main : null);
    const videoFile = !item.hasPreview && !sourceFile && VIDEO_EXT.includes(extOf(previewFile.name)) ? previewFile : null;
    if (sourceFile) { try { await uploadSource(item, sourceFile); } catch (e) { item.previewError = e.message; console.warn(e); } }
    else if (videoFile && settings?.ffmpeg) {
      notify(`Mengambil frame dengan FFmpeg: ${videoFile.name}…`, 'info');
      try { await uploadVideo(item, videoFile); } catch (e) { item.previewError = e.message; console.warn(e); }
    }
    else if (videoFile) item.previewError = WEB && browserError ? browserError : CODEC_HELP;
    else if (!item.hasPreview && browserError) item.previewError = `Pratinjau gagal: ${browserError}`;
    if (!item.hasPreview) noPreview++;
    if (queued) { if (item.hasPreview) attached++; renderQueueItem(item); continue; }
    items.push(item); appendQueueRow(item); added++;
  }
  if (!selected && items.length) selected = items[0].uid;
  renderAll(); persist();
  const parts = [`${added} aset ditambahkan`];
  if (attached) parts.push(`${attached} pratinjau dipasangkan`);
  if (noPreview) parts.push(`${noPreview} tanpa pratinjau (AI hanya baca nama file/petunjuk)`);
  if (failed) parts.push(`${failed} pratinjau gagal disimpan`);
  notify(parts.join(' · ') + '. Klik Generate metadata untuk mulai.', noPreview || failed ? 'info' : 'success');
}
function addTextLines() {
  const lines = $('#textInput').value.split(/\r?\n/).map(s => s.trim()).filter(Boolean);
  if (!lines.length) return notify('Tulis minimal satu baris.', 'error');
  for (const line of lines.slice(0, 2000)) {
    const [a, b] = line.includes('|') ? line.split('|').map(s => s.trim()) : ['', line];
    items.push(newItem({ filename: a, kind: a ? kindFromExt(extOf(a)) : (opts.assetType === 'auto' ? 'photo' : opts.assetType), hint: b, source: 'text' }));
  }
  $('#textInput').value = '';
  if (!selected) selected = items[0].uid;
  renderAll(); persist(); notify(`${lines.length} aset teks ditambahkan.`);
}

// ------------------------------------------------------------------ folder mode
async function scanFolder() {
  const path = $('#folderPath').value.trim();
  if (!path) return notify(WEB ? 'Klik "Pilih…" untuk memilih folder dulu.' : 'Isi path folder dulu.', 'error');
  const b = $('#scanBtn'); b.disabled = true; b.textContent = 'Memindai…';
  try {
    const r = await api('/api/folder/scan', { path, recursive: opts.scanRecursive, read_embedded: opts.scanEmbedded });
    opts.folderPath = path;
    const byUid = new Map(items.map(i => [i.uid, i]));
    let added = 0, updated = 0, fromFile = 0;
    for (const a of r.assets) {
      const existing = byUid.get(a.uid);
      if (existing) {
        Object.assign(existing, { path: a.path, files: a.files, filename: existing.filename || a.filename }); updated++;
        if (a.browser_preview && await hasBlankVideoPreview(existing)) { existing.hasPreview = false; existing.needsBrowserPreview = true; }
        continue;
      }
      const item = newItem({ uid: a.uid, filename: a.filename, path: a.path, files: a.files, kind: a.kind, source: 'folder', hasPreview: a.server_preview, needsBrowserPreview: a.browser_preview });
      const em = a.embedded;
      if (em && em.title && em.keywords?.length) {
        item.meta = { title: em.title, description: em.description || '', keywords: em.keywords.map(k => k.toLowerCase()), category_id: 8, category: '', engine: 'file', model: '', warnings: ['Metadata dibaca dari file (IPTC/XMP). Kategori belum diisi — pilih kategori atau Generate ulang.'], usage: {} };
        item.status = 'done'; fromFile++;
      }
      items.push(item); added++;
    }
    if (!selected && items.length) selected = items[0].uid;
    renderAll(); persist();
    let msg = `${r.assets.length} aset ditemukan · ${added} baru · ${updated} sudah ada`;
    if (fromFile) msg += ` · ${fromFile} memakai metadata yang ada di file`;
    if (r.truncated) msg += ` · dibatasi ${r.limit} file pertama`;
    notify(msg + '.', r.truncated ? 'info' : 'success');
    prepareFolderPreviews();
  } catch (e) { notify(e.message, 'error'); }
  finally { b.disabled = false; b.textContent = 'Pindai folder'; }
}
let preparing = false;
/** Build server-side previews (dHash for duplicate checks) and browser-rendered SVG/video previews. */
async function prepareFolderPreviews() {
  if (preparing) return; preparing = true;
  try {
    const server = items.filter(i => i.source === 'folder' && i.hasPreview && !i.dhash);
    for (let k = 0; k < server.length; k += 12) {
      const chunk = server.slice(k, k + 12);
      notify(`Menyiapkan pratinjau ${Math.min(k + 12, server.length)}/${server.length}…`, 'info');
      try {
        const r = await api('/api/assets/ensure', { uids: chunk.map(i => i.uid) });
        for (const it of chunk) {
          const res = r.results[it.uid];
          if (res?.ok) { it.dhash = res.dhash || ''; if (res.source) it.previewFrom = res.source === 'image' ? 'server' : res.source; } else if (res) { it.hasPreview = false; it.previewError = res.error; }
        }
      } catch (e) { console.warn(e); break; }
      persist();
    }
    const browser = items.filter(i => i.source === 'folder' && i.needsBrowserPreview && !i.hasPreview);
    let done = 0;
    for (const it of browser) {
      notify(`Merender pratinjau SVG/video ${++done}/${browser.length}…`, 'info');
      try {
        const ext = extOf(it.files.find(f => ['svg', ...VIDEO_EXT].includes(extOf(f))) || it.filename);
        const rawUrl = `/api/assets/${it.uid}/raw`;
        let prev;
        if (VIDEO_EXT.includes(ext)) prev = WEB ? await makePreviewBlob(await WEB.rawFile(it.uid), ext) : await makePreviewBlob(null, ext, rawUrl);
        else prev = await makePreviewBlob(await (await fetch(rawUrl)).blob(), ext);
        await uploadPreview(it, prev.blob); it.needsBrowserPreview = false; renderQueueItem(it);
      } catch (e) {
        const isVideo = VIDEO_EXT.includes(extOf(it.filename));
        it.previewError = isVideo && !WEB ? CODEC_HELP : e.message; console.warn(e);
        if (isVideo && settings?.ffmpeg) {
          // The server reads the file from disk directly: no upload needed in folder mode.
          try {
            const res = (await api('/api/assets/ensure', { uids: [it.uid] })).results[it.uid];
            if (res?.ok) { it.hasPreview = true; it.dhash = res.dhash || ''; it.previewFrom = 'ffmpeg'; it.previewError = ''; it.needsBrowserPreview = false; it.thumbV = (it.thumbV || 0) + 1; renderQueueItem(it); }
            else if (res) it.previewError = res.error;
          } catch (e2) { it.previewError = e2.message; }
        }
      }
      persist();
    }
    if (server.length || browser.length) notify('Pratinjau siap. Klik Generate metadata.', 'success');
    renderQueue(); if (current()) renderEditor();
  } finally { preparing = false; }
}

// ------------------------------------------------------------------ generation
function requestOptions(item) {
  return {
    language: opts.language, asset_type: opts.assetType === 'auto' ? item.kind : opts.assetType, style: opts.style, background: opts.background,
    orientation: item.orientation || 'none', extra_keywords: opts.extraKeywords, keyword_target: +opts.keywordTarget || 45, title_max: +opts.titleMax || 70, ai_generated: !!opts.aiGenerated,
    ...bestSellerOptions(item),
  };
}
const hintFor = (item) => [opts.hintTemplate, item.hint].map(s => (s || '').trim()).filter(Boolean).join('. ');
function addUsage(item, meta, key) {
  const u = meta.usage || {};
  if (!u.input_tokens && !u.output_tokens) return;
  const slot = item.usage[key] || (item.usage[key] = { i: 0, o: 0 });
  slot.i += u.input_tokens || 0; slot.o += u.output_tokens || 0;
}
/** Takes over the AI's answer, with our own warnings about what the AI could not see. */
function adoptMeta(item, meta, usageKey) {
  if (meta.engine !== 'local' && !item.hasPreview && (item.hadImage || item.source !== 'text')) {
    // One specific warning instead of the server's generic "text only" line plus ours.
    meta.warnings = meta.warnings.filter(w => !/text only|hanya membaca teks/i.test(w));
    meta.warnings.unshift(noPreviewReason(item));
  } else if (meta.engine !== 'local' && item.previewFrom === 'embedded') {
    meta.warnings.unshift(`AI melihat thumbnail yang tersemat di file vektor (resolusi rendah). Untuk hasil lebih akurat, sertakan JPG pratinjau bernama sama${settings?.ghostscript ? '' : WEB ? ' atau pakai aplikasi desktop dengan Ghostscript agar file vektor dirender penuh' : ' atau pasang Ghostscript (gratis) agar file vektor dirender penuh'}.`);
  }
  if (copiesBestSeller(item, meta)) meta.warnings.push('Judul ini sama dengan judul aset terlaris Anda. Ubah agar tidak dianggap konten kembar.');
  addUsage(item, meta, usageKey);
  item.meta = meta; item.status = 'done'; item.reviewed = null;
}
/** @returns {outcome: 'ok' | 'error' | 'rate', error} */
async function processItem(item) {
  item.status = 'working'; item.error = ''; renderQueueItem(item); if (item.uid === selected) renderEditor();
  let outcome = 'ok', error = null;
  try {
    const meta = await api('/api/analyze', { filename: item.filename, hint: hintFor(item), asset_uid: item.hasPreview ? item.uid : null, engine: opts.engine, options: requestOptions(item) });
    adoptMeta(item, meta, meta.model || meta.engine);
    quickQc(item);
  } catch (e) {
    error = e;
    if (e.status === 429) { outcome = 'rate'; item.status = 'pending'; item.error = ''; }
    else {
      outcome = 'error'; item.status = 'error'; item.error = e.message || 'Gagal';
      if (e.status === 401 || /API key/i.test(item.error)) stopRequested = true; // no point retrying the rest
    }
  }
  renderQueueItem(item); updateCounts(); if (item.uid === selected) renderEditor(); persist();
  if (outcome !== 'rate') reviewReturn(item.uid);
  if (review.on && reviewItem() === item) renderReview(); // rewritten by a batch while on screen
  return { outcome, error };
}
function noPreviewReason(item) {
  const ext = extOf(item.filename);
  if (VECTOR_EXT.includes(ext)) return `AI hanya membaca nama file/petunjuk: ${(item.previewError || `${ext.toUpperCase()} ini tidak punya pratinjau tersemat.`).replace(/^[^:]+\.(eps|ai): /i, '')} Seret JPG bernama sama (${stemOf(item.filename)}.jpg)${settings?.ghostscript || WEB ? '' : ' atau pasang Ghostscript (gratis, lihat Pengaturan AI)'} lalu Generate ulang.`;
  if (VIDEO_EXT.includes(ext)) return `AI hanya membaca nama file/petunjuk: ${item.previewError || CODEC_HELP} ${settings?.ffmpeg ? 'Seret ulang file' : WEB ? 'Seret ulang file, atau seret JPG bernama sama (frame dari video)' : 'Pasang FFmpeg (gratis, lihat Pengaturan AI) dan seret ulang file, atau seret JPG bernama sama (frame dari video)'}, lalu Generate ulang.`;
  if (item.previewError) return `AI hanya membaca nama file/petunjuk — ${item.previewError}`;
  return 'AI hanya membaca nama file/petunjuk: pratinjau tidak tersimpan (mis. aset dari versi lama). Seret ulang file lalu Generate ulang.';
}
/** `wanted` lets a caller take an asset back before its turn comes. */
async function run(targets, wanted = () => true) {
  if (running) return;
  targets = targets.filter(i => i.status !== 'batch'); // already paid for: its result is on the way
  if (!targets.length) return notify('Tidak ada aset yang perlu diproses. Tambahkan aset atau pilih "Ulangi yang tampil".', 'info');
  if (opts.engine === 'ai' && settings && !settings.providers[settings.provider].usable) { openSettings(); return notify('Lengkapi API key / endpoint dulu, atau pilih mesin Lokal.', 'error'); }
  running = true; stopRequested = false; setRunning(true); learnedCache = null; // the queue may know more titles now
  const total = targets.length; let finished = 0; const queue = [...targets];
  const startLimit = opts.engine === 'ai' ? (settings?.concurrency || 3) : 8;
  const pace = newPace(startLimit); let halted = '';
  const bar = $('#progressBar'); $('#progress').classList.add('on'); bar.style.width = '0%';
  const worker = async () => {
    while (queue.length && !stopRequested) {
      const item = await nextItem(pace, queue, () => `${finished}/${total} selesai`);
      if (!item) break;
      if (!wanted(item)) { pace.active--; finished++; continue; }
      const { outcome, error } = await processItem(item);
      pace.active--;
      if (outcome === 'rate') {
        queue.unshift(item); // still waiting for its turn, not failed
        halted ||= slowDown(pace, error);
        if (halted) stopRequested = true;
        continue;
      }
      if (outcome === 'ok') speedUp(pace);
      finished++; bar.style.width = `${Math.round(finished / total * 100)}%`; updateEstimate();
    }
  };
  await Promise.all(Array.from({ length: Math.min(startLimit, total) }, worker));
  running = false; setRunning(false);
  setTimeout(() => $('#progress').classList.remove('on'), 800);
  const errs = targets.filter(i => i.status === 'error');
  if (halted) notify(`${halted} ${finished}/${total} selesai dan tersimpan; ${total - finished} sisanya tetap di antrean. Klik Generate metadata lagi untuk melanjutkan.`, 'error');
  else if (errs.length) notify(`${finished - errs.length}/${total} berhasil. ${errs.length} gagal — contoh: ${errs[0].error}`, 'error');
  else if (stopRequested) notify(`Dihentikan. ${finished}/${total} diproses.`, 'info');
  else notify(`${total} aset selesai.${pace.limited ? ` Sempat menunggu limit penyedia ${pace.limited}×.` : ''} Mengecek kualitas…`);
  const again = !stopRequested && review.waiting.size;
  if (!again && !stopRequested && items.some(i => i.meta)) fullQc(true);
  persist();
  if (stopRequested) [...review.waiting].forEach(reviewReturn); // not redone: hand them back as they were
  else reviewPump();
}

// Pace of a batch. A provider's per-minute limit pauses the whole queue, then requests are spaced
// to the rate that worked before the limit; the pace recovers slowly while requests succeed.
const MAX_WAIT = 15 * 60000, MAX_PAUSES = 8;
const newPace = (max) => ({ max, parallel: max, active: 0, gap: 0, notedAt: 0, nextStart: 0, pauseUntil: 0, streak: 0, limited: 0, oks: 0, recent: [] });
/** The next item once the pace allows a request; null = the queue is empty or stopped. */
async function nextItem(pace, queue, progress) {
  for (;;) {
    if (!queue.length || stopRequested) return null;
    const now = Date.now();
    if (now < pace.pauseUntil) {
      if (now - pace.notedAt >= 900) { pace.notedAt = now; notify(`Menunggu limit penyedia AI: lanjut otomatis dalam ${Math.ceil((pace.pauseUntil - now) / 1000)} detik · ${progress()}.`, 'info'); }
      await steadySleep(Math.min(1000, pace.pauseUntil - now));
    } else if (pace.active >= pace.parallel) await steadySleep(500);
    else if (now < pace.nextStart) await steadySleep(Math.min(500, pace.nextStart - now));
    else { pace.nextStart = now + pace.gap; pace.active++; return queue.shift(); }
  }
}
function speedUp(pace) {
  const now = Date.now();
  pace.streak = 0; pace.recent = [...pace.recent.filter(t => now - t < 60000), now];
  if (++pace.oks % 10) return;
  pace.parallel = Math.min(pace.max, pace.parallel + 1); pace.gap = pace.gap < 200 ? 0 : pace.gap * 0.9;
}
/** Pause after a rate limit. Returns a message when waiting makes no sense and the run must stop. */
function slowDown(pace, e) {
  if (e.quota === 'exhausted') return `${e.message}. Kuota ini tidak pulih dalam hitungan menit: tunggu reset harian, isi saldo / aktifkan billing, atau pilih penyedia cadangan di Pengaturan AI.`;
  const now = Date.now(), wait = e.retryAfter || 0;
  if (wait > MAX_WAIT) return `${e.message}. Penyedia meminta menunggu ${Math.ceil(wait / 60000)} menit.`;
  if (now < pace.pauseUntil) { pace.pauseUntil = Math.max(pace.pauseUntil, now + wait); return ''; } // same burst
  if (++pace.streak > MAX_PAUSES) return `${e.message}. Masih ditolak setelah ${MAX_PAUSES} kali menunggu.`;
  const perMinute = pace.recent.filter(t => now - t < 60000).length;
  pace.limited++; pace.parallel = Math.max(1, Math.floor(pace.parallel / 2));
  pace.gap = Math.min(20000, Math.max(pace.gap * 1.3, perMinute ? 60000 / perMinute : 0));
  const backoff = pace.streak > 1 ? Math.min(300000, 15000 * 2 ** (pace.streak - 1)) : wait ? 0 : 15000;
  pace.pauseUntil = now + Math.max(wait + 500, backoff);
  return '';
}
let timerWorker = null, timerSeq = 0; const timerWaits = new Map();
/** sleep() that keeps its pace in a background tab (see timer.js). */
function steadySleep(ms) {
  if (timerWorker === null) {
    try {
      timerWorker = new Worker('timer.js');
      timerWorker.onmessage = ({ data }) => { timerWaits.get(data)?.(); timerWaits.delete(data); };
      timerWorker.onerror = () => { timerWorker = false; for (const done of timerWaits.values()) done(); timerWaits.clear(); };
    } catch { timerWorker = false; }
  }
  if (!timerWorker) return sleep(ms);
  return new Promise((resolve) => { const id = ++timerSeq; timerWaits.set(id, resolve); timerWorker.postMessage({ id, ms }); });
}
function pendingItems() { return items.filter(i => i.status === 'pending' || i.status === 'error'); }
function updateRunLabel() {
  if (running) return;
  const n = pendingItems().length;
  $('#runBtn').textContent = n ? `Generate metadata (${n} aset)` : 'Generate metadata';
  updateEstimate();
}
function setRunning(on) {
  $('#runBtn').disabled = on; $('#stopBtn').classList.toggle('hidden', !on);
  if (on) $('#runBtn').innerHTML = '<span class="spin"></span> Memproses…'; else updateRunLabel();
  $('#edRegen').disabled = on;
}

// ------------------------------------------------------------------ usage & cost
const BATCH_SUFFIX = ' · batch'; // batch tokens are counted apart: they cost half
function priceOf(key) {
  const half = key.endsWith(BATCH_SUFFIX), p = settings?.prices?.[half ? key.slice(0, -BATCH_SUFFIX.length) : key];
  return p ? (half ? { input: p.input / 2, output: p.output / 2 } : p) : null;
}
function usageTotals() {
  let i = 0, o = 0, cost = 0, priced = true;
  for (const it of items) for (const [model, u] of Object.entries(it.usage || {})) {
    i += u.i; o += u.o; const p = priceOf(model);
    if (p) cost += (u.i * p.input + u.o * p.output) / 1e6; else if (u.i || u.o) priced = false;
  }
  return { i, o, cost, priced };
}
function renderUsage() {
  const t = usageTotals();
  const tokens = `${fmtNum(t.i + t.o)} token`;
  $('#usageText').textContent = t.cost > 0 ? `${tokens} · ${fmtUsd(t.cost)}${t.priced ? '' : '+'}` : tokens;
  $('#usagePill').title = `Input ${t.i.toLocaleString('id')} · output ${t.o.toLocaleString('id')} token (dari respons API).${t.priced ? '' : ' Sebagian model belum diberi harga di Pengaturan.'}`;
}
function updateEstimate() {
  renderUsage(); renderBatches();
  const box = $('#estimate'); const n = running ? 0 : pendingItems().length;
  if (!n) { box.textContent = ''; return; }
  if (opts.engine === 'local') { box.textContent = `Mesin lokal: gratis, tanpa token.`; return; }
  const model = settings?.providers?.[settings.provider]?.model;
  // Average of the most recent results from the active model (last attempt only, not retries).
  const samples = items.filter(i => i.meta?.model === model && i.meta?.usage?.input_tokens).slice(-50).map(i => i.meta.usage);
  if (!samples.length) { box.textContent = `${n} aset akan diproses. Perkiraan biaya muncul setelah aset pertama selesai.`; return; }
  const avgI = samples.reduce((s, u) => s + u.input_tokens, 0) / samples.length, avgO = samples.reduce((s, u) => s + u.output_tokens, 0) / samples.length;
  const p = priceOf(model);
  box.replaceChildren(document.createTextNode('Perkiraan: '), el('b', { text: `${n} aset × ~${fmtNum(avgI + avgO)} token ≈ ${fmtNum((avgI + avgO) * n)} token` }),
    document.createTextNode(p ? ` ≈ ${fmtUsd(n * (avgI * p.input + avgO * p.output) / 1e6)}` : ' · isi harga model di Pengaturan untuk estimasi $'));
}

// ------------------------------------------------------------------ quality
const qcPayload = (i) => ({ uid: i.uid, filename: i.filename, title: i.meta?.title || '', description: i.meta?.description || '', keywords: i.meta?.keywords || [], category_id: +i.meta?.category_id || 8, kind: i.kind, dhash: i.dhash || '' });
const scoreOf = (issues) => Math.max(0, 100 - issues.reduce((s, x) => s + (x.level === 'error' ? 25 : 8), 0));
function applyQc(item, res, platform, keepDuplicates) {
  const duplicates = keepDuplicates ? (item.qc?.platform === platform ? item.qc.duplicates || [] : []) : res.duplicates;
  item.qc = { platform, issues: res.issues, duplicates, score: scoreOf([...res.issues, ...duplicates]) };
}
const qcTimers = new Map();
function quickQc(item, delay = 0) {
  if (!item?.meta) return;
  clearTimeout(qcTimers.get(item.uid));
  qcTimers.set(item.uid, setTimeout(async () => {
    const platform = currentPlatform().id;
    try {
      const r = await api('/api/quality', { platform, items: [qcPayload(item)], skip_duplicates: true });
      applyQc(item, r.results[0], platform, true);
      renderQueueItem(item); if (item.uid === selected) { renderQc(); renderReviewQc(); } updateCounts(); persist();
    } catch (e) { console.warn(e); }
  }, delay));
}
async function fullQc(silent = false) {
  const withMeta = items.filter(i => i.meta);
  if (!withMeta.length) { if (!silent) notify('Belum ada metadata untuk dicek.', 'info'); return; }
  const platform = currentPlatform().id;
  const b = $('#qcBtn'); b.disabled = true;
  try {
    const r = await api('/api/quality', { platform, items: withMeta.map(qcPayload) });
    const byUid = new Map(r.results.map(x => [x.uid, x]));
    for (const it of withMeta) { const res = byUid.get(it.uid); if (res) applyQc(it, res, platform, false); }
    renderQueue(); renderQc(); renderReviewQc(); updateCounts(); persist();
    const bad = withMeta.filter(needsReview).length;
    const dupNote = withMeta.length > 5000 ? ' (cek duplikat dilewati: > 5000 aset)' : r.duplicate_pairs ? ` · ${r.duplicate_pairs} pasangan mirip/kembar` : '';
    notify(`Kualitas ${currentPlatform().label}: rata-rata ${r.average}/100 · ${bad} aset perlu dicek${dupNote}.`, bad ? 'info' : 'success');
  } catch (e) { notify(e.message, 'error'); }
  finally { b.disabled = false; }
}
function scoreBadge(item) {
  const s = item.qc && item.meta ? item.qc.score : null;
  const cls = s === null ? 's-none' : s >= 80 ? 's-good' : s >= 50 ? 's-mid' : 's-bad';
  return el('span', { class: `score ${cls}`, text: s === null ? '' : String(s), title: s === null ? '' : `Skor kualitas ${currentPlatform().label}` });
}
function renderQc() {
  const item = current(); if (!item) return;
  const p = currentPlatform(); $('#qcTitle').textContent = `Kualitas untuk ${p.label}`;
  const sc = $('#qcScore'), list = $('#qcList');
  if (!item.meta) { sc.className = 'score s-none'; list.replaceChildren(el('div', { class: 'qc-empty', text: 'Belum ada metadata.' })); return; }
  if (!item.qc || item.qc.platform !== p.id) { sc.className = 'score s-none'; list.replaceChildren(el('div', { class: 'qc-empty', text: 'Mengecek…' })); quickQc(item); return; }
  const all = [...item.qc.issues, ...(item.qc.duplicates || [])];
  sc.replaceWith(Object.assign(scoreBadge(item), { id: 'qcScore' }));
  list.replaceChildren(...(all.length ? all.map(x => el('p', { class: x.level, text: (x.level === 'error' ? '✕ ' : '⚠ ') + x.message })) : [el('div', { class: 'qc-empty', text: '✓ Tidak ada masalah untuk platform ini.' })]));
}

// ------------------------------------------------------------------ rendering: queue
const STATUS = { pending: ['Belum diproses', 'b-pending'], working: ['Proses', 'b-working'], done: ['Selesai', 'b-done'], error: ['Gagal', 'b-error'], batch: ['Menunggu batch', 'b-working'] };
function thumbEl(item, cls = 'thumb') {
  const fallback = () => el('div', { class: cls, text: (extOf(item.filename) || 'TXT').toUpperCase() });
  const src = item.hasPreview ? thumbUrl(item) : null;
  if (!src) return fallback();
  const img = el('img', { class: cls, alt: '', loading: 'lazy', decoding: 'async', src });
  img.addEventListener('error', () => img.replaceWith(fallback()), { once: true });
  return img;
}
function visibleItems() {
  const q = $('#queueSearch').value.trim().toLowerCase(); const f = opts.queueFilter;
  return items.filter(i => {
    if (f === 'pending' && i.status !== 'pending') return false;
    if (f === 'error' && i.status !== 'error') return false;
    if (f === 'batch' && i.status !== 'batch') return false;
    if (f === 'done' && i.status !== 'done') return false;
    if (f === 'folder' && i.source !== 'folder') return false;
    if (f === 'attention' && !needsReview(i)) return false;
    if (f === 'approved' && !isApproved(i)) return false;
    if (q && !`${i.filename} ${i.meta?.title || ''} ${i.hint || ''}`.toLowerCase().includes(q)) return false;
    return true;
  });
}
function queueRow(item) {
  const [label, cls] = STATUS[item.status] || STATUS.pending;
  const sub = item.status === 'error' ? item.error : item.meta?.title || item.hint || item.previewError || (item.files?.length > 1 ? item.files.join(' + ') : (item.hasPreview ? 'Siap dianalisis' : 'Tanpa pratinjau'));
  return el('div', { class: `qi${item.uid === selected ? ' sel' : ''}`, role: 'option', 'aria-selected': String(item.uid === selected), 'data-uid': item.uid, onclick: () => select(item.uid) },
    thumbEl(item), el('div', {}, el('div', { class: 'name', text: item.filename || '(tanpa nama file)', title: item.path || item.filename }), el('div', { class: 'sub', text: sub, title: sub })),
    scoreBadge(item), el('span', { class: `badge ${cls}`, text: isApproved(item) ? '✓ Disetujui' : label }));
}
function renderQueueItem(item) { const old = $(`.qi[data-uid="${item.uid}"]`); if (old) old.replaceWith(queueRow(item)); }
function appendQueueRow(item) { $('#queue').append(queueRow(item)); }
function renderQueue() {
  const vis = visibleItems();
  $('#queue').replaceChildren(...vis.map(queueRow));
  $('#filterInfo').textContent = vis.length === items.length ? `${items.length} tampil` : `${vis.length} dari ${items.length} tampil`;
  updateCounts();
}
function updateCounts() {
  updateRunLabel();
  $('#qCount').textContent = items.length; $('#qDone').textContent = items.filter(i => i.status === 'done').length; $('#qErr').textContent = items.filter(i => i.status === 'error').length;
  const need = items.filter(needsReview).length;
  $('#qWarn').textContent = need; $('#reviewOpen').textContent = need ? `Tinjau cepat (${need})` : 'Tinjau cepat';
  $('#reviewOpen').disabled = !items.some(reviewable);
  $('#embedBtn').disabled = !items.some(canWriteFile);
  document.body.classList.toggle('has-items', items.length > 0);
  renderQueueBar();
}
/** The queue at a glance: one segment per state, as wide as its share of the assets. */
function renderQueueBar() {
  const n = { ok: 0, warn: 0, error: 0, batch: 0 };
  for (const i of items) {
    if (i.status === 'error') n.error++;
    else if (i.status === 'batch') n.batch++;
    else if (i.status === 'done') needsReview(i) ? n.warn++ : n.ok++;
  }
  $('#qBar').replaceChildren(...Object.entries(n).filter(([, c]) => c).map(([k, c]) => { const seg = el('i', { class: `seg-${k}` }); seg.style.width = `${c / items.length * 100}%`; return seg; }));
}
/** What the closed settings hold, so nobody has to open them to check. */
function renderOptsSummary() {
  const text = (id) => $(id).selectedOptions[0]?.textContent || '';
  $('#optsSummary').textContent = [opts.engine === 'local' ? 'Lokal' : 'AI Vision', text('#language'), `${$('#keywordTarget').value} keyword`].join(', ');
}

// ------------------------------------------------------------------ rendering: editor
const current = () => items.find(i => i.uid === selected);
function select(id) { selected = id; $$('.qi').forEach(n => { const on = n.dataset.uid === id; n.classList.toggle('sel', on); n.setAttribute('aria-selected', String(on)); }); renderEditor(); }
function renderEditor() {
  const item = current();
  $('#emptyState').classList.toggle('hidden', !!item); $('#editor').classList.toggle('on', !!item);
  if (!item) return;
  const m = item.meta || { title: '', description: '', keywords: [], category_id: 8, warnings: [], engine: '', model: '' };
  const pv = $('#edPreview');
  const pvSrc = item.hasPreview ? thumbUrl(item) : null;
  pv.style.backgroundImage = pvSrc ? `url("${pvSrc}")` : '';
  pv.textContent = pvSrc ? '' : (extOf(item.filename) || 'TEKS').toUpperCase();
  const [label, cls] = STATUS[item.status] || STATUS.pending; const st = $('#edStatus'); st.textContent = label; st.className = `badge ${cls}`;
  $('#edName').textContent = item.filename || '(tanpa nama file)'; setVal('#edFilename', item.filename); setVal('#edHint', item.hint); $('#edKind').value = item.kind;
  $('#edFilename').readOnly = item.source === 'folder';
  const ep = $('#edPath'); ep.classList.toggle('hidden', !item.path); ep.textContent = item.path ? `📁 ${item.path}${item.embeddedAt ? ' · ✓ metadata sudah ditulis ke file' : ''}` : '';
  setVal('#edTitle', m.title); setVal('#edDesc', m.description); $('#edCategory').value = String(m.category_id || 8);
  setVal('#edReleases', item.releases || ''); setVal('#edPrompt', item.prompt || '');
  const er = $('#edError'); er.textContent = item.error; er.className = item.status === 'error' ? 'notice show error' : 'notice';
  $('#edWarns').replaceChildren(...(m.warnings || []).map(w => el('p', { text: '⚠ ' + w })));
  const spent = Object.entries(item.usage || {}).map(([k, u]) => `${k}: ${fmtNum(u.i)} in / ${fmtNum(u.o)} out`).join(' · ');
  const by = !item.meta ? 'Belum digenerate.' : m.engine === 'local' ? 'Dibuat oleh: mesin lokal' : m.engine === 'file' ? 'Dibaca dari metadata file' : m.engine === 'manual' ? 'Diisi manual' : `Dibuat oleh: ${provLabel(m.engine)} · ${m.model}`;
  $('#edEngine').textContent = spent ? `${by} · token: ${spent}` : by;
  const idx = items.indexOf(item); $('#edPos').textContent = `${idx + 1} dari ${items.length}`;
  $('#prevBtn').disabled = idx <= 0; $('#nextBtn').disabled = idx >= items.length - 1;
  $('#edRegen').disabled = running || item.status === 'batch';
  renderChips(); updateCounters(); renderQc();
}
function setVal(sel, v) { const n = $(sel); if (document.activeElement !== n) n.value = v ?? ''; }
function ensureMeta(item) { if (!item.meta) item.meta = { title: '', description: '', keywords: [], category_id: 8, category: '', engine: 'manual', model: '', warnings: [], usage: {} }; return item.meta; }
function updateCounters() {
  const item = current(); if (!item) return;
  const m = item.meta || { title: '', description: '', keywords: [] }; const p = currentPlatform();
  const max = Math.min(+opts.titleMax || 70, p.title_max);
  const tc = $('#edTitleCount'), tl = [...(m.title || '')].length;
  tc.textContent = `${tl} / ${max}`; tc.className = `count${tl > p.title_max ? ' bad' : tl > max ? ' warn' : ''}`;
  $('#edDescCount').textContent = `${[...(m.description || '')].length} / 200`;
  const kc = $('#edKwCount'), n = m.keywords.length; kc.textContent = `${n} / ${p.keywords_max}`; kc.className = `count${n > p.keywords_max ? ' bad' : n < 15 ? ' warn' : ''}`;
}
let dragFrom = null;
/** The editor's keyword box, and the review screen's while that is open. */
function renderChips() { renderChipBox($('#chips')); if (review.on) renderChipBox($('#rvChips')); updateCounters(); }
function renderChipBox(box) {
  const item = current(); const kws = item?.meta?.keywords || [];
  const chips = kws.map((k, i) => {
    const c = el('span', { class: `chip${i < 10 ? ' top' : ''}`, draggable: 'true', title: 'Drag untuk mengubah urutan' }, el('small', { text: i + 1 }), document.createTextNode(k),
      el('button', { type: 'button', 'aria-label': `Hapus ${k}`, text: '×', onclick: () => { item.meta.keywords.splice(i, 1); changed(); renderChips(); } }));
    c.addEventListener('dragstart', (e) => { dragFrom = i; c.classList.add('dragging'); e.dataTransfer.effectAllowed = 'move'; });
    c.addEventListener('dragend', () => c.classList.remove('dragging'));
    c.addEventListener('dragover', (e) => { e.preventDefault(); c.classList.add('over'); });
    c.addEventListener('dragleave', () => c.classList.remove('over'));
    c.addEventListener('drop', (e) => { e.preventDefault(); e.stopPropagation(); c.classList.remove('over'); if (dragFrom === null || dragFrom === i) return; const [moved] = kws.splice(dragFrom, 1); kws.splice(i, 0, moved); dragFrom = null; changed(); renderChips(); });
    return c;
  });
  const input = el('input', { type: 'text', placeholder: kws.length ? 'tambah keyword…' : 'ketik keyword lalu Enter (pisahkan dengan koma)', 'aria-label': 'Tambah keyword' });
  input.addEventListener('keydown', (e) => {
    if ((e.key === 'Enter' || e.key === ',') && input.value.trim()) { e.preventDefault(); addKeywords(input.value, box); }
    else if (e.key === 'Backspace' && !input.value && kws.length) { kws.pop(); changed(); box.dataset.focus = '1'; renderChips(); }
  });
  input.addEventListener('paste', (e) => { const t = e.clipboardData.getData('text'); if (/[,;\n]/.test(t)) { e.preventDefault(); addKeywords(t, box); } });
  box.replaceChildren(...chips, input);
  if (box.dataset.focus === '1') { input.focus(); box.dataset.focus = ''; }
}
const splitKeywords = (text) => text.split(/[,;\n]/).map(s => s.trim().toLowerCase()).filter(Boolean);
function addKeywords(text, box) {
  const item = current(); const m = ensureMeta(item);
  const seen = new Set(m.keywords.map(k => k.toLowerCase()));
  for (const k of splitKeywords(text)) if (!seen.has(k)) { m.keywords.push(k); seen.add(k); }
  box.dataset.focus = '1'; changed(); renderChips();
}
function changed() {
  const item = current();
  if (item) { if (item.meta && item.status !== 'done') { item.status = 'done'; item.error = ''; } quickQc(item, 500); renderQueueItem(item); }
  updateCounters(); persist();
}
function itemText(i) { const m = i.meta || {}; return `Filename: ${i.filename}\nTitle: ${m.title || ''}\nDescription: ${m.description || ''}\nKeywords: ${(m.keywords || []).join(', ')}\nCategory: ${m.category_id || ''} ${categories.find(c => c.id === m.category_id)?.en || ''}`; }

// ------------------------------------------------------------------ export & embed
function parseCustomColumns() {
  return opts.customColumns.split(/\r?\n/).map(l => l.trim()).filter(Boolean).map(l => {
    const eq = l.indexOf('='); return eq < 0 ? { header: l, value: `{${l.toLowerCase()}}` } : { header: l.slice(0, eq).trim(), value: l.slice(eq + 1).trim() };
  });
}
function qcErrorsCount(list) { return list.filter(i => i.qc?.platform === currentPlatform().id && i.qc.issues.some(x => x.level === 'error')).length; }
async function exportCsv() {
  const format = opts.exportFormat;
  if (format === 'istock') return notify('iStock/Getty tidak memakai CSV. Buka aset lewat tab Folder, lalu tekan Tulis ke file.', 'info');
  const done = items.filter(i => i.meta && i.meta.title);
  if (!done.length) return notify('Belum ada metadata untuk diekspor.', 'error');
  const errs = qcErrorsCount(done);
  if (errs && !confirm(`${errs} aset punya error kualitas untuk ${currentPlatform()?.label || format} (lihat filter "Perlu dicek"). Tetap ekspor?`)) return;
  let filledPrompt = 0;
  const payload = done.map(i => {
    let prompt = i.prompt || '';
    if (format === 'freepik' && opts.aiGenerated && !prompt) { prompt = i.meta.description || i.meta.title; filledPrompt++; }
    return { filename: i.filename, title: i.meta.title, description: i.meta.description, keywords: i.meta.keywords, category_id: +i.meta.category_id || 8, kind: i.kind, releases: i.releases || '', prompt, ai_model: opts.aiGenerated ? (opts.aiModel || '') : '' };
  });
  try {
    const res = await api('/api/export', { format, items: payload, vecteezy_license: opts.vecteezyLicense, custom_columns: format === 'custom' ? parseCustomColumns() : [], custom_delimiter: opts.customDelim, custom_bom: !!opts.customBom });
    const blob = await res.blob();
    const name = (res.headers.get('content-disposition') || '').match(/filename="([^"]+)"/)?.[1] || 'metadata.csv';
    const url = URL.createObjectURL(blob); const a = el('a', { href: url, download: name }); document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 2000);
    const skipped = items.length - done.length;
    notify(`${done.length} baris diekspor ke ${name}.${skipped ? ` ${skipped} aset belum punya metadata dan dilewati.` : ''}${filledPrompt ? ` ${filledPrompt} prompt kosong diisi dari deskripsi.` : ''}`);
  } catch (e) { notify(e.message, 'error'); }
}
const EMBEDDABLE = ['jpg', 'jpeg', 'png'];
/** Assets whose original file the app can write: folder mode, or (web) files dropped this session. */
const canWriteFile = (i) => i.source === 'folder' || (WEB && WEB.hasFile(i.uid));
async function embedFiles() {
  const folder = items.filter(canWriteFile);
  if (!folder.length) return notify(WEB ? 'Tulis ke file butuh file aslinya: buka lewat tab Folder, atau seret ulang file JPG/PNG (file yang diseret sebelum halaman dimuat ulang tidak tersimpan).' : 'Tulis ke file hanya untuk aset dari tab Folder (app perlu tahu lokasi file aslinya).', 'info');
  const ready = folder.filter(i => i.meta?.title && EMBEDDABLE.includes(extOf(i.filename)));
  const other = folder.filter(i => i.meta?.title && !EMBEDDABLE.includes(extOf(i.filename))).length;
  const noMeta = folder.filter(i => !i.meta?.title).length;
  if (!ready.length) return notify(`Tidak ada JPG/PNG bermetadata untuk ditulis.${other ? ` ${other} aset EPS/AI/SVG/video: pakai CSV.` : ''}`, 'info');
  const errs = qcErrorsCount(ready);
  const zipped = ready.filter(i => i.source !== 'folder').length;
  let msg = `Tulis judul, deskripsi & keyword (IPTC + XMP) ke ${ready.length} file JPG/PNG?\n\n${zipped < ready.length ? 'File asli di folder diperbarui di tempat' : 'Salinan file diunduh sebagai ZIP'} (metadata lain seperti EXIF, hak cipta dan profil warna dipertahankan; data gambar tidak diubah).`;
  if (zipped && zipped < ready.length) msg += `\n${zipped} file yang diseret diunduh sebagai ZIP.`;
  if (other) msg += `\n${other} aset EPS/AI/SVG/video dilewati — pakai CSV.`;
  if (noMeta) msg += `\n${noMeta} aset belum punya metadata dan dilewati.`;
  if (errs) msg += `\n⚠ ${errs} aset punya error kualitas.`;
  if (!confirm(msg)) return;
  const b = $('#embedBtn'); b.disabled = true; embedding = true;
  let written = 0, skipped = 0; const failed = [];
  try {
    for (let k = 0; k < ready.length; k += 20) {
      const chunk = ready.slice(k, k + 20);
      notify(`Menulis metadata ${Math.min(k + 20, ready.length)}/${ready.length}…`, 'info');
      const r = await api('/api/embed', { items: chunk.map(i => ({ uid: i.uid, title: i.meta.title, description: i.meta.description, keywords: i.meta.keywords })) });
      for (const res of r.results) {
        const it = items.find(i => i.uid === res.uid); if (!it) continue;
        if (res.status === 'written') { written++; it.embeddedAt = Date.now(); it.embedError = ''; }
        else if (res.status === 'skipped') skipped++;
        else { failed.push(`${it.filename}: ${res.message}`); it.embedError = res.message; }
      }
      persist();
    }
    const zipCount = WEB ? await WEB.finishEmbed() : 0;
    const tail = failed.length ? ` ${failed.length} gagal — ${failed[0]}` : '';
    notify(`✓ ${written} file diberi metadata.${zipCount ? ` ${zipCount} file yang diseret diunduh sebagai ZIP.` : ''}${skipped ? ` ${skipped} dilewati.` : ''}${tail}`, failed.length ? 'error' : 'success');
  } catch (e) { notify(e.message, 'error'); }
  finally { b.disabled = false; embedding = false; renderEditor(); }
}

// ------------------------------------------------------------------ batch jobs
// Half price, but the provider takes its time (up to 24 hours). The job ids are saved with the
// workspace, so the app can be closed: results are collected the next time it is open.
const BATCH_PROVIDERS = ['gemini', 'openai', 'anthropic'];
const batchReady = () => opts.engine === 'ai' && BATCH_PROVIDERS.includes(settings?.provider);
let batchTimer = null, checking = false;
function leaveBatch(item) { item.status = item.meta ? 'done' : 'pending'; delete item.batch; }
const waitingFor = (job) => { const byUid = new Map(items.map(i => [i.uid, i])); return job.items.filter(w => { const i = byUid.get(w.uid); return i?.status === 'batch' && i.batch === job.id; }); };

async function submitBatch() {
  let rest = pendingItems(); if (running || !rest.length) return;
  if (!settings.providers[settings.provider].usable) { openSettings(); return notify('Lengkapi API key dulu.', 'error'); }
  const label = provLabel(settings.provider), total = rest.length;
  if (!confirm(`Kirim ${total} aset sebagai batch ke ${label}?\n\n• Harga token sekitar setengah dari harga biasa.\n• Hasil datang belakangan: sering dalam 1 jam, paling lama 24 jam.\n• Aplikasi boleh ditutup. Hasil diambil saat dibuka lagi.\n• Aset yang sudah diproses tetap ditagih walau batch dibatalkan.\n\nPenyedia cadangan tidak dipakai untuk batch.`)) return;
  running = true; stopRequested = false; setRunning(true); learnedCache = null;
  let sent = 0, failure = null;
  while (rest.length && !stopRequested) {
    notify(`Mengirim batch ke ${label}: ${sent}/${total} aset. Jangan tutup aplikasi sampai selesai terkirim…`, 'info');
    const part = rest.slice(0, 500).map(item => ({ uid: item.uid, filename: item.filename, hint: hintFor(item), options: requestOptions(item) }));
    try {
      const r = await api('/api/batch/submit', { items: part });
      const optionsOf = new Map(part.map(p => [p.uid, p.options])), accepted = new Map(r.accepted.map(a => [a.uid, a]));
      // The result only needs the limits, not the best-seller examples that went into the prompt.
      batches.push({ id: r.id, provider: r.provider, model: r.model, at: Date.now(), done: 0, items: r.accepted.map(a => ({ ...a, options: { ...optionsOf.get(a.uid), best_titles: [], best_keywords: [] } })) });
      for (const i of items) if (accepted.has(i.uid)) { i.status = 'batch'; i.batch = r.id; i.error = ''; }
      sent += accepted.size; rest = rest.filter(i => !accepted.has(i.uid));
      persist(); await flush(); // a job that is not saved would be paid for and never collected
    } catch (e) { failure = e; break; }
  }
  running = false; setRunning(false); renderQueue(); renderEditor();
  if (failure) notify(`${sent ? `${sent} aset terkirim. ` : ''}${total - sent} aset gagal dikirim dan tetap di antrean: ${failure.message}`, 'error');
  else notify(`${sent} aset terkirim ke ${label}. Hasilnya diambil otomatis selama aplikasi terbuka, atau saat dibuka lagi.`);
  scheduleBatchCheck(); reviewPump();
}
function scheduleBatchCheck() { clearTimeout(batchTimer); if (batches.length) batchTimer = setTimeout(checkBatches, 60000); }
async function checkBatches() {
  if (checking) return;
  checking = true; renderBatches(); let collected = 0, failed = 0, back = 0; const trouble = [];
  for (const job of [...batches]) {
    const waiting = waitingFor(job);
    if (!waiting.length) { batches = batches.filter(b => b !== job); continue; } // removed or redone by hand
    let r;
    try { r = await api('/api/batch/check', { id: job.id, provider: job.provider, model: job.model, waiting }); }
    catch (e) { job.note = e.message; continue; }
    job.note = ''; job.done = r.done;
    if (r.state === 'running') continue;
    // Looked up again: the user may have edited or removed assets while the request ran.
    const byUid = new Map(items.map(i => [i.uid, i])); const mine = (uid) => { const i = byUid.get(uid); return i?.status === 'batch' && i.batch === job.id ? i : null; };
    for (const res of r.results) {
      const item = mine(res.uid); if (!item) continue;
      delete item.batch;
      if (res.meta) { adoptMeta(item, res.meta, job.model + BATCH_SUFFIX); collected++; }
      else { item.status = 'error'; item.error = res.error; if (res.usage) addUsage(item, { usage: res.usage }, job.model + BATCH_SUFFIX); failed++; }
    }
    for (const w of waiting) { const item = mine(w.uid); if (item) { leaveBatch(item); back++; } }
    if (r.state === 'failed') trouble.push(`${provLabel(job.provider)}: ${r.message}`);
    batches = batches.filter(b => b !== job);
  }
  checking = false; persist(); renderBatches();
  if (collected || failed || back) {
    renderQueue(); if (!review.on) renderEditor();
    if (collected && !running) await fullQc(true);
    const parts = [collected && `${collected} aset selesai`, failed && `${failed} gagal`, back && `${back} belum diproses dan kembali ke antrean`].filter(Boolean).join(' · ');
    notify(`Hasil batch: ${parts}.${trouble.length ? ` ${trouble.join(' · ')}` : ''}`, failed || back ? 'error' : 'success');
  }
  scheduleBatchCheck();
}
async function cancelBatch(job) {
  if (!confirm(`Batalkan batch ${provLabel(job.provider)} (${job.items.length} aset)? Aset yang sudah diproses tetap ditagih dan hasilnya tetap diambil.`)) return;
  try { await api('/api/batch/cancel', { id: job.id, provider: job.provider, model: job.model }); job.cancelling = true; persist(); renderBatches(); checkBatches(); }
  catch (e) {
    if (!confirm(`Batch tidak bisa dibatalkan di penyedia: ${e.message}\n\nLepaskan asetnya saja? Aset kembali ke antrean dan hasil batch ini tidak akan diambil, walau tetap bisa ditagih.`)) return;
    for (const w of waitingFor(job)) leaveBatch(items.find(i => i.uid === w.uid));
    batches = batches.filter(b => b !== job); persist(); renderQueue(); renderEditor();
  }
}
function renderBatches() {
  const n = pendingItems().length, b = $('#batchBtn');
  b.classList.toggle('hidden', !batchReady() || running); b.disabled = !n; b.textContent = n ? `Kirim ${n} aset sebagai batch (±50% lebih murah)` : 'Kirim sebagai batch (±50% lebih murah)';
  $('#batchList').replaceChildren(...batches.map(job => el('div', { class: 'batch-job' },
    el('div', {}, el('b', { text: `${provLabel(job.provider)} · ${job.items.length} aset` }),
      el('span', { class: 'meta-line', text: ` dikirim ${new Date(job.at).toLocaleString('id', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })} · ${job.cancelling ? 'membatalkan…' : job.done ? `${job.done} diproses` : 'menunggu penyedia'}` }),
      ...(job.note ? [el('p', { class: 'hint', text: `⚠ Belum bisa dicek: ${job.note}` })] : [])),
    el('span', {}, el('button', { class: 'linkbtn', type: 'button', disabled: checking ? '' : null, text: checking ? 'Mengecek…' : 'Cek sekarang', onclick: checkBatches }), ...(job.cancelling ? [] : [document.createTextNode(' · '), el('button', { class: 'linkbtn', type: 'button', text: 'Batalkan', onclick: () => cancelBatch(job) })])))));
}

// ------------------------------------------------------------------ updates
const RELEASES_URL = 'https://github.com/Sulaiman-tech-web/stock-metadata-studio/tree/main/releases/v';
let update = null, updating = false, updateLater = '';
/** @param go label of the main button, '' for none. @param later whether the bar can be closed. */
function updateBar(title, text, go = '', later = 'Nanti', kind = '') {
  $('#updateBar').className = `update-bar ${kind}`; $('#updateTitle').textContent = title; $('#updateText').textContent = text;
  $('#updateGo').textContent = go; $('#updateGo').classList.toggle('hidden', !go);
  $('#updateLater').textContent = later; $('#updateLater').classList.toggle('hidden', !later);
}
const hideUpdateBar = () => $('#updateBar').classList.add('hidden');
async function checkUpdate(manual = false) {
  if (updating) return;
  let u;
  if (manual) updateBar('Mengecek pembaruan…', '', '', '');
  try { u = await api('/api/update'); } catch (e) { u = { error: e.message }; }
  if (updating) return;
  if (u.newer) {
    update = u;
    if (!manual && !u.result && updateLater === u.release.version) return;
    const failed = u.result === 'failed' ? 'Pembaruan tadi belum berhasil dan versi lama tetap dipakai. Coba lagi. ' : '';
    const news = u.release.notes.join(' · ');
    const how = u.web ? 'Muat ulang' : u.can_install ? 'Perbarui sekarang' : 'Unduh versi baru';
    return updateBar(`Versi ${u.release.version} tersedia (sekarang ${u.current})`, `${failed}${news}${news ? '. ' : ''}${u.can_install ? 'Tanpa uninstall. Pekerjaan dan pengaturan tetap tersimpan.' : ''}`, how);
  }
  if (u.result === 'updated') updateBar(`Berhasil diperbarui ke versi ${u.current}`, u.release?.version === u.current ? u.release.notes.join(' · ') : '', '', 'Tutup');
  else if (u.result === 'failed') updateBar('Pembaruan belum berhasil', 'Versi lama tetap dipakai. Klik "Cek pembaruan" untuk mencoba lagi.', '', 'Tutup', 'error');
  else if (manual) updateBar(u.error ? 'Pembaruan belum bisa dicek' : `Anda sudah memakai versi terbaru (${u.current})`, u.error || '', '', 'Tutup', u.error ? 'error' : '');
}
/** Everything typed so far is on disk, or an error is thrown. */
async function saveNow() {
  for (let k = 0; k < 50 && (saving || dirty); k++) { clearTimeout(saveTimer); if (saving) await sleep(100); else { await flush(); if (dirty) break; } }
  if (saving || dirty) throw new Error('Pekerjaan belum bisa disimpan, jadi pembaruan ditunda.');
}
const updateBusy = () => running || embedding || preparing || adding > 0;
async function runUpdate() {
  if (updating || !update) return;
  const { release } = update;
  if (!update.web && !update.can_install) { window.open(RELEASES_URL + release.version, '_blank', 'noopener'); return; }
  const title = `Versi ${release.version}`, wait = () => updateBar(`${title} siap dipasang`, 'Masih ada proses yang berjalan. Tunggu sampai selesai, lalu klik lagi.', 'Pasang sekarang');
  if (update.web && updateBusy()) return wait();
  updating = true; let poll = null;
  try {
    if (!update.web) {
      const show = (done) => updateBar(`Mengunduh versi ${release.version}…`, `${Math.min(100, Math.floor(done / release.size * 100))}% dari ${(release.size / 1048576).toFixed(1)} MB. Anda bisa tetap bekerja.`, '', '');
      show(0); poll = setInterval(() => api('/api/update/progress').then(p => { if (poll) show(p.done); }).catch(() => {}), 500);
      await api('/api/update', { install: false });
      clearInterval(poll); poll = null;
      if (updateBusy()) { updating = false; return wait(); } // never cut off work in progress
    }
    updateBar(`Memasang versi ${release.version}…`, update.web ? 'Halaman dimuat ulang sebentar lagi.' : 'Aplikasi menutup, lalu terbuka lagi sendiri dalam beberapa detik. Jangan matikan komputer.', '', '');
    await saveNow();
    await api('/api/update', { install: true });
    if (update.web) location.reload();
  } catch (e) {
    clearInterval(poll); poll = null; updating = false;
    updateBar('Pembaruan belum berhasil', e.message, 'Coba lagi', 'Nanti', 'error');
  }
}
function wireUpdates() {
  $('#updateCheck').addEventListener('click', () => { window.scrollTo({ top: 0 }); checkUpdate(true); });
  $('#updateGo').addEventListener('click', runUpdate);
  $('#updateLater').addEventListener('click', () => { updateLater = update?.release.version || ''; hideUpdateBar(); });
  checkUpdate(); setInterval(checkUpdate, 6 * 3600 * 1000);
}

// ------------------------------------------------------------------ quick review
// Walks through finished assets, riskiest first, from the keyboard. The score only knows the
// platform's rules, so assets the AI could not see properly are included whatever their score.
const review = { on: false, scope: 'need', list: [], pos: 0, undo: [], waiting: new Set(), approved: 0, url: null, shown: '' };
const reviewable = (i) => !!i.meta && i.status !== 'working' && i.status !== 'batch';
const blindAi = (i) => /^(AI hanya membaca|AI melihat thumbnail|AI used text only)/.test(i.meta?.warnings?.[0] || '');
const errorCodes = (i) => (i.qc?.issues || []).filter(x => x.level === 'error').map(x => `${i.qc.platform}/${x.code}`);
/** Approval covers the errors seen at that moment; a new one (edit, other platform) reopens the asset. */
const isApproved = (i) => !!i.reviewed && !!i.meta && errorCodes(i).every(c => i.reviewed.codes.includes(c));
const needsReview = (i) => reviewable(i) && !isApproved(i) && (blindAi(i) || (!!i.qc && i.qc.score < 80));
const inScope = (i, scope) => scope === 'need' ? needsReview(i) : reviewable(i) && !isApproved(i);
const reviewItem = () => items.find(i => i.uid === review.list[review.pos]);

function openReview() {
  if (!items.some(reviewable)) return notify('Belum ada hasil untuk ditinjau. Generate metadata dulu.', 'info');
  Object.assign(review, { on: true, undo: [], approved: 0, scope: items.some(needsReview) ? 'need' : 'all' });
  openModal('#reviewModal'); buildReview(); $('#rvCard').focus();
}
function buildReview() {
  const score = (i) => (i.qc?.score ?? 100) - (blindAi(i) ? 1000 : 0);
  review.list = items.filter(i => inScope(i, review.scope) && !review.waiting.has(i.uid)).sort((a, b) => score(a) - score(b)).map(i => i.uid);
  review.pos = 0; renderReview();
}
function reviewClosed() {
  review.on = false; showReviewImage(null);
  renderQueue(); renderEditor(); $(`.qi[data-uid="${selected}"]`)?.scrollIntoView({ block: 'nearest' });
}
async function showReviewImage(item) {
  const img = $('#rvImg'), key = item?.hasPreview ? `${item.uid}:${item.thumbV || 0}` : '';
  if (key && key === review.shown) return;
  review.shown = key;
  if (review.url) { URL.revokeObjectURL(review.url); review.url = null; }
  img.classList.toggle('hidden', !key); $('#rvNoImg').classList.toggle('hidden', !!key || !item);
  img.removeAttribute('src');
  if (!key) return;
  if (!WEB) { img.src = `/api/assets/${item.uid}/preview?v=${item.thumbV || 0}`; return; }
  const url = await WEB.previewUrl(item.uid).catch(() => null);
  if (review.shown !== key) { if (url) URL.revokeObjectURL(url); return; } // moved on meanwhile
  review.url = url; img.src = url || thumbUrl(item) || '';
}
function renderReview() {
  if (!review.on) return;
  while (review.pos < review.list.length && !reviewItem()) review.list.splice(review.pos, 1); // asset was removed
  const item = reviewItem(), need = items.filter(needsReview).length, rest = items.filter(i => inScope(i, 'all')).length;
  $('#rvScope').replaceChildren(el('option', { value: 'need', text: `Perlu dicek (${need})` }), el('option', { value: 'all', text: `Semua yang belum disetujui (${rest})` }));
  $('#rvScope').value = review.scope;
  const wait = review.waiting.size ? ` · ${review.waiting.size} sedang diulang AI` : '';
  $('#rvPos').textContent = `${item ? `${review.pos + 1} dari ${review.list.length} · ` : ''}${review.approved} disetujui${wait}`;
  $('#rvBody').classList.toggle('hidden', !item); $('#rvDone').classList.toggle('hidden', !!item);
  $('#rvUndo').disabled = !review.undo.length; $('#rvPrev').disabled = !review.pos;
  showReviewImage(item);
  if (!item) {
    $('#rvDoneText').textContent = review.waiting.size ? `Menunggu ${review.waiting.size} aset yang sedang diulang AI. Hasilnya muncul di sini begitu selesai.`
      : rest ? `Tidak ada lagi di daftar ini. ${rest} aset lain belum disetujui; isinya belum dicocokkan dengan gambarnya.` : 'Semua aset sudah disetujui. Tutup layar ini, lalu unduh CSV atau tulis ke file.';
    $('#rvRest').classList.toggle('hidden', !rest || !!review.waiting.size); $('#rvCard').focus();
    return;
  }
  selected = item.uid;
  $('#rvName').textContent = item.filename || '(tanpa nama file)'; $('#rvNoImg').textContent = `${(extOf(item.filename) || 'teks').toUpperCase()} · tanpa pratinjau`;
  $('#rvTitle').value = item.meta.title; $('#rvDesc').value = item.meta.description || ''; $('#rvCat').value = String(item.meta.category_id || 8);
  const warns = [...(item.status === 'error' ? [`Gagal diulang: ${item.error}`] : []), ...(item.meta.warnings || [])];
  $('#rvWarns').replaceChildren(...warns.map(w => el('p', { text: '⚠ ' + w })));
  renderChipBox($('#rvChips')); renderReviewQc();
}
function renderReviewQc() {
  const item = review.on && reviewItem(); if (!item?.meta) return;
  const p = currentPlatform(), fresh = item.qc?.platform === p.id;
  if (!fresh) quickQc(item);
  const all = fresh ? [...item.qc.issues, ...(item.qc.duplicates || [])] : [];
  $('#rvScore').replaceWith(Object.assign(scoreBadge(item), { id: 'rvScore' }));
  $('#rvQc').replaceChildren(...(all.length ? all.map(x => el('p', { class: x.level, text: (x.level === 'error' ? '✕ ' : '⚠ ') + x.message }))
    : [el('div', { class: 'qc-empty', text: fresh ? `✓ Lolos aturan ${p.label}.` : 'Mengecek…' })]));
}
function reviewGo(d) { review.pos = Math.max(0, Math.min(review.list.length, review.pos + d)); renderReview(); $('#rvCard').focus(); }
const snapshot = (item) => JSON.parse(JSON.stringify({ meta: item.meta, qc: item.qc || null, reviewed: item.reviewed || null, status: item.status, error: item.error || '' }));
/** The asset on screen, unless a batch is rewriting it right now. */
function reviewTarget() {
  const item = reviewItem();
  if (item?.status === 'working') { notify('AI sedang mengerjakan aset ini. Tunggu hasilnya dulu.', 'info', '#rvNotice'); return null; }
  return item;
}
function reviewApprove() {
  const item = reviewTarget(); if (!item) return;
  review.undo.push({ uid: item.uid, kind: 'approve', before: snapshot(item) });
  item.reviewed = { at: Date.now(), codes: errorCodes(item) };
  if (item.status !== 'done') { item.status = 'done'; item.error = ''; }
  review.approved++; review.list.splice(review.pos, 1);
  if (review.pos >= review.list.length) review.pos = 0; // skipped ones are still at the start
  updateCounts(); persist(); renderReview(); $('#rvCard').focus();
}
function reviewRedo() {
  const item = reviewTarget(); if (!item) return;
  if (opts.engine === 'ai' && !settings.providers[settings.provider].usable) { closeModals(); openSettings(); return notify('Lengkapi API key / endpoint dulu, atau pilih mesin Lokal.', 'error'); }
  review.undo.push({ uid: item.uid, kind: 'redo', before: snapshot(item) });
  review.waiting.add(item.uid); review.list.splice(review.pos, 1);
  if (review.pos >= review.list.length) review.pos = 0;
  renderReview(); $('#rvCard').focus(); reviewPump();
}
/** Sends the assets marked with R. While a batch runs they wait for it to finish. */
function reviewPump() {
  if (running) return;
  const batch = [...review.waiting].map(id => items.find(i => i.uid === id)).filter(Boolean);
  review.waiting = new Set(batch.map(i => i.uid));
  if (batch.length) run(batch, i => review.waiting.has(i.uid)); // U may still take one back
}
/** A redone asset (or one whose redo failed or was stopped) goes back to the end of the list. */
function reviewReturn(id) {
  if (!review.waiting.delete(id) || !review.on) return;
  if (!review.list.includes(id)) review.list.push(id);
  if (reviewItem()?.uid === id || review.pos >= review.list.length - 1) return renderReview();
  const wait = review.waiting.size ? ` · ${review.waiting.size} sedang diulang AI` : '';
  $('#rvPos').textContent = `${review.pos + 1} dari ${review.list.length} · ${review.approved} disetujui${wait}`; // leaves a field being edited alone
}
function reviewUndo() {
  const last = review.undo.at(-1), item = last && items.find(i => i.uid === last.uid);
  if (!last) return;
  if (item?.status === 'working') return notify('AI masih mengerjakan aset ini. Tunggu sampai selesai, lalu batalkan lagi.', 'info', '#rvNotice');
  review.undo.pop(); if (!item) return renderReview();
  review.waiting.delete(item.uid); Object.assign(item, last.before);
  if (last.kind === 'approve') review.approved--;
  review.list = review.list.filter(id => id !== item.uid); review.pos = Math.min(review.pos, review.list.length); review.list.splice(review.pos, 0, item.uid);
  updateCounts(); persist(); renderReview(); $('#rvCard').focus();
}
function reviewKey(e) {
  const field = e.target.closest?.('input,textarea,select');
  if (e.key === 'Escape') { e.preventDefault(); if (field) $('#rvCard').focus(); else closeModals(); return; }
  if (field) { if (e.key === 'Enter' && e.target.id === 'rvTitle') { e.preventDefault(); $('#rvCard').focus(); } return; }
  // A held key must not approve a row of assets; a focused button keeps its own Enter.
  if (e.repeat || e.ctrlKey || e.metaKey || e.altKey || (e.key === 'Enter' && e.target.closest?.('button'))) return;
  const act = { Enter: reviewApprove, r: reviewRedo, u: reviewUndo, ArrowRight: () => reviewGo(1), ArrowLeft: () => reviewGo(-1),
    e: () => { const t = $('#rvTitle'); t.focus(); t.setSelectionRange(t.value.length, t.value.length); }, k: () => $('#rvChips input').focus() }[e.key.length === 1 ? e.key.toLowerCase() : e.key];
  if (!act || (!reviewItem() && !['u', 'U', 'ArrowLeft'].includes(e.key))) return;
  e.preventDefault(); $('#rvNotice').className = 'notice'; act();
}
function wireReview() {
  $('#reviewOpen').addEventListener('click', openReview);
  $('#rvApprove').addEventListener('click', reviewApprove); $('#rvRedo').addEventListener('click', reviewRedo); $('#rvUndo').addEventListener('click', reviewUndo);
  $('#rvPrev').addEventListener('click', () => reviewGo(-1)); $('#rvNext').addEventListener('click', () => reviewGo(1));
  $('#rvScope').addEventListener('change', e => { review.scope = e.target.value; buildReview(); $('#rvCard').focus(); });
  $('#rvRest').addEventListener('click', () => { review.scope = 'all'; buildReview(); $('#rvCard').focus(); });
  const edit = (id, fn) => $(id).addEventListener('input', e => { const it = reviewItem(); if (it) { fn(it.meta, e.target.value); changed(); } });
  edit('#rvTitle', (m, v) => m.title = v); edit('#rvDesc', (m, v) => m.description = v); edit('#rvCat', (m, v) => m.category_id = +v);
  $('#rvImg').addEventListener('error', () => { if ($('#rvImg').getAttribute('src')) { $('#rvImg').classList.add('hidden'); $('#rvNoImg').classList.remove('hidden'); } });
}

// ------------------------------------------------------------------ best sellers
let learnedCache = null;
/** Titles and keywords the reports lack are looked up in the queue (by filename or title). */
function learned() {
  return learnedCache ||= SalesReport.learn(sales, items.filter(i => i.meta?.title).map(i => ({ t: i.meta.title, f: i.filename, k: i.meta.keywords || [] })));
}
const salesReady = () => sales.some(s => s.kind === 'sales') && learned().assets.length > 0;
function bestSellerOptions(item) {
  if (!opts.useSales || opts.engine !== 'ai' || !item.hasPreview || !salesReady()) return {};
  const ex = SalesReport.examples(learned(), `${SalesReport.stem(item.filename)} ${item.hint || ''} ${opts.hintTemplate}`, 6, item.filename);
  return { best_titles: ex.titles, best_keywords: ex.keywords };
}
const copiesBestSeller = (item, meta) => meta.engine !== 'local' && opts.useSales && salesReady() && learned().assets.some(a => SalesReport.stem(a.f) !== SalesReport.stem(item.filename) && SalesReport.norm(a.t) === SalesReport.norm(meta.title));
function salesChanged() { learnedCache = null; persist(); renderSales(); }
function renderSales() {
  const ready = salesReady(), l = ready ? learned() : null;
  $('#useSales').disabled = !ready; $('#useSales').checked = ready && !!opts.useSales;
  $('#salesHint').textContent = ready ? `${l.assets.length} aset terjual, ${fmtNum(l.sales)} penjualan. Hanya untuk mesin AI dan aset yang punya pratinjau.` : 'Muat laporan penjualan supaya AI meniru pola judul dan keyword yang laku.';
  $('#salesSources').replaceChildren(...sales.map(salesSourceEl));
  const box = $('#salesResult');
  if (!l) { box.replaceChildren(...(sales.length ? [el('p', { class: 'hint', text: sales.some(s => s.kind === 'sales') ? 'Belum ada aset terjual yang diketahui judulnya. Periksa kolom di atas, atau tambahkan CSV metadata berisi nama file dan judul.' : 'Tambahkan juga laporan penjualannya. CSV metadata saja tidak menunjukkan apa yang laku.' })] : [])); return; }
  const notes = [];
  if (l.assets.length < 20) notes.push(`Baru ${l.assets.length} aset terjual, jadi polanya masih lemah. Hasil lebih bisa dipercaya mulai sekitar 20 aset.`);
  if (l.withKeywords < l.assets.length / 2) notes.push(`${l.assets.length - l.withKeywords} aset tidak punya data keyword; untuk aset itu dipakai kata di judulnya.`);
  if (l.untitled) notes.push(`${l.untitled} aset terjual dilewati karena judulnya tidak ditemukan.`);
  box.replaceChildren(
    el('span', { class: 'lbl', text: 'Paling laku' }),
    el('ol', { class: 'sales-top' }, ...l.assets.slice(0, 10).map(a => el('li', {}, el('span', { text: a.t }), el('b', { text: `${fmtNum(a.n)}×` })))),
    ...(l.terms.length ? [el('span', { class: 'lbl', text: 'Kata yang asetnya terjual di atas rata-rata' }),
      el('div', { class: 'chips sales-terms' }, ...l.terms.map(x => el('span', { class: 'chip', title: `Dipakai ${x.c} aset, ${x.n} penjualan`, text: x.w })))] : []),
    ...notes.map(t => el('p', { class: 'hint', text: '⚠ ' + t })));
}
const SALES_FIELDS = { title: 'Judul', filename: 'Nama file', id: 'ID aset', keywords: 'Keyword', sales: 'Jumlah terjual' };
function salesSourceEl(src) {
  const total = src.assets.reduce((s, a) => s + a.n, 0);
  const info = src.kind === 'catalog' ? `CSV metadata · ${src.assets.length} aset` : `Laporan penjualan · ${src.assets.length} aset terjual · ${fmtNum(total)} penjualan`;
  const head = el('div', { class: 'row-between' }, el('span', {}, el('b', { text: src.name }), el('span', { class: 'meta-line', text: ` ${info}` })),
    el('button', { class: 'linkbtn', type: 'button', text: 'Hapus', 'aria-label': `Hapus ${src.name}`, onclick: () => { sales = sales.filter(s => s !== src); salesChanged(); } }));
  if (!src.rows) return el('div', { class: 'sales-src' }, head); // loaded from the workspace: the raw rows are not kept
  const first = src.rows[src.guess.header + 1] || [], names = src.guess.header >= 0 ? src.rows[src.guess.header] : [];
  const update = () => { src.assets = SalesReport.aggregate(src.rows, src.guess); src.kind = src.guess.kind; $('#salesNotice').className = 'notice'; salesChanged(); };
  const pick = (label, options, value, set) => { const s = el('select', { 'aria-label': label }, ...options.map(([v, t]) => el('option', { value: v, text: t }))); s.value = String(value); s.addEventListener('change', () => { set(s.value); update(); }); return el('div', { class: 'field' }, el('span', { class: 'lbl', text: label }), s); };
  const cols = Array.from({ length: src.guess.width }, (_, i) => [String(i), `${names[i] || `Kolom ${i + 1}`}${first[i] ? ` (${first[i].slice(0, 24)})` : ''}`]);
  const map = el('details', {}, el('summary', { text: 'Atur kolom' }), el('div', { class: 'grid2' },
    pick('Jenis file', [['sales', 'Laporan penjualan'], ['catalog', 'CSV metadata (untuk keyword)']], src.guess.kind, v => { src.guess.kind = v; }),
    ...SalesReport.FIELDS.map(f => pick(SALES_FIELDS[f], [['-1', f === 'sales' ? 'Tidak ada: 1 baris = 1 penjualan' : 'Tidak ada'], ...cols], src.guess.map[f], v => { src.guess.map[f] = +v; }))));
  map.open = !!src.open || !src.assets.length; map.addEventListener('toggle', () => { src.open = map.open; });
  return el('div', { class: 'sales-src' }, head, map);
}
async function addSalesFiles(files) {
  const failed = [];
  for (const f of files) {
    try {
      if (f.size > 30 * 1024 * 1024) throw new Error('lebih dari 30 MB');
      const rows = SalesReport.parseCsv(SalesReport.decode(new Uint8Array(await f.arrayBuffer())));
      if (rows.length < 2) throw new Error('tidak ada baris data');
      const guess = SalesReport.guess(rows), src = { name: f.name, kind: guess.kind, assets: SalesReport.aggregate(rows, guess), rows, guess };
      const old = sales.findIndex(s => s.name === f.name); // the same report again replaces the old copy
      if (old >= 0) sales[old] = src; else sales.push(src);
    } catch (e) { failed.push(`${f.name}: ${e.message}`); }
  }
  salesChanged();
  const unclear = sales.filter(s => s.rows && !s.assets.length).map(s => s.name);
  if (failed.length) notify(`Tidak bisa dibaca: ${failed.join('; ')}`, 'error', '#salesNotice');
  else if (unclear.length) notify(`Kolom di ${unclear.join(', ')} tidak dikenali. Pilih kolomnya di "Atur kolom".`, 'info', '#salesNotice');
  else notify('Laporan dimuat. Periksa apakah daftar di bawah sesuai dengan aset terlaris Anda.', 'success', '#salesNotice');
}
function wireSales() {
  $('#salesOpen').addEventListener('click', () => { learnedCache = null; $('#salesNotice').className = 'notice'; renderSales(); openModal('#salesModal'); $('#salesPick').focus(); });
  $('#salesPick').addEventListener('click', () => $('#salesFile').click());
  $('#salesFile').addEventListener('change', async e => { const files = [...e.target.files]; e.target.value = ''; if (files.length) await addSalesFiles(files); });
  $('#useSales').addEventListener('change', e => { opts.useSales = e.target.checked; persist(); });
  renderSales();
}

// ------------------------------------------------------------------ bulk edit & presets
function openModal(id) { $(id).classList.add('on'); }
function closeModals() { $$('.modal.on').forEach(m => m.classList.remove('on')); if (review.on) reviewClosed(); }
function openBulk() {
  const vis = visibleItems();
  if (!vis.length) return notify('Tidak ada aset yang tampil.', 'info');
  $('#bulkSub').textContent = `Berlaku untuk ${vis.length} aset yang sedang tampil (filter/pencarian saat ini).`;
  ['#bulkAdd', '#bulkRemove', '#bulkHint'].forEach(s => $(s).value = ''); $('#bulkCategory').value = ''; $('#bulkTrim').checked = false;
  $('#bulkNotice').className = 'notice'; openModal('#bulkModal'); $('#bulkAdd').focus();
}
function applyBulk() {
  const vis = visibleItems();
  const add = splitKeywords($('#bulkAdd').value), remove = new Set(splitKeywords($('#bulkRemove').value));
  const cat = $('#bulkCategory').value, hint = $('#bulkHint').value.trim(), front = $('#bulkAddFront').checked, trim = $('#bulkTrim').checked;
  if (!add.length && !remove.size && !cat && !hint && !trim) return notify('Isi minimal satu perubahan.', 'error', '#bulkNotice');
  const max = currentPlatform().keywords_max; let touched = 0;
  for (const it of vis) {
    if (hint) it.hint = hint;
    if (!it.meta) continue;
    let kws = it.meta.keywords.filter(k => !remove.has(k.toLowerCase()));
    if (add.length) { const rest = kws.filter(k => !add.includes(k)); kws = front ? [...add, ...rest] : [...rest, ...add.filter(a => !rest.includes(a))]; }
    if (trim) kws = kws.slice(0, max);
    it.meta.keywords = kws;
    if (cat) it.meta.category_id = +cat;
    touched++;
  }
  closeModals(); renderAll(); persist(); fullQc(true);
  notify(`Edit massal diterapkan ke ${touched} aset bermetadata${hint ? ` (petunjuk ke ${vis.length} aset)` : ''}.`);
}
function renderPresets() {
  $('#presetSelect').replaceChildren(el('option', { value: '', text: presets.length ? '— pilih preset —' : '— belum ada preset —' }), ...presets.map((p, i) => el('option', { value: String(i), text: p.name })));
}
function savePreset() {
  const name = (prompt('Nama preset (mis. "Vector bunga — EN"):') || '').trim();
  if (!name) return;
  const options = Object.fromEntries(PRESET_KEYS.map(k => [k, opts[k]]));
  const idx = presets.findIndex(p => p.name.toLowerCase() === name.toLowerCase());
  if (idx >= 0) presets[idx] = { name, options }; else presets.push({ name, options });
  renderPresets(); $('#presetSelect').value = String(idx >= 0 ? idx : presets.length - 1); persist(); notify(`Preset "${name}" disimpan.`);
}
function applyPreset() {
  const p = presets[+$('#presetSelect').value]; if (!p) return;
  Object.assign(opts, p.options); syncOptionInputs(); persist(); onOptsChanged(); notify(`Preset "${p.name}" dipakai.`);
}
function deletePreset() {
  const i = $('#presetSelect').value; if (i === '') return;
  if (!confirm(`Hapus preset "${presets[+i].name}"?`)) return;
  presets.splice(+i, 1); renderPresets(); persist();
}

// ------------------------------------------------------------------ settings
function renderEngine() {
  $$('#engineSeg button').forEach(b => b.classList.toggle('on', b.dataset.engine === opts.engine));
  renderOptsSummary();
  const p = settings?.provider, ps = p && settings.providers[p];
  if (opts.engine === 'local') {
    $('#engineText').textContent = 'Mesin lokal · offline'; $('#engineDot').className = 'dot off';
    $('#engineHint').textContent = 'Gratis & offline, tapi tidak melihat gambar: kualitas bergantung pada nama file / petunjuk.';
  } else if (ps) {
    const fb = (settings.fallback || []).filter(id => settings.providers[id]?.usable).map(provLabel);
    $('#engineText').textContent = `AI · ${provLabel(p)} · ${ps.model}${ps.usable ? '' : ' · belum siap'}`;
    $('#engineDot').className = `dot${ps.usable ? '' : ' off'}`;
    $('#engineHint').textContent = ps.usable ? `AI melihat pratinjau ${settings.preview_px}px lalu menulis judul, deskripsi & keyword. Paralel: ${settings.concurrency}.${fb.length ? ` Cadangan: ${fb.join(' → ')}.` : ''}` : 'API key / endpoint belum diisi — buka Pengaturan AI.';
  }
  updateEstimate();
}
function fillProviderFields() {
  const p = currentProvider(); const ps = settings.providers[p];
  renderModelPicker(p, ps.model);
  $('#setKey').value = '';
  const ks = $('#keyState');
  ks.textContent = ps.has_key ? `✓ Key aktif (${ps.key_hint})${ps.key_source === 'env' ? ' dari environment variable' : ''}` : ps.key_required ? '✗ Belum ada key' : '○ Key opsional (isi bila server Anda memintanya)';
  ks.className = `keystate ${ps.has_key || !ps.key_required ? 'ok' : 'no'}`;
  $('#clearKey').disabled = ps.key_source !== 'saved';
  const link = PROVIDERS[p]?.link;
  $('#keyLink').replaceChildren(...(link ? [document.createTextNode(ps.key_required ? 'Dapatkan key: ' : 'Info: '), el('a', { href: link, target: '_blank', rel: 'noreferrer', text: link.replace('https://', '') + ' ↗' })] : []));
  $('#baseField').classList.toggle('hidden', !ps.custom_base);
  renderGhostscript();
  $('#setBase').value = ps.base_url || ''; $('#setBase').placeholder = ps.default_base_url || 'http://localhost:1234/v1';
  renderFallback();
  fillPrice();
}
function fillPrice() {
  const pr = priceOf($('#setModel').value.trim());
  $('#setPriceIn').value = pr ? pr.input : ''; $('#setPriceOut').value = pr ? pr.output : '';
}
const liveModels = {};
const currentProvider = () => $('input[name=provider]:checked')?.value || 'gemini';
const normModel = (m, p) => typeof m === 'string' ? { id: m, note: '', group: provLabel(p) } : m;
const curatedModels = (p) => (PROVIDERS[p]?.models || []).map(m => normModel(m, p));
function renderProviderCards() {
  const order = settings.order || Object.keys(settings.providers);
  $('#provList').replaceChildren(...order.map(id => {
    const ps = settings.providers[id];
    const input = el('input', { type: 'radio', name: 'provider', value: id });
    input.addEventListener('change', fillProviderFields);
    const status = ps.usable ? ' ✓' : '';
    return el('label', {}, input, el('span', {}, document.createTextNode(provLabel(id) + status), el('small', { text: PROVIDERS[id]?.sub || SUBS[id] || '' })));
  }));
}
function renderGhostscript() {
  if (WEB) {
    $('#gsState').className = 'keystate no'; $('#ffState').className = 'keystate ok';
    $('#gsState').textContent = '○ Versi web: EPS/AI memakai thumbnail yang tersemat di file (±256 px). Untuk render penuh dengan Ghostscript, pakai aplikasi desktop atau sertakan JPG bernama sama.';
    $('#ffState').textContent = '✓ Video HEVC/H.265, ProRes, DNxHD dan lainnya dibaca langsung di browser ini. File tidak diunggah.';
    return;
  }
  const ff = settings.ffmpeg, fbox = $('#ffState');
  fbox.className = `keystate ${ff ? 'ok' : 'no'}`;
  fbox.replaceChildren(ff
    ? document.createTextNode(`✓ FFmpeg ${ff.version} terdeteksi — video HEVC/ProRes tetap bisa dianalisis.`)
    : el('span', {}, document.createTextNode('○ FFmpeg tidak ditemukan — video yang codec-nya tidak didukung WebView2 (HEVC/H.265, ProRes) hanya dibaca dari nama file. Pasang dari '),
        el('a', { href: 'https://www.gyan.dev/ffmpeg/builds/', target: '_blank', rel: 'noreferrer', text: 'gyan.dev ↗' }), document.createTextNode(' atau "winget install ffmpeg", lalu buka ulang aplikasi.')));
  const gs = settings.ghostscript, box = $('#gsState');
  box.className = `keystate ${gs ? 'ok' : 'no'}`;
  box.replaceChildren(gs
    ? document.createTextNode(`✓ Ghostscript ${gs.version} terdeteksi — EPS/AI dirender penuh (1024 px).`)
    : el('span', {}, document.createTextNode('○ Ghostscript tidak ditemukan — EPS/AI memakai thumbnail tersemat (±256 px). Pasang dari '),
        el('a', { href: 'https://ghostscript.com/releases/gsdnld.html', target: '_blank', rel: 'noreferrer', text: 'ghostscript.com ↗' }), document.createTextNode(' lalu buka ulang aplikasi.')));
}
function renderFallback() {
  const p = currentProvider(), max = settings.max_fallbacks || 2, chosen = (settings.fallback || []).filter(id => id !== p);
  const order = (settings.order || Object.keys(settings.providers)).filter(id => id !== p);
  $('#fallbackList').replaceChildren(...Array.from({ length: max }, (_, i) => {
    const sel = el('select', { 'aria-label': `Cadangan ${i + 1}` }, el('option', { value: '', text: `Cadangan ${i + 1}: — tidak ada —` }),
      ...order.map(id => el('option', { value: id, text: `Cadangan ${i + 1}: ${provLabel(id)} · ${settings.providers[id].model}${settings.providers[id].usable ? '' : ' (belum siap)'}` })));
    sel.value = chosen[i] || ''; sel.dataset.fallback = String(i);
    return sel;
  }));
}
const chosenFallback = () => [...new Set($$('#fallbackList select').map(s => s.value).filter(Boolean))];
const familyVersion = (id) => { const v = parseFloat((id.match(/^gemini-(\d+(?:\.\d+)?)/) || [])[1]); return isNaN(v) ? null : v; };
function renderModelPicker(p, chosen) {
  const sel = $('#setModelPick'), curated = curatedModels(p);
  const known = new Set(curated.map(m => m.id));
  const groups = new Map();
  const add = (g, m) => { if (!groups.has(g)) groups.set(g, []); groups.get(g).push(m); };
  curated.forEach(m => add(m.group, m));
  (liveModels[p] || []).filter(m => !known.has(m.id)).forEach(m => add('Lainnya dari akun Anda (API)', { id: m.id, note: m.display_name }));
  const options = [];
  for (const [g, list] of groups) options.push(el('optgroup', { label: g }, ...list.map(m => el('option', { value: m.id, text: m.note ? `${m.id} — ${m.note}` : m.id }))));
  options.push(el('optgroup', { label: 'Manual' }, el('option', { value: '__custom', text: 'Ketik ID model sendiri…' })));
  sel.replaceChildren(...options);
  const inList = [...sel.options].some(o => o.value === chosen);
  sel.value = inList ? chosen : '__custom';
  $('#setModel').value = chosen; $('#setModel').classList.toggle('hidden', inList);
  $('#fetchModels').classList.toggle('hidden', !settings.providers[p]?.list_models);
  updateModelHint();
}
function updateModelHint() {
  const p = currentProvider(), id = $('#setModel').value.trim();
  const m = curatedModels(p).find(x => x.id === id);
  let warn = '';
  if (m && /Deprecated/.test(m.note)) warn = ' ⚠ Model ini deprecated: Google mengalihkan permintaan otomatis — sebaiknya pilih penggantinya.';
  const v = p === 'gemini' ? familyVersion(id) : null;
  if (v !== null && v < 3) warn = ' ⚠ Gemini 1.x/2.x sudah dihentikan Google; permintaan akan gagal.';
  $('#modelHint').textContent = (PROVIDERS[p]?.hint || '') + warn;
}
function openSettings() {
  if (!settings) return;
  renderProviderCards();
  $(`input[name=provider][value=${settings.provider}]`).checked = true; $('#setConc').value = settings.concurrency; $('#setPreview').value = String(settings.preview_px || 768);
  fillProviderFields(); $('#setNotice').className = 'notice'; openModal('#settingsModal'); $('#setModelPick').focus();
}
async function saveSettings(extra = {}) {
  const p = currentProvider(); const model = $('#setModel').value.trim();
  const pin = parseFloat($('#setPriceIn').value), pout = parseFloat($('#setPriceOut').value);
  const prov = { model, api_key: $('#setKey').value.trim(), ...extra };
  if (settings.providers[p]?.custom_base) prov.base_url = $('#setBase').value.trim();
  const body = { provider: p, fallback: chosenFallback(), concurrency: +$('#setConc').value || 3, preview_px: +$('#setPreview').value || 768, providers: { [p]: prov } };
  if (model) body.price = { model, input: isFinite(pin) ? pin : 0, output: isFinite(pout) ? pout : 0 };
  settings = await api('/api/settings', body);
  renderProviderCards(); $(`input[name=provider][value=${p}]`).checked = true;
  fillProviderFields(); renderEngine(); renderUsage();
}

// ------------------------------------------------------------------ wiring
const OPTION_BINDINGS = [
  ['language', 'language'], ['assetType', 'assetType'], ['style', 'style'], ['background', 'background'], ['aiGenerated', 'aiGenerated'],
  ['exportFormat', 'exportFormat'], ['vecteezyLicense', 'vecteezyLicense'], ['keywordTarget', 'keywordTarget', 'input', v => Math.min(49, Math.max(5, +v || 45))],
  ['titleMax', 'titleMax', 'input', v => Math.min(200, Math.max(30, +v || 70))], ['extraKeywords', 'extraKeywords', 'input'], ['hintTemplate', 'hintTemplate', 'input'],
  ['aiModel', 'aiModel', 'input'], ['queueFilter', 'queueFilter'], ['folderPath', 'folderPath', 'input'], ['scanRecursive', 'scanRecursive'], ['scanEmbedded', 'scanEmbedded'],
];
function syncOptionInputs() {
  for (const [id, key] of OPTION_BINDINGS) { const n = $('#' + id); if (n.type === 'checkbox') n.checked = !!opts[key]; else n.value = opts[key] ?? ''; }
}
function bindOptions() {
  for (const [id, key, evt = 'change', cast = v => v] of OPTION_BINDINGS) {
    const n = $('#' + id);
    n.addEventListener(evt, () => {
      opts[key] = n.type === 'checkbox' ? n.checked : cast(n.value); persist(); onOptsChanged(key);
    });
  }
  syncOptionInputs();
}
function onOptsChanged(key) {
  renderOptsSummary();
  $('#aiGenBox').classList.toggle('hidden', !opts.aiGenerated);
  $('#vecteezyLicense').classList.toggle('hidden', opts.exportFormat !== 'vecteezy');
  $('#customEdit').classList.toggle('hidden', opts.exportFormat !== 'custom');
  const p = platformById(opts.exportFormat);
  $('#platformNote').textContent = p ? `${p.label}: judul ≤ ${p.title_max} karakter (disarankan ≤ ${p.title_recommended}), keyword ${p.keywords_min}–${p.keywords_max}. ${p.note}` :
    opts.exportFormat === 'custom' ? 'Template kustom: kolom dan pemisah Anda tentukan sendiri (Atur kolom…). Cek kualitas memakai aturan Adobe Stock.' : 'Semua kolom untuk Excel/Sheets (dengan BOM). Cek kualitas memakai aturan Adobe Stock.';
  $('#exportBtn').classList.toggle('hidden', p ? !p.has_csv : false);
  if (key === 'queueFilter') renderQueue();
  if (key === 'exportFormat') { updateCounters(); if (items.some(i => i.meta)) fullQc(true); else renderQc(); }
  if (key === 'titleMax') updateCounters();
}
function renderAll() { renderQueue(); renderEditor(); renderEngine(); renderUsage(); }
function renderFormatOptions() {
  const sel = $('#exportFormat');
  sel.replaceChildren(el('optgroup', { label: 'Platform' }, ...platforms.map(p => el('option', { value: p.id, text: p.has_csv ? `${p.label} CSV` : `${p.label} (tulis ke file)` }))),
    el('optgroup', { label: 'Lainnya' }, ...EXTRA_FORMATS.map(f => el('option', { value: f.id, text: f.label }))));
  sel.value = opts.exportFormat; if (!sel.value) { opts.exportFormat = 'adobe'; sel.value = 'adobe'; }
}

function wire() {
  bindOptions();

  $$('.seg[role=tablist] button').forEach(b => b.addEventListener('click', () => {
    $$('.seg[role=tablist] button').forEach(x => x.classList.toggle('on', x === b));
    for (const m of ['files', 'folder', 'text']) $('#mode' + m[0].toUpperCase() + m.slice(1)).classList.toggle('hidden', b.dataset.mode !== m);
  }));
  $$('#engineSeg button').forEach(b => b.addEventListener('click', () => { opts.engine = b.dataset.engine; persist(); renderEngine(); }));

  const drop = $('#drop'), input = $('#fileInput');
  input.addEventListener('change', () => { addFiles(input.files); input.value = ''; });
  drop.addEventListener('keydown', e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); } });
  ['dragenter', 'dragover'].forEach(t => drop.addEventListener(t, e => { e.preventDefault(); drop.classList.add('over'); }));
  ['dragleave', 'drop'].forEach(t => drop.addEventListener(t, e => { e.preventDefault(); drop.classList.remove('over'); }));
  drop.addEventListener('drop', e => addFiles(e.dataTransfer.files));
  // Dropping files anywhere on the page should not navigate away.
  window.addEventListener('dragover', e => e.preventDefault());
  window.addEventListener('drop', e => { e.preventDefault(); if (e.dataTransfer?.files?.length && !drop.contains(e.target)) addFiles(e.dataTransfer.files); });
  $('#addText').addEventListener('click', addTextLines);
  $('#scanBtn').addEventListener('click', scanFolder);
  $('#folderPath').addEventListener('keydown', e => { if (e.key === 'Enter') scanFolder(); });
  $('#pickFolder').addEventListener('click', async () => {
    try { const r = await api('/api/folder/pick', {}); if (r.path) { $('#folderPath').value = r.path; opts.folderPath = r.path; persist(); scanFolder(); } }
    catch (e) { notify(e.message, 'error'); }
  });

  $('#runBtn').addEventListener('click', () => run(pendingItems()));
  $('#stopBtn').addEventListener('click', () => { stopRequested = true; notify('Menghentikan setelah permintaan yang sedang berjalan…', 'info'); });
  $('#regenAll').addEventListener('click', () => { const vis = visibleItems(); if (vis.length && confirm(`Generate ulang ${vis.length} aset yang tampil? Editan manual akan ditimpa dan token akan terpakai.`)) run(vis); });
  $('#removeShown').addEventListener('click', () => {
    const vis = new Set(visibleItems()); if (!vis.size) return;
    if (!confirm(`Hapus ${vis.size} aset yang tampil dari antrean? (File asli di disk tidak dihapus.)`)) return;
    items = items.filter(i => !vis.has(i)); if (!items.some(i => i.uid === selected)) selected = items[0]?.uid || null; renderAll(); persist();
  });
  let searchTimer; $('#queueSearch').addEventListener('input', () => { clearTimeout(searchTimer); searchTimer = setTimeout(renderQueue, 150); });

  const edit = (id, fn) => $('#' + id).addEventListener('input', e => { const it = current(); if (it) { fn(it, e.target.value); changed(); } });
  edit('edFilename', (it, v) => it.filename = v.trim());
  edit('edHint', (it, v) => it.hint = v);
  edit('edTitle', (it, v) => ensureMeta(it).title = v);
  edit('edDesc', (it, v) => ensureMeta(it).description = v);
  edit('edReleases', (it, v) => it.releases = v);
  edit('edPrompt', (it, v) => it.prompt = v);
  $('#edKind').addEventListener('change', e => { const it = current(); if (it) { it.kind = e.target.value; persist(); } });
  $('#edCategory').addEventListener('change', e => { const it = current(); if (it) { ensureMeta(it).category_id = +e.target.value; changed(); } });
  $('#edRegen').addEventListener('click', () => { const it = current(); if (it && !running) run([it]); });
  $('#kwBulkToggle').addEventListener('click', () => {
    const ta = $('#kwBulk'), chips = $('#chips'), it = current(); if (!it) return;
    if (ta.classList.contains('hidden')) { ta.value = (it.meta?.keywords || []).join(', '); ta.classList.remove('hidden'); chips.classList.add('hidden'); $('#kwBulkToggle').textContent = 'Selesai'; ta.focus(); }
    else { const m = ensureMeta(it); const seen = new Set(); m.keywords = splitKeywords(ta.value).filter(k => !seen.has(k) && seen.add(k)); ta.classList.add('hidden'); chips.classList.remove('hidden'); $('#kwBulkToggle').textContent = 'Edit teks'; changed(); renderChips(); }
  });
  $$('[data-copy]').forEach(b => b.addEventListener('click', () => {
    const it = current(); if (!it?.meta) return notify('Belum ada metadata.', 'error'); const m = it.meta;
    ({ title: () => copyText(m.title, 'Title'), description: () => copyText(m.description, 'Deskripsi'), keywords: () => copyText(m.keywords.join(', '), 'Keywords'), all: () => copyText(itemText(it), 'Metadata') })[b.dataset.copy]();
  }));
  const nav = (d) => { const vis = visibleItems(); const list = vis.includes(current()) ? vis : items; const i = list.indexOf(current()); const next = list[i + d]; if (next) { select(next.uid); $(`.qi[data-uid="${next.uid}"]`)?.scrollIntoView({ block: 'nearest' }); } };
  $('#queue').addEventListener('keydown', e => { const d = { ArrowDown: 1, ArrowUp: -1 }[e.key]; if (d && !e.altKey) { e.preventDefault(); nav(d); } });
  const box = $('#optsBox'); box.open = localStorage.getItem('sms.v2.optsOpen') === '1';
  box.addEventListener('toggle', () => localStorage.setItem('sms.v2.optsOpen', box.open ? '1' : '0'));
  $('#prevBtn').addEventListener('click', () => nav(-1));
  $('#nextBtn').addEventListener('click', () => nav(1));
  document.addEventListener('keydown', e => {
    if (review.on) return reviewKey(e);
    if (e.key === 'Escape') closeModals();
    if (e.altKey && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) { e.preventDefault(); nav(e.key === 'ArrowDown' ? 1 : -1); }
  });
  $('#removeBtn').addEventListener('click', () => { const i = items.indexOf(current()); if (i < 0) return; items.splice(i, 1); selected = items[Math.min(i, items.length - 1)]?.uid || null; renderAll(); persist(); });
  $('#exportBtn').addEventListener('click', exportCsv);
  $('#qcBtn').addEventListener('click', () => fullQc(false));
  $('#embedBtn').addEventListener('click', embedFiles);

  // modals
  $$('[data-close]').forEach(b => b.addEventListener('click', closeModals));
  $$('.modal').forEach(m => m.addEventListener('click', e => { if (e.target === m) closeModals(); }));
  wireReview(); wireSales();
  $('#batchBtn').addEventListener('click', submitBatch);
  wireUpdates();
  $('#bulkOpen').addEventListener('click', openBulk); $('#bulkApply').addEventListener('click', applyBulk);
  $('#customEdit').addEventListener('click', () => { $('#customCols').value = opts.customColumns; $('#customDelim').value = opts.customDelim; $('#customBom').checked = !!opts.customBom; openModal('#customModal'); });
  $('#customSave').addEventListener('click', () => { opts.customColumns = $('#customCols').value; opts.customDelim = $('#customDelim').value; opts.customBom = $('#customBom').checked; persist(); closeModals(); notify(`Template kustom disimpan (${parseCustomColumns().length} kolom).`); });
  $('#presetSave').addEventListener('click', savePreset); $('#presetDelete').addEventListener('click', deletePreset); $('#presetSelect').addEventListener('change', applyPreset);

  // settings
  $('#openSettings').addEventListener('click', openSettings);
  $('#setModelPick').addEventListener('change', e => {
    const custom = e.target.value === '__custom'; $('#setModel').classList.toggle('hidden', !custom);
    if (custom) { $('#setModel').value = ''; $('#setModel').focus(); } else $('#setModel').value = e.target.value;
    updateModelHint(); fillPrice();
  });
  $('#setModel').addEventListener('input', () => { updateModelHint(); fillPrice(); });
  $('#fetchModels').addEventListener('click', async () => {
    const b = $('#fetchModels'); b.disabled = true; b.textContent = 'Mengambil…';
    try {
      const p = currentProvider();
      if ($('#setKey').value.trim() || !$('#baseField').classList.contains('hidden')) await saveSettings(); // a fresh key/endpoint must be saved before listing
      const r = await api(`/api/models?provider=${encodeURIComponent(p)}`);
      // Gemini "mulai dari 3.5": hide older families; unknown naming schemes are kept so future models still show.
      liveModels[p] = p === 'gemini' ? r.models.filter(m => { const v = familyVersion(m.id); return v === null || v >= 3.5; }) : r.models;
      renderModelPicker(p, $('#setModel').value.trim());
      notify(`${liveModels[p].length} model ${provLabel(p)}${p === 'gemini' ? ' (≥ 3.5)' : ''} tersedia.${p !== 'gemini' ? ' Pastikan model yang dipilih menerima input gambar.' : ''}`, 'success', '#setNotice');
    } catch (e) { notify(e.message, 'error', '#setNotice'); }
    finally { b.disabled = false; b.textContent = '↻ Ambil daftar terbaru dari API'; }
  });
  $('#saveSettings').addEventListener('click', async () => {
    const b = $('#saveSettings'); if (b.disabled) return; b.disabled = true;
    try {
      await saveSettings();
      if (opts.engine !== 'ai') { opts.engine = 'ai'; persist(); renderEngine(); }
      const p = settings.provider, ps = settings.providers[p];
      // Without a key the AI cannot run yet: stay open and say so.
      if (!ps.usable) return notify('Pengaturan tersimpan, tetapi API key atau endpoint belum diisi.', 'info', '#setNotice');
      closeModals(); $('#openSettings').focus();
      notify(`Pengaturan disimpan: ${provLabel(p)} · ${ps.model}.`);
    } catch (e) { notify(e.message, 'error', '#setNotice'); }
    finally { b.disabled = false; }
  });
  $('#clearKey').addEventListener('click', async () => { if (!confirm('Hapus API key tersimpan untuk penyedia ini?')) return; try { await saveSettings({ clear_key: true, api_key: '' }); notify('API key dihapus.', 'success', '#setNotice'); } catch (e) { notify(e.message, 'error', '#setNotice'); } });
  $('#testBtn').addEventListener('click', async () => {
    const b = $('#testBtn'); b.disabled = true; b.textContent = 'Menguji…';
    try { await saveSettings(); const r = await api('/api/settings/test', {}); notify(`Berhasil ✓ ${provLabel(r.provider)} · ${r.model} menjawab: "${r.sample_title}"`, 'success', '#setNotice'); }
    catch (e) { notify(e.message, 'error', '#setNotice'); }
    finally { b.disabled = false; b.textContent = 'Tes koneksi'; }
  });
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') flush(); });
  window.addEventListener('beforeunload', () => { if (dirty) flush(); });
}

async function init() {
  let migrated = false;
  try {
    const [cats, s, plats, h] = await Promise.all([api('/api/categories'), api('/api/settings'), api('/api/platforms'), api('/api/health')]);
    categories = cats.categories; settings = s; platforms = plats.platforms; health = h;
    migrated = await restore();
  } catch (e) {
    notify(WEB ? `Gagal menyiapkan aplikasi di browser: ${e.message}` : 'Tidak bisa terhubung ke server lokal. Pastikan aplikasi masih berjalan.', 'error');
    return;
  }
  const catOptions = () => categories.map(c => el('option', { value: String(c.id), text: `${c.id} · ${c.en}` }));
  $('#edCategory').replaceChildren(...catOptions());
  $('#rvCat').replaceChildren(...catOptions());
  $('#bulkCategory').replaceChildren(el('option', { value: '', text: '— tidak diubah —' }), ...catOptions());
  $('#pickFolder').classList.toggle('hidden', !health.folder_picker);
  if (WEB) WEB.adaptUi(health);
  renderFormatOptions(); renderPresets();
  if (items.length) selected = items[0].uid;
  wire(); onOptsChanged();
  renderAll();
  if (!settings.providers[settings.provider].usable && opts.engine === 'ai' && !localStorage.getItem('sms.v2.seenSettings')) { localStorage.setItem('sms.v2.seenSettings', '1'); setTimeout(openSettings, 300); }
  if (batches.length) checkBatches();
  if (migrated) notify(`${items.length} aset dari versi sebelumnya dipindahkan ke penyimpanan baru. Pratinjau lama tidak tersimpan — seret ulang file bila ingin AI menganalisis gambarnya.`, 'info');
  if (items.some(i => i.source === 'folder' && ((i.hasPreview && !i.dhash) || (i.needsBrowserPreview && !i.hasPreview)))) prepareFolderPreviews();
}
init();
