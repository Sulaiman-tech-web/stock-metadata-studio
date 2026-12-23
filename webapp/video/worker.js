// Web Worker around decoder.wasm. In: { id, file, maxPx }. Out: { id, width, height, rotation,
// codec, time, pixels } or { id, error, codec }. One request at a time (see web-backend.js).
import createDecoder from './pkg/decoder.js';

const BUDGET_MS = 8000; // time limit for the "play forward" search in long-GOP clips
const reader = new FileReaderSync();
let file = null;
let readError = null;
let decoder = null;

/** Synchronous partial read straight into WebAssembly memory: the file never sits in RAM whole. */
function readAt(ptr, size, pos) {
  try {
    const part = new Uint8Array(reader.readAsArrayBuffer(file.slice(pos, pos + size)));
    decoder.HEAPU8.set(part, ptr);
    return part.length;
  } catch (e) {
    readError = e;
    return -1;
  }
}

self.onmessage = async ({ data }) => {
  const { id, maxPx } = data;
  try {
    decoder ??= await createDecoder({ readAt });
    file = data.file;
    readError = null;
    const failed = decoder._extract(file.size, maxPx, BUDGET_MS);
    const codec = decoder.UTF8ToString(decoder._codec());
    if (failed) {
      const error = readError ? `File tidak bisa dibaca: ${readError.message}` : decoder.UTF8ToString(decoder._error());
      self.postMessage({ id, codec, error });
      return;
    }
    const width = decoder._width(), height = decoder._height(), at = decoder._pixels();
    const pixels = decoder.HEAPU8.slice(at, at + width * height * 4);
    self.postMessage({ id, width, height, codec, rotation: decoder._rotate(), time: decoder._frame_time(), pixels }, [pixels.buffer]);
  } catch (e) {
    // A trap leaves the instance unusable: `fatal` makes the page start a new worker.
    self.postMessage({ id, fatal: true, error: `Decoder video berhenti: ${e.message || e}` });
  } finally {
    file = null;
  }
};
