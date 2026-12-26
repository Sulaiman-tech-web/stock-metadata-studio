// Stock Metadata Studio — web version backend.
//
// The desktop app is a local Rust server plus web/app.js. Here the same app.js runs unchanged
// in an ordinary browser: this module answers its /api/* requests inside the page, using the
// Rust core compiled to WebAssembly (webapp/wasm) and browser storage (IndexedDB).
//
// Privacy model: nothing is sent to any server of ours (there is none). API keys, the workspace
// and previews stay in this browser; AI requests go straight from the browser to the provider
// the user picked, with the user's own key.

import init, * as core from './pkg/sms_web.js';

const RASTER_BROWSER = ['jpg', 'jpeg', 'png', 'webp', 'gif', 'bmp', 'avif'];
const RASTER_ALL = [...RASTER_BROWSER, 'tif', 'tiff'];
const VECTOR = ['eps', 'ai'];
const VIDEO = ['mp4', 'mov', 'webm', 'm4v'];
const SUPPORTED = [...RASTER_ALL, ...VECTOR, ...VIDEO, 'svg'];
const EMBEDDABLE = ['jpg', 'jpeg', 'png'];
const MAX_SCAN_FILES = 20000;
const MAX_SCAN_DEPTH = 4;
const PREVIEW_PX = 1024;
const extOf = (name) => (name.includes('.') ? name.split('.').pop().toLowerCase() : '');
const stemOf = (name) => (name.includes('.') ? name.slice(0, name.lastIndexOf('.')) : name).toLowerCase();

// ------------------------------------------------------------------ IndexedDB

const DB_NAME = 'stock-metadata-studio';
const STORES = ['kv', 'previews', 'thumbs'];
let dbPromise = null;
function db() {
  if (!dbPromise) {
    dbPromise = new Promise((resolve, reject) => {
      const req = indexedDB.open(DB_NAME, 1);
      req.onupgradeneeded = () => { for (const s of STORES) if (!req.result.objectStoreNames.contains(s)) req.result.createObjectStore(s); };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error || new Error('IndexedDB tidak tersedia (mode privat?)'));
      req.onblocked = () => reject(new Error('Tutup tab lain aplikasi ini lalu muat ulang.'));
    });
  }
  return dbPromise;
}
async function tx(store, mode, fn) {
  const d = await db();
  return new Promise((resolve, reject) => {
    const t = d.transaction(store, mode);
    const s = t.objectStore(store);
    let result;
    Promise.resolve(fn(s)).then((r) => { result = r; }, reject);
    t.oncomplete = () => resolve(result instanceof IDBRequest ? result.result : result);
    t.onerror = () => reject(t.error);
    t.onabort = () => reject(t.error || new Error('Penyimpanan browser gagal (kuota penuh?)'));
  });
}
const idbGet = (store, key) => tx(store, 'readonly', (s) => s.get(key));
const idbPut = (store, key, value) => tx(store, 'readwrite', (s) => { s.put(value, key); });
const idbDel = (store, key) => tx(store, 'readwrite', (s) => { s.delete(key); });
const idbKeys = (store) => tx(store, 'readonly', (s) => s.getAllKeys());

// ------------------------------------------------------------------ state

let configText = '{}';
let catalog = null;
/** uid → { root: folder name, path: "sub/main.eps", preview: "sub/main.jpg" | null } */
let registry = {};
let folder = null; // FileSystemDirectoryHandle of the last picked folder
const thumbUrls = new Map(); // uid → object URL
const sessionFiles = new Map(); // uid → File dropped in this page session (for embedding)
let zipEntries = []; // embedded copies of dropped files, downloaded by finishEmbed()

async function saveConfig(text) { configText = text; await idbPut('kv', 'config', text); }

function setThumb(uid, blob) {
  const old = thumbUrls.get(uid);
  if (old) URL.revokeObjectURL(old);
  if (blob) thumbUrls.set(uid, URL.createObjectURL(blob)); else thumbUrls.delete(uid);
}

