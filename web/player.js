import { Player, AudioSession, rankSubtitleTracks } from './liberika/index.js';
import { hostFont } from './font.js';

const nameTrack = (track) => ({
  id: track.id,
  name: [track.name || track.language, track.codec?.toUpperCase()].filter(Boolean).join(' · ') || `Track ${track.id}`,
  external: false,
  language: track.language || '',
});
const MAX_TEXT = 64 * 1024 * 1024;
const MAX_FONT_BYTES = 32 * 1024 * 1024;
const WEB_UPSCALER_MODES = [
  'off',
  'fsr1',
  'artcnn_c4f16',
  'artcnn_c4f16_ds',
  'artcnn_c4f16_dn',
  'artcnn_c4f32',
  'artcnn_c4f32_ds',
  'artcnn_c4f32_dn',
  'anime4k_s',
  'anime4k_m',
  'anime4k_l',
  'anime4k_vl',
  'anime4k_ul',
  'anime4k_denoise_s',
  'anime4k_denoise_m',
  'anime4k_denoise_l',
  'anime4k_denoise_vl',
  'anime4k_denoise_ul',
  'custom',
];

function decodeBase64(b64) {
  const binary = atob(b64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function bytesEqual(a, b) {
  if (!a || !b || a.byteLength !== b.byteLength) return false;
  for (let i = 0; i < a.byteLength; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function formatContainer(container) {
  if (!container) return '';
  const parts = [];
  if (container.format) {
    const first = String(container.format).split(',')[0].trim();
    if (first) parts.push(first.toUpperCase());
  }
  if (Number.isFinite(container.bitRate) && container.bitRate > 0) {
    if (container.bitRate >= 1_000_000) {
      parts.push(`${(container.bitRate / 1_000_000).toFixed(2)} Mbps`);
    } else {
      parts.push(`${Math.round(container.bitRate / 1000)} kbps`);
    }
  }
  return parts.join(' · ');
}

function formatRendererLabel(renderer) {
  if (renderer === 'webgpu') return 'WebGPU';
  if (renderer === 'webgl2') return 'WebGL2';
  return renderer ? String(renderer) : '';
}

function formatDiagnosticsSummary(info, stats, upscaler) {
  if (!info) return '';
  const parts = ['WebCodecs'];
  const renderer = formatRendererLabel(stats?.renderer || info.renderer);
  if (renderer) parts.push(renderer);
  if (stats && (Number.isFinite(stats.decodedVideo) || Number.isFinite(stats.rendered))) {
    const decoded = stats.decodedVideo ?? 0;
    const rendered = stats.rendered ?? 0;
    const dropped = stats.droppedVideo ?? 0;
    parts.push(`解码 ${decoded} / 渲染 ${rendered} / 丢帧 ${dropped}`);
  }
  if (upscaler && upscaler.requestedMode && upscaler.requestedMode !== 'off') {
    const backend = upscaler.activeBackend === 'compute'
      ? (upscaler.halfFloat ? 'FP16' : 'FP32')
      : upscaler.activeBackend;
    parts.push(`超分 ${upscaler.requestedMode} (${backend})`);
  }
  return parts.join(' · ');
}

/** One persistent surface per Bern player. View/menu changes move this same
 * canvas, so they neither restart playback nor discard the text atlases. */
/** A page of the native host has no font of its own: it draws missing text
 * with the host's, read once. Without one, subtitles keep only their own fonts. */
let hostFontRead;
const pageFont = () => hostFontRead ??= fetch('/api/erika/fallback-font')
  .then(async response => response.ok
    ? { data: await response.arrayBuffer(), index: 0 }
    : undefined)
  .catch(() => undefined);

export class BrowserPlayer {
  constructor(id, report, files, audioSession) {
    this.audioSession = audioSession;
    this.id = id;
    this.reportToHub = report;
    this.files = files;
    this.version = 0n;
    this.epoch = 0;
    this.queue = Promise.resolve();
    this.source = null;
    this.instance = null;
    this.info = null;
    this.error = null;
    this.ended = false;
    this.volume = 0.7;
    this.muted = false;
    this.rate = 1;
    this.hardware = true;
    this.forceSoftwareDecode = false;
    this.rendererPreference = 'auto';
    this.debugHud = false;
    this.hudElement = null;
    this.startAt = 0;
    this.danmaku = {};
    this.danmakuTracks = [];
    this.nextDanmakuTrackId = 1;
    this.subtitles = {};
    this.external = new Map();
    this.nextExternalSubtitleId = 1000000;
    this.customFonts = new Map();
    this.upscaler = { mode: 'off', customId: null, customName: null, customData: null };
    this.loadedCustomModelKey = null;
    this.upscalerStatus = null;
    this.probedWebGpu = null;
    this.results = [];
    this.operations = [];
    this.video = document.createElement('div');
    this.video.className = 'bern-video-element';
    this.video.setAttribute('aria-hidden', 'true');
    this.canvas = document.createElement('canvas');
    this.canvas.style.cssText = 'width:100%;height:100%;display:block';
    this.video.append(this.canvas);
    this.lastReport = 0;
    this.probeWebGpu();
  }
  probeWebGpu() {
    if (typeof navigator === 'undefined' || typeof navigator.gpu?.requestAdapter !== 'function') {
      this.probedWebGpu = false;
      return;
    }
    navigator.gpu.requestAdapter()
      .then(adapter => {
        this.probedWebGpu = Boolean(adapter);
        if (!this.upscalerStatus) this.report();
      })
      .catch(() => {
        this.probedWebGpu = false;
        if (!this.upscalerStatus) this.report();
      });
  }
  task(fn) {
    const epoch = this.epoch;
    const result = this.queue.then(async () => {
      if (epoch !== this.epoch) return;
      try { return await fn(); }
      catch (error) { if (epoch === this.epoch) throw error; }
    });
    this.queue = result.catch(() => {});
    return result;
  }
  async ensure() {
    if (this.instance) return this.instance;
    if (this.audioSession?.context.state === 'closed') this.audioSession = new AudioSession();
    const fallbackFont = hostFont ? await pageFont() : undefined;
    const p = await Player.create({
      canvas: this.canvas,
      fallbackFont,
      volume: this.volume,
      renderer: this.rendererPreference,
      audioSession: this.audioSession,
    });
    p.setMuted(this.muted);
    this.instance = p;
    this.loadedCustomModelKey = null;
    this.upscalerStatus = await p.getUpscalerStatus().catch(() => this.upscalerStatus);
    for (const event of ['play', 'pause', 'stats']) {
      p.addEventListener(event, () => {
        if (event === 'stats') this.updateDebugHud();
        this.report();
      });
    }
    p.addEventListener('timeupdate', () => {
      if (performance.now() - this.lastReport >= 250) {
        this.updateDebugHud();
        this.report();
      }
    });
    p.addEventListener('ended', () => { this.ended = true; this.report(); });
    p.addEventListener('error', event => { if (this.info) this.fail(event.detail); });
    return p;
  }
  async applyUpscalerToInstance(p, epoch) {
    const target = this.upscaler;
    const mode = target?.mode || 'off';
    try {
      if (mode === 'off') {
        this.upscalerStatus = await p.setUpscaler('off');
        if (this.loadedCustomModelKey !== null) {
          await p.clearUpscalerModel();
          this.loadedCustomModelKey = null;
        }
      } else if (mode === 'custom' && target.customData) {
        const key = `${target.customId || ''}:${target.customName || 'custom'}:${target.customData.byteLength}`;
        if (this.loadedCustomModelKey !== key) {
          await p.loadUpscalerModel(target.customName || 'custom', target.customData);
          this.loadedCustomModelKey = key;
        }
        this.upscalerStatus = await p.setUpscaler('custom');
      } else {
        if (this.loadedCustomModelKey !== null) {
          await p.clearUpscalerModel();
          this.loadedCustomModelKey = null;
        }
        this.upscalerStatus = await p.setUpscaler(mode);
      }
    } catch (error) {
      const message = String(error?.message ?? error);
      const latest = await p.getUpscalerStatus().catch(() => null);
      if (latest) {
        this.upscalerStatus = {
          ...latest,
          requestedMode: latest.requestedMode && latest.requestedMode !== 'off' ? latest.requestedMode : mode,
          lastError: latest.lastError || message,
        };
      } else if (this.upscalerStatus) {
        this.upscalerStatus = { ...this.upscalerStatus, requestedMode: mode, lastError: message };
      }
      if (epoch === this.epoch) {
        this.operations.push({ source: this.source, op: 'setting', error: message });
      }
    }
    if (epoch === this.epoch) {
      this.updateDebugHud();
      this.report();
    }
    return this.currentUpscalerStatus();
  }
  async setUpscaler(mode) {
    const normalized = mode == null ? 'off' : String(mode).trim() || 'off';
    this.upscaler = {
      mode: normalized,
      customId: normalized === 'custom' ? this.upscaler.customId : null,
      customName: normalized === 'custom' ? this.upscaler.customName : null,
      customData: normalized === 'custom' ? this.upscaler.customData : null,
    };
    const epoch = this.epoch;
    if (!this.instance) {
      this.report();
      return this.currentUpscalerStatus();
    }
    return this.task(() => this.applyUpscalerToInstance(this.instance, epoch));
  }
  async loadUpscalerModel(name, data) {
    const bytes = typeof data === 'string'
      ? new TextEncoder().encode(data)
      : data instanceof Uint8Array
        ? data
        : new Uint8Array(data);
    this.upscaler = {
      mode: 'custom',
      customId: name || 'custom',
      customName: name || 'custom',
      customData: bytes,
    };
    if (!this.instance) return null;
    const info = await this.task(async () => {
      const result = await this.instance.loadUpscalerModel(name || 'custom', bytes);
      this.loadedCustomModelKey = `${this.upscaler.customId}:${this.upscaler.customName}:${bytes.byteLength}`;
      this.upscalerStatus = await this.instance.getUpscalerStatus().catch(() => this.upscalerStatus);
      this.report();
      return result;
    });
    return info;
  }
  async clearUpscalerModel() {
    if (this.upscaler.mode === 'custom') {
      this.upscaler = { mode: 'off', customId: null, customName: null, customData: null };
    } else {
      this.upscaler.customId = null;
      this.upscaler.customName = null;
      this.upscaler.customData = null;
    }
    this.loadedCustomModelKey = null;
    if (!this.instance) return;
    await this.task(async () => {
      await this.instance.clearUpscalerModel();
      this.upscalerStatus = await this.instance.getUpscalerStatus().catch(() => this.upscalerStatus);
      this.report();
    });
  }
  async getUpscalerStatus() {
    if (!this.instance) return this.currentUpscalerStatus();
    const status = await this.instance.getUpscalerStatus();
    this.upscalerStatus = status;
    this.report();
    return this.currentUpscalerStatus();
  }
  currentUpscalerStatus() {
    const live = this.instance?.stats?.upscaler;
    if (this.upscalerStatus) {
      return {
        ...this.upscalerStatus,
        requestedMode: live?.mode ?? this.upscalerStatus.requestedMode ?? this.upscaler.mode ?? 'off',
        activeBackend: live?.backend ?? this.upscalerStatus.activeBackend ?? 'off',
        halfFloat: live?.halfFloat ?? this.upscalerStatus.halfFloat ?? false,
        upscaledFrames: live?.upscaledFrames ?? this.upscalerStatus.upscaledFrames ?? 0,
        fallbackCount: live?.fallbackCount ?? this.upscalerStatus.fallbackCount ?? 0,
      };
    }
    const hasGpuApi = typeof navigator !== 'undefined' && typeof navigator.gpu?.requestAdapter === 'function';
    const supported = this.probedWebGpu === true || (this.probedWebGpu === null && hasGpuApi);
    return {
      requestedMode: this.upscaler.mode || 'off',
      activeBackend: supported ? 'off' : 'unsupported',
      supported,
      halfFloat: false,
      fallbackCount: 0,
      upscaledFrames: 0,
      lastError: null,
      availableModes: supported ? WEB_UPSCALER_MODES : [],
    };
  }
  load(url, version) {
    this.version = version;
    this.epoch++;
    const epoch = this.epoch, start = this.startAt;
    this.startAt = 0;
    this.source = url;
    this.info = null;
    this.error = null;
    this.ended = false;
    this.results = [];
    this.pendingSettings?.clear();
    this.external.clear();
    this.nextExternalSubtitleId = 1000000;
    this.danmakuTracks = [];
    this.nextDanmakuTrackId = 1;
    this.subtitleSelected = null;
    this.clearStill();
    this.updateDebugHud();
    this.report();
    return this.task(async () => {
      const p = await this.ensure();
      const info = await p.open(this.files.get(url) ?? served(url), {
        hardwareDecode: this.hardware && !this.forceSoftwareDecode,
        preferredAudioLanguages: this.preferredAudioLanguages ?? [],
        preferredSubtitleLanguages: this.preferredSubtitleLanguages ?? [],
      });
      if (epoch !== this.epoch) return;
      this.info = info;
      this.subtitleSelected = info.subtitleTrack;
      if (Array.isArray(this.initialExternalSubtitles) && this.initialExternalSubtitles.length) {
        const candidates = [
          ...(info.tracks
            ?.filter(t => t.type === 'subtitle' && ['ass', 'ssa'].includes(t.codec))
            .map(t => ({ ...t, external: false, preferred: false })) ?? []),
        ];
        for (const sub of this.initialExternalSubtitles) {
          if (epoch !== this.epoch || !sub?.url) break;
          try {
            const text = await this.text(sub.url);
            if (epoch !== this.epoch) return;
            const id = this.nextExternalSubtitleId++;
            const name = sub.title || this.files.get(sub.url)?.name || decodeURIComponent(new URL(sub.url).pathname.split('/').at(-1));
            const extMatch = String(name).match(/\.([a-z0-9]+)$/i);
            const codec = extMatch ? extMatch[1].toLowerCase() : 'ass';
            const entry = {
              name,
              text,
              url: sub.url,
              language: sub.language || '',
              preferred: Boolean(sub.preferred),
              codec,
            };
            this.external.set(id, entry);
            candidates.push({
              id,
              type: 'subtitle',
              name,
              language: entry.language,
              codec,
              external: true,
              preferred: entry.preferred,
            });
          } catch (error) {
            console.warn('[erika-web] Failed to load external subtitle:', sub.url, error);
          }
        }
        const ranked = rankSubtitleTracks(candidates, this.preferredSubtitleLanguages ?? []);
        const best = ranked[0];
        if (best && epoch === this.epoch) {
          if (best.external) {
            const ext = this.external.get(best.id);
            if (ext) {
              await p.addSubtitle(ext.text);
              this.subtitleSelected = best.id;
            }
          } else if (best.id !== this.subtitleSelected) {
            await p.selectSubtitle(best.id);
            this.subtitleSelected = best.id;
          }
        }
      }
      p.setVolume(this.volume);
      p.setMuted(this.muted);
      for (const [name, data] of this.customFonts) {
        if (epoch !== this.epoch) return;
        await p.addFont(name, data).catch(error => {
          if (epoch === this.epoch) {
            this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) });
          }
        });
      }
      await p.configureDanmaku(this.danmaku);
      await p.configureSubtitles(this.subtitles);
      if (this.upscaler.mode !== 'off' || this.loadedCustomModelKey !== null) {
        await this.applyUpscalerToInstance(p, epoch);
      } else {
        this.upscalerStatus = await p.getUpscalerStatus().catch(() => this.upscalerStatus);
      }
      if (epoch !== this.epoch) return;
      if (p.rate !== this.rate) await p.setRate(this.rate);
      if (start > 0) await p.seek(Math.min(start, info.duration || start));
      this.updateDebugHud();
      this.report();
    }).catch(error => { if (epoch === this.epoch) this.fail(error); throw error; });
  }
  unload(version) {
    this.version = version;
    this.epoch++;
    this.source = null;
    this.info = null;
    this.error = null;
    this.results = [];
    this.pendingSettings?.clear();
    this.external.clear();
    this.nextExternalSubtitleId = 1000000;
    this.danmakuTracks = [];
    this.nextDanmakuTrackId = 1;
    this.subtitleSelected = null;
    this.clearStill();
    this.updateDebugHud();
    this.report();
    return this.task(() => this.instance?.close());
  }
  play() {
    return this.task(async () => {
      if (!this.info || this.error) throw new Error(this.error || 'Open media before playing');
      if (this.ended) { this.ended = false; await this.instance.seek(0); }
      await this.instance.play();
      this.report();
    });
  }
  pause() { return this.task(async () => { await this.instance?.pause(); this.report(); }); }
  seek(seconds) {
    return this.task(async () => {
      if (!this.info) return;
      this.ended = false;
      await this.instance.seek(seconds);
      this.report();
    });
  }
  setVolume(value) {
    if (!Number.isFinite(value)) return;
    this.volume = Math.max(0, Math.min(1, value));
    this.instance?.setVolume(this.volume);
    this.report();
  }
  setMuted(value) {
    this.muted = Boolean(value);
    this.instance?.setMuted(this.muted);
    this.updateDebugHud();
    this.report();
  }
  fail(error) {
    this.error = String(error?.message ?? error);
    this.instance?.pause().catch(() => {});
    this.updateDebugHud();
    this.report();
  }
  updateDebugHud() {
    if (!this.debugHud) {
      if (this.hudElement) {
        this.hudElement.remove();
        this.hudElement = null;
      }
      return;
    }
    if (!this.hudElement) {
      this.video.style.position = 'relative';
      const el = document.createElement('pre');
      el.style.cssText = 'position:absolute;top:12px;left:12px;z-index:2;margin:0;padding:8px 10px;border-radius:8px;background:rgba(12,12,16,0.72);color:#f2f4f8;font:12px/1.45 ui-monospace,SFMono-Regular,Menlo,monospace;pointer-events:none;white-space:pre;backdrop-filter:blur(8px)';
      this.video.append(el);
      this.hudElement = el;
    }
    const p = this.instance;
    const info = this.info;
    const stats = p?.stats || {};
    const upscaler = this.currentUpscalerStatus();
    const lines = [
      `Renderer: ${formatRendererLabel(stats.renderer || info?.renderer || this.rendererPreference)}`,
      `Decoder: ${info ? `${info.decoder} (${info.hardwarePreference || (this.hardware && !this.forceSoftwareDecode ? 'prefer-hardware' : 'prefer-software')})` : 'Idle'}`,
      `Frames: dec ${stats.decodedVideo ?? 0} / ren ${stats.rendered ?? 0} / drop ${stats.droppedVideo ?? 0} / q ${stats.videoQueue ?? 0}`,
      `Upscaler: ${upscaler.requestedMode} [${upscaler.activeBackend}${upscaler.activeBackend === 'compute' ? (upscaler.halfFloat ? ' FP16' : ' FP32') : ''}] (${upscaler.upscaledFrames ?? 0}f)`,
      `Audio: ${this.muted ? 'Muted' : `${Math.round(this.volume * 100)}%`} · ${this.rate.toFixed(2)}x · SubDelay ${(this.subtitles.delay ?? 0).toFixed(1)}s`,
    ];
    const container = formatContainer(info?.container);
    if (container) lines.splice(2, 0, `Container: ${container}`);
    if (upscaler.lastError) lines.push(`SR Error: ${upscaler.lastError}`);
    this.hudElement.textContent = lines.join('\n');
  }
  report() {
    if (this.passive) return;
    this.lastReport = performance.now();
    const p = this.instance;
    this.reportToHub(this.version, {
      phase: !this.source ? 'Idle' : this.error ? 'Failed' : !this.info ? 'Loading' : this.ended ? 'Ended' : p?.playing ? 'Playing' : 'Paused',
      position: this.info ? p?.currentTime || 0 : 0,
      duration: this.info?.duration || null,
      seekable: !!this.info?.duration,
      volume: this.volume,
      muted: p ? Boolean(p.muted) : this.muted,
      error: this.error,
    });
  }
  snapshot() {
    const p = this.instance, info = this.info;
    const video = info?.tracks.find(t => t.id === info.videoTrack);
    const rendererLabel = formatRendererLabel(p?.stats?.renderer || info?.renderer);
    const upscaler = this.currentUpscalerStatus();
    const container = formatContainer(info?.container);
    return {
      source: this.source,
      loaded: !!info && !this.error,
      playing: !!info && !!p?.playing,
      ended: this.ended,
      picture: !!info && !!p?.stats.hasVideo,
      position: info ? p?.currentTime || 0 : 0,
      duration: info?.duration || null,
      audioTracks: info?.tracks.filter(t => t.type === 'audio').map(nameTrack) ?? [],
      subtitleTracks: [
        ...(info?.tracks.filter(t => t.type === 'subtitle' && ['ass', 'ssa'].includes(t.codec)).map(nameTrack) ?? []),
        ...Array.from(this.external, ([id, item]) => ({
          id,
          name: item.name,
          external: true,
          language: item.language || '',
          url: item.url || '',
        })),
      ],
      audioTrack: info ? p?.info?.audioTrack : null,
      subtitleTrack: this.subtitleSelected,
      chapters: info?.chapters ?? [],
      video: video ? [video.codec.toUpperCase(), `${video.height}p`, 'WebCodecs', rendererLabel].filter(Boolean).join(' · ') : '',
      muted: p ? Boolean(p.muted) : this.muted,
      debugHud: this.debugHud,
      container,
      diagnosticsSummary: formatDiagnosticsSummary(info, p?.stats, upscaler),
      danmakuTracks: this.danmakuTracks.map(({ id, name, source, enabled, offsetSeconds, count }) => ({
        id, name, source, enabled, offsetSeconds, count,
      })),
      upscaler,
      still: this.still ?? null,
      error: this.error,
    };
  }
  async text(url) {
    const file = this.files.get(url);
    if (file) {
      if (file.size > MAX_TEXT) throw new Error('Text file exceeds 64 MiB');
      return file.text();
    }
    const response = await fetch(served(url, 'subtitle'));
    if (!response.ok) throw new Error(`Cannot read text: HTTP ${response.status}`);
    const reader = response.body.getReader(), decoder = new TextDecoder();
    let size = 0, text = '';
    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        size += value.length;
        if (size > MAX_TEXT) throw new Error('Text file exceeds 64 MiB');
        text += decoder.decode(value, { stream: true });
      }
      return text + decoder.decode();
    } finally { await reader.cancel(); }
  }
  async bytes(url, limit = MAX_FONT_BYTES) {
    const file = this.files.get(url);
    if (file) {
      if (file.size > limit) throw new Error(`File exceeds ${Math.round(limit / (1024 * 1024))} MiB`);
      return new Uint8Array(await file.arrayBuffer());
    }
    const response = await fetch(served(url, 'font'));
    if (!response.ok) throw new Error(`Cannot read file: HTTP ${response.status}`);
    const reader = response.body.getReader();
    const chunks = [];
    let size = 0;
    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        size += value.byteLength;
        if (size > limit) throw new Error(`File exceeds ${Math.round(limit / (1024 * 1024))} MiB`);
        chunks.push(value);
      }
      const out = new Uint8Array(size);
      let offset = 0;
      for (const chunk of chunks) {
        out.set(chunk, offset);
        offset += chunk.byteLength;
      }
      return out;
    } finally { await reader.cancel(); }
  }
  async rebuildDanmakuTracks(p) {
    await p.clearDanmaku();
    for (const track of this.danmakuTracks) {
      if (track.enabled) await p.addDanmaku(track.text);
    }
  }
  downloadDiagnostics(name) {
    const p = this.instance;
    const payload = {
      exportedAt: new Date().toISOString(),
      source: this.source,
      renderer: p?.renderer ?? this.rendererPreference,
      hardwareDecode: this.hardware && !this.forceSoftwareDecode,
      rate: this.rate,
      volume: this.volume,
      muted: p ? Boolean(p.muted) : this.muted,
      subtitleDelay: p ? p.getSubtitleDelay() : (this.subtitles.delay ?? 0),
      info: this.info,
      stats: p?.stats ?? null,
      upscaler: this.currentUpscalerStatus(),
      danmakuOptions: this.danmaku,
      danmakuTracks: this.danmakuTracks.map(({ id, name: trackName, source, enabled, offsetSeconds, count }) => ({
        id, name: trackName, source, enabled, offsetSeconds, count,
      })),
      error: this.error,
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name || 'erika-diagnostics.json';
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }
  setting(message) {
    const { op, value, config } = message;
    if (op === 'hardware') { this.hardware = Boolean(value); return; }
    if (op === 'engineConfig') {
      if (message.renderer === 'auto' || message.renderer === 'webgpu' || message.renderer === 'webgl2') {
        this.rendererPreference = message.renderer;
      }
      if (typeof message.forceSoftwareDecode === 'boolean') {
        this.forceSoftwareDecode = message.forceSoftwareDecode;
      }
      if (Array.isArray(message.preferredAudioLanguages)) {
        this.preferredAudioLanguages = message.preferredAudioLanguages;
      }
      if (Array.isArray(message.preferredSubtitleLanguages)) {
        this.preferredSubtitleLanguages = message.preferredSubtitleLanguages;
      }
      if (Array.isArray(message.externalSubtitles)) {
        this.initialExternalSubtitles = message.externalSubtitles;
      }
      this.updateDebugHud();
      return;
    }
    if (op === 'set_muted') { this.setMuted(value); return; }
    if (op === 'debugHud') {
      this.debugHud = Boolean(value);
      this.updateDebugHud();
      this.report();
      return;
    }
    if (op === 'exportDiagnostics') {
      try { this.downloadDiagnostics(message.name); }
      catch (error) {
        this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) });
      }
      return;
    }
    if (op === 'clearSubtitleFonts') {
      this.customFonts.clear();
      return;
    }
    if (op === 'addFont') {
      const epoch = this.epoch;
      this.task(async () => {
        const data = message.dataBase64
          ? decodeBase64(message.dataBase64)
          : message.url
            ? await this.bytes(message.url, MAX_FONT_BYTES)
            : null;
        if (!data || !data.byteLength) return;
        const name = message.name || this.files.get(message.url)?.name || 'custom-font.ttf';
        const existing = this.customFonts.get(name);
        if (bytesEqual(existing, data)) return;
        this.customFonts.set(name, data);
        if (this.info && this.instance && epoch === this.epoch) {
          await this.instance.addFont(name, data);
          this.report();
        }
      }).catch(error => {
        if (epoch === this.epoch) {
          this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) });
        }
      });
      return;
    }
    if (op === 'setUpscaler') {
      const mode = message.mode == null ? 'off' : String(message.mode).trim() || 'off';
      if (mode === 'custom' && message.dataBase64) {
        try {
          this.upscaler = {
            mode: 'custom',
            customId: message.id || message.name || 'custom',
            customName: message.name || 'custom',
            customData: decodeBase64(message.dataBase64),
          };
        } catch (error) {
          this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) });
          return;
        }
      } else {
        this.upscaler = {
          mode,
          customId: mode === 'custom' ? this.upscaler.customId : null,
          customName: mode === 'custom' ? this.upscaler.customName : null,
          customData: mode === 'custom' ? this.upscaler.customData : null,
        };
      }
      this.pendingSettings ??= new Set();
      if (!this.info || !this.instance || this.pendingSettings.has('setUpscaler')) return;
      this.pendingSettings.add('setUpscaler');
      const epoch = this.epoch;
      this.task(async () => {
        this.pendingSettings.delete('setUpscaler');
        if (!this.info || !this.instance || epoch !== this.epoch) return;
        await this.applyUpscalerToInstance(this.instance, epoch);
      }).catch(error => {
        if (epoch === this.epoch) {
          this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) });
        }
      });
      return;
    }
    if (op === 'loadUpscalerModel') {
      const epoch = this.epoch;
      this.task(async () => {
        const data = message.dataBase64 ? decodeBase64(message.dataBase64) : null;
        if (!data) return;
        await this.loadUpscalerModel(message.name || 'custom', data);
      }).catch(error => {
        if (epoch === this.epoch) {
          this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) });
        }
      });
      return;
    }
    if (op === 'clearUpscalerModel') {
      const epoch = this.epoch;
      this.clearUpscalerModel().catch(error => {
        if (epoch === this.epoch) {
          this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) });
        }
      });
      return;
    }
    if (op === 'getUpscalerStatus') {
      this.getUpscalerStatus().catch(() => {});
      return;
    }
    if (op === 'rate' && Number.isFinite(value)) {
      this.rate = Math.max(0.25, Math.min(4, value));
    }
    if (op === 'danmakuOptions' && config) Object.assign(this.danmaku, config);
    if (op === 'subtitleOptions' && config) Object.assign(this.subtitles, config);
    if (op === 'subtitleDelay' && Number.isFinite(value)) {
      this.subtitles.delay = Math.max(-600, Math.min(600, value));
    }
    if (['rate', 'danmakuOptions', 'subtitleOptions', 'subtitleDelay'].includes(op)) {
      // At most one pending update per setting type; use the latest slider value.
      this.pendingSettings ??= new Set();
      if (!this.info || this.pendingSettings.has(op)) return;
      this.pendingSettings.add(op);
      this.task(async () => {
        this.pendingSettings.delete(op);
        if (!this.info) return;
        if (op === 'rate') await this.instance.setRate(this.rate);
        else if (op === 'danmakuOptions') await this.instance.configureDanmaku(this.danmaku);
        else if (op === 'subtitleDelay') await this.instance.setSubtitleDelay(this.subtitles.delay ?? 0);
        else await this.instance.configureSubtitles(this.subtitles);
        this.updateDebugHud();
        this.report();
      }).catch(error => this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) }));
      return;
    }
    const epoch = this.epoch;
    this.task(async () => {
      if (!this.info) return;
      const p = this.instance;
      if (op === 'audio') await p.selectAudio(value);
      else if (op === 'subtitle') {
        const external = this.external.get(value);
        if (external) await p.addSubtitle(external.text);
        else await p.selectSubtitle(value);
        this.subtitleSelected = value;
      } else if (op === 'addSubtitle') {
        const text = await this.text(message.url);
        if (epoch !== this.epoch) return;
        await p.addSubtitle(text);
        let id = null;
        for (const [existingId, item] of this.external.entries()) {
          if (item.url && item.url === message.url) {
            id = existingId;
            break;
          }
        }
        if (id === null) id = this.nextExternalSubtitleId++;
        const name = this.files.get(message.url)?.name ?? decodeURIComponent(new URL(message.url).pathname.split('/').at(-1));
        this.external.set(id, { name, text, url: message.url, language: '' });
        this.subtitleSelected = id;
        this.operations.push({ source: this.source, op: 'subtitle', url: message.url });
      } else if (op === 'removeSubtitle') {
        if (!this.external.delete(message.id)) return;
        if (this.subtitleSelected === message.id) {
          await p.selectSubtitle(null);
          this.subtitleSelected = null;
        }
      } else if (op === 'addDanmaku') {
        try {
          const text = message.text ?? await this.text(message.url);
          if (epoch !== this.epoch) return;
          const count = await p.addDanmaku(text);
          if (epoch === this.epoch) {
            this.danmakuTracks.push({
              id: this.nextDanmakuTrackId++,
              name: message.name || '弹幕',
              source: message.url ? 'local' : 'online',
              text,
              enabled: true,
              offsetSeconds: 0,
              count,
            });
            if (message.notify) this.results.push({ name: message.name, count });
          }
        } catch (error) {
          if (epoch === this.epoch) this.results.push({ name: message.name, error: String(error) });
        }
      } else if (op === 'setDanmakuTrackEnabled') {
        const track = this.danmakuTracks.find(t => t.id === message.id);
        if (!track) return;
        track.enabled = Boolean(message.enabled);
        await this.rebuildDanmakuTracks(p);
      } else if (op === 'setDanmakuTrackOffset') {
        const track = this.danmakuTracks.find(t => t.id === message.id);
        if (track && Number.isFinite(value)) track.offsetSeconds = value;
      } else if (op === 'removeDanmakuTrack') {
        const before = this.danmakuTracks.length;
        this.danmakuTracks = this.danmakuTracks.filter(t => t.id !== message.id);
        if (this.danmakuTracks.length !== before) await this.rebuildDanmakuTracks(p);
      } else if (op === 'sendDanmaku') await p.sendDanmaku(message.text, message.color);
      else if (op === 'capture') {
        const hideDanmaku = message.withDanmaku === false && this.danmaku.enabled !== false;
        let blob;
        if (hideDanmaku) {
          await p.configureDanmaku({ ...this.danmaku, enabled: false });
          try { blob = await p.capture(message.width); }
          finally { await p.configureDanmaku(this.danmaku).catch(() => {}); }
        } else {
          blob = await p.capture(message.width);
        }
        if (epoch !== this.epoch) return;
        const url = URL.createObjectURL(blob);
        if (message.width) { this.clearStill(); this.still = url; }
        else {
          const a = document.createElement('a');
          a.href = url; a.download = message.name || 'Erika.png'; a.click();
          setTimeout(() => URL.revokeObjectURL(url), 60000);
          this.operations.push({ source: this.source, op: 'screenshot', name: message.name || 'Erika.png' });
        }
      }
      this.report();
    }).catch(error => {
      if (epoch === this.epoch) this.operations.push({ source: this.source, op: 'setting', error: String(error?.message ?? error) });
    });
  }
  clearStill() {
    if (this.still) {
      const previous = this.still;
      // Bern may still be decoding the departing image for its hero transition.
      // Let that view finish before revoking its temporary capture URL.
      setTimeout(() => URL.revokeObjectURL(previous), 2000);
    }
    this.still = null;
  }
  async release() {
    this.epoch++;
    await this.queue;
    await this.instance?.destroy();
    this.instance = null;
    this.loadedCustomModelKey = null;
    if (this.hudElement) {
      this.hudElement.remove();
      this.hudElement = null;
    }
    this.clearStill();
    this.video.remove();
  }
}

/** A file of the device the engine runs on, by remote access on the port that
 * served this page; other addresses as they are. */
function served(url, endpoint = 'stream') {
  if (!url.startsWith('file://')) return url;
  let path;
  try {
    path = decodeURIComponent(new URL(url).pathname);
  } catch {
    path = url.slice('file://'.length);
  }
  const target = new URL(`/api/media/local/manage/${endpoint}`, location.href);
  target.searchParams.set('path', path);
  return target.href;
}
