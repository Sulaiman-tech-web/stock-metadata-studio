// One representative frame from a video, for codecs the browser cannot play (HEVC/H.265,
// ProRes, DNxHD, ...). Thin layer over libavformat/libavcodec/libswscale, compiled to
// WebAssembly by build.sh and driven by worker.js.
//
// The file is never loaded whole: reads go through Module.readAt(ptr, size, position), which
// returns the byte count (0 = end of file, < 0 = error).
#include <emscripten.h>
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/display.h>
#include <libavutil/imgutils.h>
#include <libavutil/pixdesc.h>
#include <libswscale/swscale.h>
#include <math.h>
#include <string.h>

#define IO_BUF (256 * 1024)
#define BLANK_DETAIL 0.15 // below this: black leader, fade-in, empty background (same as web/app.js)

EM_JS(int, js_read_at, (uint8_t *ptr, int size, double pos), { return Module.readAt(ptr, size, pos); });

static double file_size, file_pos;
static uint8_t *best, *work;
static int out_w, out_h, rotation;
static double best_score, best_time;
static char codec_name[64], error_text[160];

static int io_read(void *opaque, uint8_t *buf, int size) {
  int n = js_read_at(buf, size, file_pos);
  if (n < 0) return AVERROR(EIO);
  if (n == 0) return AVERROR_EOF;
  file_pos += n;
  return n;
}

static int64_t io_seek(void *opaque, int64_t offset, int whence) {
  if (whence & AVSEEK_SIZE) return (int64_t)file_size;
  double base = 0;
  switch (whence & ~AVSEEK_FORCE) {
    case SEEK_CUR: base = file_pos; break;
    case SEEK_END: base = file_size; break;
  }
  double to = base + (double)offset;
  if (to < 0) return AVERROR(EINVAL);
  file_pos = to;
  return (int64_t)to;
}

static int fail(const char *what, int err) {
  char detail[AV_ERROR_MAX_STRING_SIZE] = "";
  if (err) av_strerror(err, detail, sizeof detail);
  snprintf(error_text, sizeof error_text, "%s%s%s", what, err ? ": " : "", detail);
  return -1;
}

// Transparent clips (ProRes 4444, Animation) are flattened: dark backdrop for light artwork, white
// for the rest, so white text on alpha does not vanish.
static void flatten(uint8_t *px, int n) {
  double sum = 0, weight = 0;
  int transparent = 0;
  for (int i = 0; i < n; i++) {
    const uint8_t *p = px + i * 4;
    if (p[3] < 250) transparent = 1;
    sum += (0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]) * p[3];
    weight += p[3];
  }
  if (!transparent) return;
  int bg = weight > 0 && sum / weight > 150 ? 40 : 255;
  for (int i = 0; i < n; i++) {
    uint8_t *p = px + i * 4;
    for (int c = 0; c < 3; c++) p[c] = (p[c] * p[3] + bg * (255 - p[3]) + 127) / 255;
    p[3] = 255;
  }
}

static double luma(const uint8_t *p) { return 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]; }

// How much there is to see: mean edge strength on a ~160 px grid. Animations often open on an empty
// background and build up, so the most detailed frame is the most complete one.
static double detail(const uint8_t *px, int w, int h) {
  int step = FFMAX(1, FFMAX(w, h) / 160), n = 0;
  double sum = 0;
  for (int y = step; y < h; y += step)
    for (int x = step; x < w; x += step, n++) {
      double v = luma(px + (y * w + x) * 4);
      sum += fmax(0, fabs(v - luma(px + (y * w + x - step) * 4)) - 12);
      sum += fmax(0, fabs(v - luma(px + ((y - step) * w + x) * 4)) - 12);
    }
  return n ? sum / n : 0;
}