async function storePrepared(uid, p, source) {
  const thumb = new Blob([p.thumb], { type: 'image/jpeg' });
  await idbPut('previews', uid, { preview: new Blob([p.preview], { type: 'image/jpeg' }), dhash: p.dhash, source, width: p.width, height: p.height });
  await idbPut('thumbs', uid, thumb);
  setThumb(uid, thumb);
  return { ok: true, dhash: p.dhash, source };
}

// ------------------------------------------------------------------ responses

class ApiError extends Error { constructor(status, message) { super(message); this.status = status; } }
const json = (data, status = 200) => new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
/** Errors thrown by the wasm core are JSON strings {status, error}. */
function coreError(e) {
  if (typeof e === 'string') {
    try { const v = JSON.parse(e); if (v && v.error) return Object.assign(new ApiError(v.status || 400, v.error), { quota: v.quota, retry_after_ms: v.retry_after_ms }); } catch { /* not JSON */ }
    return new ApiError(500, e);
  }
  return e instanceof ApiError ? e : new ApiError(500, e?.message || String(e));
}
const call = async (fn) => { try { return await fn(); } catch (e) { throw coreError(e); } };
const bytesOf = async (blob) => new Uint8Array(await blob.arrayBuffer());

// ------------------------------------------------------------------ folder access (Chrome/Edge)

const canPickFolder = () => typeof window.showDirectoryPicker === 'function';

async function ensurePermission(handle, mode = 'readwrite') {
  if ((await handle.queryPermission({ mode })) === 'granted') return true;
  try { return (await handle.requestPermission({ mode })) === 'granted'; } catch { return false; } // needs a click
}

async function folderHandle(needWrite = false) {
  if (!folder) throw new ApiError(400, 'Belum ada folder yang dipilih. Klik "Pilih…".');
  if (!(await ensurePermission(folder, needWrite ? 'readwrite' : 'read'))) {
    throw new ApiError(403, `Browser belum diberi izin ${needWrite ? 'menulis ke' : 'membaca'} folder "${folder.name}". Klik "Pindai folder" lalu pilih Izinkan.`);
  }
  return folder;
}

async function fileAt(rel) {
  const dir = await folderHandle();
  const parts = rel.split('/');
  let d = dir;
  for (const p of parts.slice(0, -1)) d = await d.getDirectoryHandle(p);
  return d.getFileHandle(parts[parts.length - 1]);
}

async function collect(dir, prefix, depth, recursive, out) {
  const entries = [];
  for await (const [name, h] of dir.entries()) entries.push([name, h]);
  entries.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
  for (const [name, h] of entries) {
    if (out.length >= MAX_SCAN_FILES) break;
    if (name.startsWith('.') || name.endsWith('.crswap')) continue;
    if (h.kind === 'directory') { if (recursive && depth < MAX_SCAN_DEPTH) { try { await collect(h, prefix + name + '/', depth + 1, recursive, out); } catch { /* unreadable: skip */ } } }
    else if (SUPPORTED.includes(extOf(name))) out.push({ rel: prefix + name, name, handle: h });
  }
}

/** Same grouping as the desktop scan: (directory, stem) → main file + preview file. */
async function scanFolder({ path, recursive, read_embedded }) {
  const dir = await folderHandle(true);
  if (path && path !== dir.name) throw new ApiError(400, `Folder "${path}" tidak bisa dibuka dari browser dengan mengetik namanya. Klik "Pilih…".`);
  const files = [];
  await collect(dir, '', 0, !!recursive, files);
  const truncated = files.length >= MAX_SCAN_FILES;
  const groups = new Map();
  for (const f of files) {
    const k = f.rel.slice(0, f.rel.length - f.name.length) + '\u0000' + stemOf(f.name);
    if (!groups.has(k)) groups.set(k, []);
    groups.get(k).push(f);
  }
  const mainRank = (f) => { const e = extOf(f.name); return VECTOR.includes(e) ? 0 : e === 'svg' ? 1 : VIDEO.includes(e) ? 2 : 3; };
  const prevRank = (f) => { const e = extOf(f.name); return RASTER_ALL.includes(e) ? 0 : e === 'svg' ? 1 : VIDEO.includes(e) ? 2 : 9; };
  const assets = [];
  for (const group of groups.values()) {
    group.sort((a, b) => (a.rel < b.rel ? -1 : 1));
    const main = group.reduce((m, f) => (mainRank(f) < mainRank(m) ? f : m));
    const withPrev = group.filter((f) => prevRank(f) < 9);
    let preview = withPrev.length ? withPrev.reduce((m, f) => (prevRank(f) < prevRank(m) ? f : m)) : null;
    if (!preview && VECTOR.includes(extOf(main.name))) preview = main; // embedded thumbnail
    const pext = preview ? extOf(preview.name) : '';
    const serverPreview = RASTER_ALL.includes(pext) || VECTOR.includes(pext);
    const uid = core.uid_for(`${dir.name}/${main.rel}`);
    registry[uid] = { root: dir.name, path: main.rel, preview: preview ? preview.rel : null };
    let embedded = null, size = 0;
    try {
      const file = await main.handle.getFile();
      size = file.size;
      if (read_embedded && EMBEDDABLE.includes(extOf(main.name))) {
        // Metadata sits in the first segments for JPEG; PNG may keep XMP after the image data.
        const part = extOf(main.name) === 'png' ? file : file.slice(0, 2 * 1024 * 1024);
        const m = core.read_metadata(await bytesOf(part));
        if (m) embedded = JSON.parse(m);
      }
    } catch { /* unreadable file: listed without size/metadata */ }
    assets.push({
      uid, filename: main.name, path: `${dir.name}/${main.rel}`, files: group.map((f) => f.name), kind: VECTOR.includes(extOf(main.name)) || extOf(main.name) === 'svg' ? 'vector' : VIDEO.includes(extOf(main.name)) ? 'video' : 'photo',
      server_preview: serverPreview, browser_preview: !serverPreview && !!preview, size, embedded,
    });
  }
  await idbPut('kv', 'registry', registry);
  return { assets, truncated, limit: MAX_SCAN_FILES };
}

// ------------------------------------------------------------------ previews

/** Browser-decodable raster → 1024 px JPEG via the native decoder (fast, honours EXIF rotation). */
async function browserJpeg(blob) {
  const bmp = await createImageBitmap(blob);
  try {
    const scale = Math.min(1, PREVIEW_PX / Math.max(bmp.width, bmp.height));
    const w = Math.max(1, Math.round(bmp.width * scale)), h = Math.max(1, Math.round(bmp.height * scale));
    const c = typeof OffscreenCanvas === 'function' ? new OffscreenCanvas(w, h) : Object.assign(document.createElement('canvas'), { width: w, height: h });
    const ctx = c.getContext('2d'); ctx.fillStyle = '#fff'; ctx.fillRect(0, 0, w, h); ctx.drawImage(bmp, 0, 0, w, h);
    return c.convertToBlob ? await c.convertToBlob({ type: 'image/jpeg', quality: 0.9 }) : await new Promise((r) => c.toBlob(r, 'image/jpeg', 0.9));
  } finally { bmp.close(); }
}

async function previewFromFile(uid, file) {
  const ext = extOf(file.name);
  if (RASTER_BROWSER.includes(ext)) {
    try { const jpeg = await browserJpeg(file); return storePrepared(uid, await call(async () => core.prepare(await bytesOf(jpeg))), 'image'); }
    catch { /* CMYK JPEG etc.: try the Rust decoder below */ }
  }
  if (RASTER_ALL.includes(ext) || VECTOR.includes(ext)) {
    if (file.size > 200 * 1024 * 1024) throw new ApiError(413, 'File terlalu besar untuk dibuat pratinjau di browser (maks. 200 MB).');
    const p = await call(async () => core.prepare(await bytesOf(file)));
    return storePrepared(uid, p, p.source);
  }
  throw new ApiError(404, 'Pratinjau belum ada.');
}