// Scale to RGBA (long side <= max_px, square pixels) and keep the frame if it beats the best one.
static int consider(const AVFrame *f, AVRational sar, int max_px, double time) {
  if (!out_w) {
    double w = f->width, h = f->height;
    if (sar.num > 0 && sar.den > 0) w = w * sar.num / sar.den;
    double k = fmin(1.0, max_px / fmax(w, h));
    out_w = FFMAX(1, (int)lrint(w * k));
    out_h = FFMAX(1, (int)lrint(h * k));
    best = av_malloc((size_t)out_w * out_h * 4);
    work = av_malloc((size_t)out_w * out_h * 4);
    if (!best || !work) return AVERROR(ENOMEM);
  }
  struct SwsContext *sws = sws_getContext(f->width, f->height, f->format, out_w, out_h, AV_PIX_FMT_RGBA, SWS_AREA, NULL, NULL, NULL);
  if (!sws) return AVERROR(EINVAL);
  int space = f->colorspace;
  if (space == AVCOL_SPC_UNSPECIFIED) space = f->height >= 720 ? AVCOL_SPC_BT709 : AVCOL_SPC_SMPTE170M;
  const AVPixFmtDescriptor *d = av_pix_fmt_desc_get(f->format);
  int full = f->color_range == AVCOL_RANGE_JPEG || (d && (d->flags & AV_PIX_FMT_FLAG_RGB));
  sws_setColorspaceDetails(sws, sws_getCoefficients(space), full, sws_getCoefficients(SWS_CS_DEFAULT), 1, 0, 1 << 16, 1 << 16);
  uint8_t *dst[4] = {work};
  int stride[4] = {out_w * 4};
  int rows = sws_scale(sws, (const uint8_t *const *)f->data, f->linesize, 0, f->height, dst, stride);
  sws_freeContext(sws);
  if (rows <= 0) return AVERROR(EINVAL);
  flatten(work, out_w * out_h);
  double score = detail(work, out_w, out_h);
  if (score > best_score) {
    uint8_t *t = best;
    best = work;
    work = t;
    best_score = score;
    best_time = time;
  }
  return 0;
}

// Decode the keyframe at or before `t` alone (one packet, then drain): cheap even for 4K long-GOP.
static int keyframe_at(AVFormatContext *fmt, AVCodecContext *dec, AVStream *st, AVPacket *pkt, AVFrame *frm, double t, int max_px) {
  int64_t ts = (int64_t)(t / av_q2d(st->time_base)) + (st->start_time != AV_NOPTS_VALUE ? st->start_time : 0);
  int err = av_seek_frame(fmt, st->index, ts, AVSEEK_FLAG_BACKWARD);
  if (err < 0 && t > 0) return err;
  avcodec_flush_buffers(dec);
  for (int tries = 0; tries < 2000 && (err = av_read_frame(fmt, pkt)) >= 0; tries++) {
    if (pkt->stream_index != st->index || !(pkt->flags & AV_PKT_FLAG_KEY)) {
      av_packet_unref(pkt);
      continue;
    }
    double time = pkt->pts != AV_NOPTS_VALUE ? pkt->pts * av_q2d(st->time_base) : 0;
    err = avcodec_send_packet(dec, pkt);
    av_packet_unref(pkt);
    if (err >= 0) err = avcodec_send_packet(dec, NULL);
    if (err >= 0) err = avcodec_receive_frame(dec, frm);
    if (err >= 0) {
      err = consider(frm, av_guess_sample_aspect_ratio(fmt, st, frm), max_px, time);
      av_frame_unref(frm);
    }
    avcodec_flush_buffers(dec);
    return err;
  }
  return err < 0 ? err : AVERROR_INVALIDDATA;
}

// Play from the start, looking at ~3 frames per second, until `until` seconds or the time budget.
static void play_forward(AVFormatContext *fmt, AVCodecContext *dec, AVStream *st, AVPacket *pkt, AVFrame *frm, double until, double budget_ms, int max_px) {
  double stop = emscripten_get_now() + budget_ms, next = 0;
  double start = st->start_time != AV_NOPTS_VALUE ? st->start_time * av_q2d(st->time_base) : 0;
  av_seek_frame(fmt, st->index, st->start_time != AV_NOPTS_VALUE ? st->start_time : 0, AVSEEK_FLAG_BACKWARD);
  avcodec_flush_buffers(dec);
  dec->skip_loop_filter = AVDISCARD_ALL;
  dec->skip_frame = AVDISCARD_NONREF;
  int done = 0;
  // Nothing but background so far: worth waiting longer for the artwork to appear.
  while (!done && emscripten_get_now() < (best_score < BLANK_DETAIL ? stop + 2 * budget_ms : stop)) {
    int err = av_read_frame(fmt, pkt);
    if (err >= 0 && pkt->stream_index != st->index) {
      av_packet_unref(pkt);
      continue;
    }
    if (avcodec_send_packet(dec, err >= 0 ? pkt : NULL) < 0 && err < 0) done = 1;
    av_packet_unref(pkt);
    if (err < 0) done = 1;
    while (avcodec_receive_frame(dec, frm) >= 0) {
      double t = frm->best_effort_timestamp != AV_NOPTS_VALUE ? frm->best_effort_timestamp * av_q2d(st->time_base) - start : next;
      if (t >= next) {
        consider(frm, av_guess_sample_aspect_ratio(fmt, st, frm), max_px, t);
        next = t + 0.3;
      }
      av_frame_unref(frm);
      if (t >= until) done = 1;
    }
  }
}