async function ensure({ uids }) {
  if (!Array.isArray(uids) || uids.length > 200) throw new ApiError(400, 'Maksimal 200 aset per permintaan.');
  const results = {};
  const todo = [];
  for (const uid of uids) {
    const rec = await idbGet('previews', uid);
    if (rec) results[uid] = { ok: true, dhash: rec.dhash };
    else todo.push(uid);
  }
  if (todo.length) await folderHandle(); // permission problem → whole call fails, nothing is marked
  // A few at a time: decoding is CPU and memory bound.
  const worker = async () => {
    while (todo.length) {
      const uid = todo.shift(); const e = registry[uid];
      try {
        if (!e?.preview) throw new ApiError(404, 'Pratinjau belum ada.');
        results[uid] = await previewFromFile(uid, await (await fileAt(e.preview)).getFile());
      } catch (err) { results[uid] = { ok: false, error: `${e?.preview?.split('/').pop() || uid}: ${coreError(err).message}` }; }
    }
  };
  await Promise.all([worker(), worker(), worker()]);
  return { results };
}

async function rawFile(uid) {
  const e = registry[uid];
  if (!e) throw new ApiError(404, 'Aset tidak terdaftar. Pindai ulang foldernya.');
  return (await fileAt(e.preview || e.path)).getFile();
}

// ------------------------------------------------------------------ video frames
// Codecs this browser cannot play (HEVC/H.265, ProRes, DNxHD...): a small FFmpeg build in a worker
// (webapp/video), downloaded the first time it is needed.
const VIDEO_TIMEOUT = 90000;
let videoWorker = null, videoIdle = 0, videoSeq = 0, videoQueue = Promise.resolve();

function stopVideoWorker() { videoWorker?.terminate(); videoWorker = null; }

function decodeVideo(file, maxPx) {
  return new Promise((resolve, reject) => {
    clearTimeout(videoIdle);
    videoWorker ??= new Worker(new URL('./video/worker.js', import.meta.url), { type: 'module' });
    const w = videoWorker, id = ++videoSeq;
    const finish = (fn, value, restart) => {
      clearTimeout(timer); w.onmessage = w.onerror = null;
      // WebAssembly memory never shrinks: drop the worker once the batch is over.
      if (restart) stopVideoWorker(); else videoIdle = setTimeout(stopVideoWorker, 20000);
      fn(value);
    };
    const timer = setTimeout(() => finish(reject, new Error('Video terlalu berat untuk dibaca di browser ini (lebih dari 90 detik).'), true), VIDEO_TIMEOUT);
    w.onerror = (e) => { e.preventDefault(); finish(reject, new Error('Decoder video gagal dimuat. Periksa koneksi, lalu coba lagi.'), true); };
    w.onmessage = ({ data }) => {
      if (data.id !== id) return;
      if (data.error) finish(reject, new Error(data.error), data.fatal); else finish(resolve, data);
    };
    w.postMessage({ id, file, maxPx });
  });
}

/** An upright canvas with a representative frame. Queued: one 4K decode at a time is enough memory. */
function videoFrame(file, maxPx) {
  const job = videoQueue.then(async () => {
    const f = await decodeVideo(file, maxPx);
    const flat = new OffscreenCanvas(f.width, f.height);
    flat.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(f.pixels.buffer), f.width, f.height), 0, 0);
    if (!f.rotation) return flat;
    const side = f.rotation % 180 !== 0;
    const out = new OffscreenCanvas(side ? f.height : f.width, side ? f.width : f.height);
    const g = out.getContext('2d');
    g.translate(out.width / 2, out.height / 2);
    g.rotate((f.rotation * Math.PI) / 180);
    g.drawImage(flat, -f.width / 2, -f.height / 2);
    return out;
  });
  videoQueue = job.catch(() => {});
  return job;
}

// ------------------------------------------------------------------ embedding

const CRC_TABLE = (() => { const t = new Uint32Array(256); for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; t[n] = c >>> 0; } return t; })();
function crc32(bytes) { let c = 0xffffffff; for (let i = 0; i < bytes.length; i++) c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; }

/** Uncompressed ZIP (JPEG/PNG do not compress further). Parts stay Blobs, so memory stays low. */
function buildZip(entries) {
  const enc = new TextEncoder(); const parts = []; const central = []; let offset = 0;
  const d = new Date(); const time = (d.getHours() << 11) | (d.getMinutes() << 5) | (d.getSeconds() >> 1); const date = ((d.getFullYear() - 1980) << 9) | ((d.getMonth() + 1) << 5) | d.getDate();
  const seen = new Map();
  for (const e of entries) {
    let name = e.name; const n = seen.get(name.toLowerCase()) || 0; seen.set(name.toLowerCase(), n + 1);
    if (n) name = `${stemOf(name)} (${n}).${extOf(name)}`;
    const nb = enc.encode(name); const size = e.size;
    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true); local.setUint16(4, 20, true); local.setUint16(6, 0x0800, true); local.setUint16(8, 0, true);
    local.setUint16(10, time, true); local.setUint16(12, date, true); local.setUint32(14, e.crc, true); local.setUint32(18, size, true); local.setUint32(22, size, true);
    local.setUint16(26, nb.length, true); local.setUint16(28, 0, true);
    parts.push(local.buffer, nb, e.blob);
    const c = new DataView(new ArrayBuffer(46));
    c.setUint32(0, 0x02014b50, true); c.setUint16(4, 20, true); c.setUint16(6, 20, true); c.setUint16(8, 0x0800, true); c.setUint16(10, 0, true);
    c.setUint16(12, time, true); c.setUint16(14, date, true); c.setUint32(16, e.crc, true); c.setUint32(20, size, true); c.setUint32(24, size, true);
    c.setUint16(28, nb.length, true); c.setUint32(42, offset, true);
    central.push(c.buffer, nb);
    offset += 30 + nb.length + size;
  }
  const cdSize = central.reduce((s, p) => s + p.byteLength, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true); end.setUint16(8, entries.length, true); end.setUint16(10, entries.length, true); end.setUint32(12, cdSize, true); end.setUint32(16, offset, true);
  return new Blob([...parts, ...central, end.buffer], { type: 'application/zip' });
}

function download(blob, name) {
  const url = URL.createObjectURL(blob); const a = Object.assign(document.createElement('a'), { href: url, download: name });
  document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 10000);
}

const ZIP_LIMIT = 3.5 * 1024 ** 3; // plain ZIP (no ZIP64) stays below 4 GB
let zipBytes = 0, zipPart = 0;
function flushZip(final) {
  if (!zipEntries.length) return 0;
  const n = zipEntries.length;
  const stamp = new Date().toISOString().slice(0, 16).replace(/[-:T]/g, '');
  download(buildZip(zipEntries), `metadata-${stamp}${zipPart || !final ? `-${++zipPart}` : ''}.zip`);
  zipEntries = []; zipBytes = 0; if (final) zipPart = 0;
  return n;
}

async function embedOne(it) {
  const meta = JSON.stringify({ title: it.title, description: it.description || '', keywords: it.keywords || [] });
  const entry = registry[it.uid];
  if (entry) {
    if (!EMBEDDABLE.includes(extOf(entry.path))) return { status: 'skipped', message: 'Format ini tidak bisa diberi metadata; pakai CSV.' };
    await folderHandle(true);
    const fh = await fileAt(entry.path);
    const before = await fh.getFile();
    const out = await call(async () => core.embed_metadata(await bytesOf(before), meta));
    const now = await fh.getFile();
    if (now.size !== before.size || now.lastModified !== before.lastModified) return { status: 'error', message: 'File berubah saat sedang diproses; coba lagi.' };
    // createWritable writes to a swap file and replaces the original only on close().
    const w = await fh.createWritable({ keepExistingData: false });
    try { await w.write(out); await w.close(); } catch (e) { try { await w.abort(); } catch { /* ignore */ } throw e; }
    return { status: 'written', message: '' };
  }
  const file = sessionFiles.get(it.uid);
  if (!file) return { status: 'error', message: 'File asli tidak tersedia (halaman sudah dimuat ulang). Seret ulang filenya, atau pakai tab Folder.' };
  if (!EMBEDDABLE.includes(extOf(file.name))) return { status: 'skipped', message: 'Format ini tidak bisa diberi metadata; pakai CSV.' };
  const out = await call(async () => core.embed_metadata(await bytesOf(file), meta));
  if (zipBytes + out.length > ZIP_LIMIT) flushZip(false);
  zipEntries.push({ name: file.name, blob: new Blob([out], { type: file.type || 'application/octet-stream' }), size: out.length, crc: crc32(out) });
  zipBytes += out.length;
  return { status: 'written', message: '' };
}