// 0 = a frame is ready (see the getters); otherwise error() says why.
EMSCRIPTEN_KEEPALIVE int extract(double size, int max_px, double budget_ms) {
  AVFormatContext *fmt = NULL;
  AVIOContext *io = NULL;
  AVCodecContext *dec = NULL;
  AVPacket *pkt = av_packet_alloc();
  AVFrame *frm = av_frame_alloc();
  int ret = -1, err;

  av_log_set_level(AV_LOG_QUIET);
  av_freep(&best);
  av_freep(&work);
  file_size = size;
  file_pos = 0;
  out_w = out_h = rotation = 0;
  best_score = -1;
  best_time = 0;
  codec_name[0] = error_text[0] = 0;

  uint8_t *buf = av_malloc(IO_BUF);
  fmt = avformat_alloc_context();
  if (!pkt || !frm || !buf || !fmt || !(io = avio_alloc_context(buf, IO_BUF, 0, NULL, io_read, NULL, io_seek))) {
    if (!io) av_free(buf);
    fail("Memori tidak cukup", 0);
    goto end;
  }
  fmt->pb = io;
  if ((err = avformat_open_input(&fmt, NULL, NULL, NULL)) < 0) { fail("File video rusak atau tidak lengkap", err); goto end; }
  if ((err = avformat_find_stream_info(fmt, NULL)) < 0) { fail("Info video tidak terbaca", err); goto end; }

  int index = av_find_best_stream(fmt, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
  if (index < 0) { fail("Tidak ada trek video di file ini", 0); goto end; }
  AVStream *st = fmt->streams[index];
  snprintf(codec_name, sizeof codec_name, "%s", avcodec_get_name(st->codecpar->codec_id));
  const AVCodec *codec = avcodec_find_decoder(st->codecpar->codec_id);
  if (!codec) {
    char tag[AV_FOURCC_MAX_STRING_SIZE];
    snprintf(error_text, sizeof error_text, "Codec %s (%s) belum didukung", codec_name, av_fourcc_make_string(tag, st->codecpar->codec_tag));
    goto end;
  }
  const AVPacketSideData *sd = av_packet_side_data_get(st->codecpar->coded_side_data, st->codecpar->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
  if (sd && sd->size >= 9 * sizeof(int32_t)) {
    double a = av_display_rotation_get((const int32_t *)sd->data); // counter-clockwise
    if (!isnan(a)) rotation = (((int)lrint(-a / 90) % 4) + 4) % 4 * 90;
  }
  if (!(dec = avcodec_alloc_context3(codec)) || (err = avcodec_parameters_to_context(dec, st->codecpar)) < 0) { fail("Decoder gagal disiapkan", 0); goto end; }
  dec->thread_count = 1;
  if ((err = avcodec_open2(dec, codec, NULL)) < 0) { fail("Decoder gagal dibuka", err); goto end; }

  double dur = fmt->duration > 0 ? fmt->duration / (double)AV_TIME_BASE : 0;
  double at[5] = {fmin(1.5, dur * 0.3), dur * 0.5, dur * 0.7, dur * 0.85, dur * 0.95};
  double begun = emscripten_get_now();
  int last_err = 0, seen = 0;
  for (int i = 0; i < 5; i++) {
    if (i && (dur <= 0 || emscripten_get_now() - begun > budget_ms)) break;
    err = keyframe_at(fmt, dec, st, pkt, frm, at[i], max_px);
    if (err < 0) last_err = err; else seen++;
  }
  // Long-GOP clips often have a single keyframe at 0 s: a fade-in or a still empty scene.
  if (!seen || best_score < BLANK_DETAIL || (best_time < 0.5 && dur > 1))
    play_forward(fmt, dec, st, pkt, frm, dur > 0 ? dur * 0.95 : 1e9, budget_ms, max_px);

  if (best_score < 0) { fail("Frame video tidak bisa dibaca", last_err); goto end; }
  ret = 0;

end:
  avcodec_free_context(&dec);
  avformat_close_input(&fmt);
  if (io) av_freep(&io->buffer);
  avio_context_free(&io);
  av_frame_free(&frm);
  av_packet_free(&pkt);
  return ret;
}

EMSCRIPTEN_KEEPALIVE const uint8_t *pixels(void) { return best; }
EMSCRIPTEN_KEEPALIVE int width(void) { return out_w; }
EMSCRIPTEN_KEEPALIVE int height(void) { return out_h; }
EMSCRIPTEN_KEEPALIVE int rotate(void) { return rotation; }
EMSCRIPTEN_KEEPALIVE double frame_time(void) { return best_time; }
EMSCRIPTEN_KEEPALIVE const char *codec(void) { return codec_name; }
EMSCRIPTEN_KEEPALIVE const char *error(void) { return error_text; }