async function embed({ items }) {
  if (!Array.isArray(items) || items.length > 100) throw new ApiError(400, 'Maksimal 100 file per permintaan.');
  const results = [];
  for (const it of items) {
    try { results.push({ uid: it.uid, ...(await embedOne(it)) }); }
    catch (e) { results.push({ uid: it.uid, status: 'error', message: e.name === 'NotAllowedError' ? 'Izin menulis ke folder ditolak. Pindai ulang folder lalu pilih Izinkan.' : coreError(e).message }); }
  }
  return { results };
}

// ------------------------------------------------------------------ router

async function route(method, url, body) {
  const p = url.pathname.replace(/^\/api\//, '');
  const m = p.match(/^assets\/([A-Za-z0-9_-]{4,64})\/(thumb|raw|preview|source|video)$/);
  if (m) {
    const [, uid, what] = m;
    if (what === 'thumb') { const t = await idbGet('thumbs', uid); if (!t) throw new ApiError(404, 'Pratinjau belum ada.'); return new Response(t, { headers: { 'Content-Type': 'image/jpeg' } }); }
    if (what === 'raw') return new Response(await rawFile(uid));
    if (what === 'preview') return json(await storePrepared(uid, await call(async () => core.prepare(await bytesOf(body))), 'image'));
    if (what === 'source') {
      if (body.size > 200 * 1024 * 1024) throw new ApiError(413, 'File terlalu besar untuk dibuat pratinjau di browser (maks. 200 MB).');
      const pr = await call(async () => core.prepare(await bytesOf(body)));
      return json(await storePrepared(uid, pr, pr.source));
    }
    throw new ApiError(422, 'Versi web membaca video langsung di browser, bukan lewat endpoint ini.');
  }
  const data = () => (body ? body.text().then((t) => (t ? JSON.parse(t) : {})) : Promise.resolve({}));
  switch (`${method} ${p}`) {
    case 'GET health': return json({ ok: true, version: core.version(), folder_picker: canPickFolder(), web: true });
    case 'GET update': {
      const out = { current: core.version(), result: '', newer: false, web: true };
      try {
        const r = await (await fetch('update.json', { cache: 'no-store' })).json();
        const [a, b] = [r.web, out.current].map((v) => v.split('.').map(Number));
        const k = a.findIndex((n, i) => n !== b[i]);
        out.newer = k >= 0 && a[k] > b[k]; out.release = { version: r.web, notes: r.notes || [] };
      } catch { out.error = 'Tidak bisa mengecek pembaruan. Periksa koneksi internet.'; }
      return json(out);
    }
    case 'POST update': // refresh the browser's cached copies, then the page reloads itself
      await Promise.all(['./', 'app.js', 'sales.js', 'timer.js', 'style.css', 'web-backend.js', 'pkg/sms_web.js', 'pkg/sms_web_bg.wasm', 'video/worker.js'].map((f) => fetch(f, { cache: 'reload' })));
      return json({ ok: true });
    case 'GET categories': return json({ categories: catalog.categories });
    case 'GET platforms': return json({ platforms: catalog.platforms });
    case 'GET settings': return json(JSON.parse(core.settings_view(configText)));
    case 'POST settings': { const next = await call(async () => core.settings_apply(configText, JSON.stringify(await data()))); await saveConfig(next); return json(JSON.parse(core.settings_view(next))); }
    case 'POST settings/test': return json(JSON.parse(await call(() => core.test_connection(configText))));
    case 'GET models': return json(JSON.parse(await call(() => core.list_models(configText, url.searchParams.get('provider') || undefined))));
    case 'GET workspace': return json((await idbGet('kv', 'workspace')) || {});
    case 'PUT workspace': {
      const doc = await data();
      if (!doc || !Array.isArray(doc.items)) throw new ApiError(400, 'Dokumen workspace tidak valid.');
      await idbPut('kv', 'workspace', doc); return json({ ok: true });
    }
    case 'POST folder/pick': {
      if (!canPickFolder()) throw new ApiError(501, 'Browser ini tidak bisa membuka folder. Pakai Chrome atau Edge di komputer, atau seret file lewat tab File.');
      try { folder = await window.showDirectoryPicker({ id: 'sms-assets', mode: 'readwrite' }); }
      catch (e) { if (e.name === 'AbortError') return json({ path: null }); throw e; }
      await idbPut('kv', 'folder', folder);
      return json({ path: folder.name });
    }
    case 'POST folder/scan': return json(await scanFolder(await data()));
    case 'POST assets/ensure': return json(await ensure(await data()));
    case 'POST analyze': {
      const req = await data();
      const rec = req.asset_uid ? await idbGet('previews', req.asset_uid) : null;
      const bytes = rec ? await bytesOf(rec.preview) : undefined;
      return json(JSON.parse(await call(() => core.analyze(configText, JSON.stringify(req), bytes))));
    }
    case 'POST batch/submit': {
      const req = await data();
      const job = new core.BatchJob(configText);
      for (const item of req.items) {
        const rec = await idbGet('previews', item.uid);
        const bytes = rec ? await bytesOf(rec.preview) : undefined;
        if (!(await call(async () => job.add(JSON.stringify(item), bytes)))) break;
      }
      return json(JSON.parse(await call(() => job.send())));
    }
    case 'POST batch/check': return json(JSON.parse(await call(async () => core.batch_check(configText, JSON.stringify(await data())))));
    case 'POST batch/cancel': return json(JSON.parse(await call(async () => core.batch_cancel(configText, JSON.stringify(await data())))));
    case 'POST quality': return json(JSON.parse(await call(async () => core.quality_check(JSON.stringify(await data())))));
    case 'POST export': {
      const f = JSON.parse(await call(async () => core.export_csv(JSON.stringify(await data()))));
      return new Response(f.body, { headers: { 'Content-Type': 'text/csv; charset=utf-8', 'Content-Disposition': `attachment; filename="${f.filename}"` } });
    }
    case 'POST embed': return json(await embed(await data()));
    default: throw new ApiError(404, `Tidak ada endpoint ${method} /api/${p}`);
  }
}

const realFetch = window.fetch.bind(window);
window.fetch = async (input, init = {}) => {
  const url = new URL(typeof input === 'string' ? input : input.url, location.href);
  if (url.origin !== location.origin || !url.pathname.startsWith('/api/')) return realFetch(input, init);
  const method = (init.method || (typeof input === 'string' ? 'GET' : input.method) || 'GET').toUpperCase();
  const body = init.body === undefined || init.body === null ? null : init.body instanceof Blob ? init.body : new Blob([init.body]);
  try { return await route(method, url, body); }
  catch (e) { const err = coreError(e); if (err.status >= 500) console.error(e); return json({ error: err.message, quota: err.quota, retry_after_ms: err.retry_after_ms }, err.status || 500); }
};

// ------------------------------------------------------------------ boot

async function gcPreviews() {
  const doc = await idbGet('kv', 'workspace');
  if (!doc || !Array.isArray(doc.items)) return;
  const keep = new Set(doc.items.map((i) => i.uid));
  for (const store of ['previews', 'thumbs']) for (const k of await idbKeys(store)) if (!keep.has(k)) await idbDel(store, k);
  for (const k of Object.keys(registry)) if (!keep.has(k)) delete registry[k];
}

async function loadThumbs() {
  const all = await tx('thumbs', 'readonly', (s) => new Promise((resolve) => {
    const out = []; const c = s.openCursor();
    c.onsuccess = () => { const cur = c.result; if (!cur) return resolve(out); out.push([cur.key, cur.value]); cur.continue(); };
  }));
  for (const [uid, blob] of all) setThumb(uid, blob);
}

/** Small UI differences of the web version (folder picked, not typed; data controls). */
function adaptUi(health) {
  const fp = document.querySelector('#folderPath');
  fp.readOnly = true; fp.placeholder = health.folder_picker ? 'Klik "Pilih…" untuk memilih folder' : 'Tidak didukung di browser ini';
  if (folder) fp.value = folder.name;
  if (!health.folder_picker) {
    document.querySelector('#scanBtn').disabled = true;
    const hint = document.querySelector('#modeFolder .hint');
    if (hint) hint.textContent = 'Mode Folder (baca & tulis langsung ke file di komputer) butuh Chrome atau Edge versi desktop. Di browser ini, seret file lewat tab File: hasil "✎ Tulis ke file" diunduh sebagai ZIP.';
  }
  // index.html is shared with the desktop app, where keys and results live in local files.
  const keyInfo = document.querySelector('#setTitle + .panel-sub');
  if (keyInfo) keyInfo.textContent = 'API key disimpan hanya di browser ini dan dikirim langsung ke penyedia AI yang Anda pilih. Jangan simpan key di komputer umum.';
  const emptyInfo = document.querySelector('#emptyState > p');
  if (emptyInfo) emptyInfo.lastChild.textContent = '. Semua hasil tersimpan otomatis di browser ini.';
  const foot = document.querySelector('.footer > div');
  if (foot) {
    const check = foot.querySelector('#updateCheck'); // app.js listens on it
    foot.replaceChildren(
      document.createTextNode(`Stock Metadata Studio Web v${core.version()} · berjalan di browser Anda (WebAssembly), tanpa server. `), check, document.createElement('br'),
      document.createTextNode('API key, workspace dan pratinjau disimpan hanya di browser ini; AI dipanggil langsung dari browser ke penyedia pilihan Anda. Jangan simpan key di komputer umum. '),
      Object.assign(document.createElement('button'), { className: 'linkbtn', type: 'button', textContent: 'Hapus semua data di browser ini', onclick: clearAll }),
    );
  }
}

async function clearAll() {
  if (!confirm('Hapus semua data aplikasi di browser ini?\n\nAPI key, antrean aset, metadata, preset dan pratinjau akan dihapus. File di komputer Anda tidak disentuh.')) return;
  (await db()).close(); dbPromise = null;
  await new Promise((r) => { const q = indexedDB.deleteDatabase(DB_NAME); q.onsuccess = q.onerror = q.onblocked = () => r(); });
  location.reload();
}

async function boot() {
  await init();
  catalog = JSON.parse(core.catalog());
  configText = core.config_normalize((await idbGet('kv', 'config')) || '{}');
  registry = (await idbGet('kv', 'registry')) || {};
  folder = (await idbGet('kv', 'folder')) || null;
  await gcPreviews().catch((e) => console.warn('GC pratinjau', e));
  await loadThumbs();
  if (navigator.storage?.persist) navigator.storage.persist().catch(() => {});
  window.SMS_WEB = {
    thumbUrl: (uid) => thumbUrls.get(uid) || null,
    /** Object URL of the full preview (≤1024 px); the caller revokes it. */
    previewUrl: async (uid) => { const rec = await idbGet('previews', uid); return rec ? URL.createObjectURL(rec.preview) : null; },
    rawFile,
    videoFrame,
    keepFile: (uid, file) => sessionFiles.set(uid, file),
    hasFile: (uid) => sessionFiles.has(uid) || !!registry[uid],
    finishEmbed: async () => flushZip(true),
    adaptUi,
  };
  const s = document.createElement('script'); s.src = 'app.js'; document.body.append(s);
}

boot().catch((e) => {
  console.error(e);
  const n = document.querySelector('#notice');
  if (n) { n.textContent = `Aplikasi tidak bisa dimuat di browser ini: ${e.message || e}. Pakai versi terbaru Chrome, Edge, Firefox atau Safari.`; n.className = 'notice show error'; }
});
