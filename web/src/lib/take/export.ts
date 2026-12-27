/** 匯出 MP4：解出歌曲影片的每一格、畫上歌詞與名片、編成 H.264，再放進伺服器混好的聲音。全部在這台裝置上完成，不靠畫面更新或計時器，分頁在背景也會繼續。 */
import {
  ALL_FORMATS,
  BlobSource,
  BufferSource,
  BufferTarget,
  EncodedAudioPacketSource,
  EncodedPacketSink,
  Input,
  Mp4OutputFormat,
  Output,
  Quality,
  StreamTarget,
  UrlSource,
  VideoSample,
  VideoSampleSink,
  VideoSampleSource,
  type EncodedPacket,
  type StreamTargetChunk,
} from 'mediabunny';
import { api } from '@/lib/api';
import { ApiFail, extraHeaders, fileUrl, getToken } from '@/lib/api/client';
import type { Song } from '@/lib/api/types';
import type { TakeMix } from '@/lib/api/types/TakeMix';
import { aborted, getFile, hold } from './files';
import type { Frame, Painter } from './paint';
import type { Cut } from './range';
import type { Look } from './settings';
import { bitrate, frameAt, frameCount, frameLength, remaining, sizeOf } from './timing';
import { Yuv, frameFrom } from './yuv';

export type Blocked =
  | /** 不是安全連線，瀏覽器不提供編碼功能 */ 'insecure'
  | /** 瀏覽器沒有 WebCodecs */ 'browser'
  | /** 有 WebCodecs，但編不出 H.264 */ 'h264';
export type FailCode =
  Blocked | /** 聲音檔不能用 */ 'sound' | /** 空間不足 */ 'space' | /** 編碼途中失敗 */ 'encode';
export class ExportFail extends Error {
  constructor(
    public code: FailCode,
    cause?: unknown,
  ) {
    super(code, { cause });
  }
}
export type Stage = 'mix' | 'video' | 'finish';
export type Progress = {
  stage: Stage;
  /** 0–1 */ ratio: number;
  /** 剩餘秒數 */ left: number | null;
};
export type Result = {
  file: File;
  seconds: number;
  frames: number;
  /** 平均每秒畫幾格 */ speed: number;
  /** 歌曲的影片不能解碼，改用封面 */ noVideo: boolean;
  /** 不再需要時刪除暫存檔 */ dispose(): void;
};

const abort = () => new DOMException('aborted', 'AbortError'),
  check = (s: AbortSignal) => {
    if (s.aborted) throw abort();
  };
/** 讓畫面更新、按鈕能按。用 MessageChannel，背景分頁不會像 setTimeout 一樣被放慢。 */
const breathe = () =>
  new Promise<void>((ok) => {
    const c = new MessageChannel();
    c.port1.onmessage = () => {
      c.port1.close();
      ok();
    };
    c.port2.postMessage(0);
  });
const PROFILES = ['6400', '4d00', '42e0'];
/** 等級要夠大才放得下畫面與格率：1080p30 是 4.0，1080p60 是 4.2。 */
const level = (w: number, h: number, fps: number) => {
  const mb = Math.ceil(w / 16) * Math.ceil(h / 16),
    rate = mb * fps;
  return mb <= 3600 && rate <= 108_000
    ? '1f'
    : mb <= 5120 && rate <= 216_000
      ? '20'
      : mb <= 8192 && rate <= 245_760
        ? '28'
        : '2a';
};
type Encoder = { codec: string; hardware: HardwareAcceleration; bits: number };
const known = new Map<string, Promise<Encoder | null>>();
/** 真的編幾格看看：有些裝置說支援，開始後才失敗。回傳檔案裡實際寫的等級，0 是不能用。 */
async function works(e: Encoder, w: number, h: number, fps: number): Promise<number> {
  const config: VideoEncoderConfig = {
    codec: e.codec,
    width: w,
    height: h,
    bitrate: e.bits,
    bitrateMode: 'variable',
    framerate: fps,
    hardwareAcceleration: e.hardware,
    avc: { format: 'avc' },
  };
  let enc: VideoEncoder | null = null,
    timer: ReturnType<typeof setTimeout> | undefined;
  try {
    if (!(await VideoEncoder.isConfigSupported(config)).supported) return 0;
    let got = 0,
      written = 0;
    const data = new Uint8Array((w * h * 3) / 2).fill(128);
    return await Promise.race([
      new Promise<number>((ok) => {
        timer = setTimeout(() => ok(0), 8000);
      }),
      new Promise<number>((ok) => {
        enc = new VideoEncoder({
          output: (_, m) => {
            got++;
            const d = m?.decoderConfig?.description;
            if (d)
              written = (
                ArrayBuffer.isView(d)
                  ? new Uint8Array(d.buffer, d.byteOffset, d.byteLength)
                  : new Uint8Array(d)
              )[3];
          },
          error: () => ok(0),
        });
        enc.configure(config);
        for (let i = 0; i < 4; i++) {
          data.fill(60 + i * 40, 0, w * 40 * (i + 1));
          const f = frameFrom(data, w, h, i / fps, 1 / fps);
          enc.encode(f, { keyFrame: !i });
          f.close();
        }
        enc.flush().then(
          () => ok(got === 4 ? written : 0),
          () => ok(0),
        );
      }),
    ]);
  } catch {
    return 0;
  } finally {
    clearTimeout(timer);
    try {
      (enc as VideoEncoder | null)?.close();
    } catch {
      /* 已經關閉 */
    }
  }
}
/** 能用的編碼器；先試顯示卡。有些編碼器會依位元率把等級寫得比需要的高（10 Mbps 寫成 5.0，7 Mbps 是 4.1），較舊的手機就不播，所以先找不超過 4.2 的。 */
async function find(w: number, h: number, fps: number): Promise<Encoder | null> {
  const want = bitrate(w, h, fps);
  for (const hardware of ['prefer-hardware', 'no-preference', 'prefer-software'] as const) {
    let spare: Encoder | null = null;
    for (const x of PROFILES) {
      for (const bits of [want, Math.round(want * 0.66)]) {
        const e = { codec: `avc1.${x}${level(w, h, fps)}`, hardware, bits },
          got = await works(e, w, h, fps);
        if (got && got <= 0x2a) return e;
        if (!got) break;
        spare ??= e;
      }
      if (spare) return spare;
    }
  }
  return null;
}
function encoder(w: number, h: number, fps: number): Promise<Encoder | null> {
  const key = `${w}x${h}@${fps}`;
  let p = known.get(key);
  if (!p) {
    p = find(w, h, fps);
    known.set(key, p);
    void p.then((e) => {
      if (!e) known.delete(key);
    });
  }
  return p;
}
/** 這台裝置能不能匯出；能的話回傳 null。 */
export async function blocked(look: Pick<Look, 'shape' | 'res' | 'fps'>): Promise<Blocked | null> {
  if (!window.isSecureContext) return 'insecure';
  if (typeof VideoEncoder === 'undefined' || typeof VideoFrame === 'undefined') return 'browser';
  const [w, h] = sizeOf(look.shape, look.res);
  return (await encoder(w, h, look.fps)) ? null : 'h264';
}

/** 依序取得歌曲影片在各個時間的畫面。 */
export class Clip {
  private constructor(
    private input: Input,
    private sink: VideoSampleSink,
    readonly ratio: number,
    private first: number,
  ) {}
  /** 沒有影片或這台裝置不能解碼時回傳 null。 */
  static async open(song: Song | null): Promise<Clip | null> {
    if (!song?.video) return null;
    const url = fileUrl(song.id, song.video.path),
      local = /^(blob|data):/.test(url),
      token = getToken();
    let input: Input | null = null;
    try {
      const headers = { ...extraHeaders, ...(token ? { authorization: `Bearer ${token}` } : {}) },
        mine = new URL(url, location.href).origin === location.origin;
      input = new Input({
        formats: ALL_FORMATS,
        source: local
          ? new BlobSource(await (await fetch(url)).blob())
          : new UrlSource(url, {
              requestInit: mine ? { credentials: 'same-origin', headers } : {},
              getRetryDelay: (n) => (n < 4 ? 0.5 * 2 ** n : null),
            }),
      });
      const track = await input.getPrimaryVideoTrack();
      if (!track || !(await track.canDecode())) {
        input.dispose();
        return null;
      }
      const sink = new VideoSampleSink(track),
        first = await track.getFirstTimestamp(),
        s = await sink.getSample(first);
      if (!s) {
        input.dispose();
        return null;
      }
      const ratio = s.displayWidth / s.displayHeight;
      s.close();
      return new Clip(input, sink, ratio, first);
    } catch {
      input?.dispose();
      return null;
    }
  }
  /** 影片開始前用第一格，結束後停在最後一格。 */
  frames(times: Iterable<number>) {
    const { sink, first } = this;
    return sink.samplesAtTimestamps(
      (function* () {
        for (const t of times) yield Math.max(first, t);
      })(),
    );
  }
  dispose() {
    this.input.dispose();
  }
}
export const frameOf = (s: VideoSample): Frame => ({
  w: s.displayWidth,
  h: s.displayHeight,
  draw: (g, ...a) => s.draw(g, ...a),
});

// ── 寫入的地方 ──────────────────────────────
const DIR = 'export',
  OLD = 6 * 36e5,
  LOCK = 'keyup-export:';
type Sink = {
  target: StreamTarget | BufferTarget;
  file(name: string): Promise<File>;
  dispose(): Promise<void>;
};
/** 清掉以前留下的檔案，例如匯出後直接關掉分頁。 */
export async function tidy() {
  try {
    const d = await (await navigator.storage.getDirectory()).getDirectoryHandle(DIR),
      used = navigator.locks
        ? new Set((await navigator.locks.query()).held?.map((x) => x.name))
        : null;
    for await (const [name] of (
      d as unknown as { entries(): AsyncIterable<[string, unknown]> }
    ).entries())
      if (used ? !used.has(LOCK + name) : Date.now() - Number(name.split('-')[0]) > OLD)
        await d.removeEntry(name).catch(() => {});
  } catch {
    /* 沒有這個資料夾或不支援 */
  }
}
/** 優先寫到硬碟上的私有空間，長的歌不必整份放在記憶體。不支援時（較舊的 Safari、私密瀏覽）才放在記憶體。 */
async function open(bytes: number): Promise<Sink> {
  try {
    await tidy();
    const room = await navigator.storage.estimate(),
      dir = await (
        await navigator.storage.getDirectory()
      ).getDirectoryHandle(DIR, { create: true }),
      id = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}.mp4`;
    if ((room.quota ?? Infinity) - (room.usage ?? 0) < bytes * 2.2) throw new ExportFail('space');
    const free = hold(LOCK + id),
      h = await dir.getFileHandle(id, { create: true });
    const w = await h.createWritable().catch(async (e) => {
      free();
      await dir.removeEntry(id).catch(() => {});
      throw e;
    });
    return {
      target: new StreamTarget(w as unknown as WritableStream<StreamTargetChunk>, {
        chunked: true,
        chunkSize: 4 * 2 ** 20,
      }),
      file: async (name) => new File([await h.getFile()], name, { type: 'video/mp4' }),
      dispose: async () => {
        await w.abort().catch(() => {});
        await dir.removeEntry(id).catch(() => {});
        free();
      },
    };
  } catch (e) {
    if (e instanceof ExportFail && bytes > 1.2e9) throw e;
    const target = new BufferTarget();
    return {
      target,
      file: async (name) => new File([target.buffer!], name, { type: 'video/mp4' }),
      dispose: async () => {
        target.buffer = null;
      },
    };
  }
}

// ── 匯出 ──────────────────────────────
export type Job = {
  id: string;
  song: Song | null;
  mix: TakeMix;
  look: Look;
  name: string;
  title: string;
  artist: string;
  rate: number;
  /** 只要歌曲的一段；`mix` 要是同一段 */ cut: Cut | null;
  painter: () => Painter;
  signal: AbortSignal;
  onprogress: (p: Progress) => void;
  /** 有人在唱歌時先等著，不搶效能；沒有要等時回傳 null。給了 `ms` 時最多等這麼久 */ wait?: (
    ms?: number,
  ) => Promise<void> | null;
};
export async function exportVideo(job: Job): Promise<Result> {
  const { look, signal } = job,
    [w, h] = sizeOf(look.shape, look.res),
    { fps } = look,
    no = await blocked(look);
  if (no) throw new ExportFail(no);
  const enc = (await encoder(w, h, fps))!;
  check(signal);
  await job.wait?.();
  check(signal);
  let wake: WakeLockSentinel | null = null;
  // 拿著鎖的分頁不會被瀏覽器凍結；螢幕也不要自己關掉
  const release = hold('keyup-export'),
    awake = async () => {
      if (document.visibilityState === 'visible')
        wake = (await navigator.wakeLock?.request('screen').catch(() => null)) ?? null;
    };
  void awake();
  document.addEventListener('visibilitychange', awake);
  let sink: Sink | null = null,
    output: Output | null = null,
    clip: Clip | null = null,
    painter: Painter | null = null,
    sound: Input | null = null,
    yuv: Yuv | null = null,
    done = false;
  try {
    job.onprogress({ stage: 'mix', ratio: 0, left: null });
    const packets = await soundOf(job, (i) => {
      sound = i;
    });
    check(signal);
    await job.wait?.();
    check(signal);
    const { cut } = job,
      { seconds } = packets,
      total = frameCount(seconds, fps);
    painter = job.painter();
    const film = painter.moving(look) ? job.song : null;
    clip = await Clip.open(film);
    const noVideo = !!film?.video && !clip;
    check(signal);
    sink = await open((enc.bits / 8 + 26_000) * seconds);
    check(signal);
    let made = 0;
    yuv = new Yuv(w, h);
    const source = new VideoSampleSource({
        codec: 'avc',
        fullCodecString: enc.codec,
        hardwareAcceleration: enc.hardware,
        quality: new Quality({ bitrate: enc.bits, bitrateMode: 'variable' }),
        keyFrameInterval: 2,
        latencyMode: 'quality',
        onEncoderConfig: (c) => {
          c.framerate = fps;
        },
        onEncodedPacket: () => {
          made++;
        },
      }),
      audio = new EncodedAudioPacketSource('aac'),
      { rate } = painter,
      first = (cut?.from ?? 0) / 1000;
    painter.retime((first + seconds * rate) * 1000, cut);
    painter.set(look, w, h, clip?.ratio ?? null);
    output = new Output({
      format: new Mp4OutputFormat({ fastStart: 'reserve' }),
      target: sink.target,
    });
    output.addVideoTrack(source, { maximumPacketCount: total + 8 });
    output.addAudioTrack(audio, { maximumPacketCount: packets.list.length + 8 });
    output.setMetadataTags({ title: job.title, artist: job.artist });
    await output.start();
    const at = (i: number) => first + frameAt(i, fps) * rate,
      times = function* () {
        for (let i = 0; i < total; i++) yield at(i);
      };
    let samples = clip?.frames(times()) ?? null,
      last: VideoSample | null = null,
      lost = false,
      a = 0;
    let began = performance.now(),
      told = 0,
      rest = began;
    const more = async (until: number) => {
      for (; a < packets.list.length && packets.list[a].timestamp <= until; a++)
        await audio.add(packets.list[a], a ? undefined : { decoderConfig: packets.config });
    };
    try {
      for (let i = 0; i < total; i++) {
        // 有人在唱時每幾秒只做一格：完全停下來，瀏覽器會收回背景分頁的編碼器
        const w = job.wait?.(6000);
        if (w) {
          const t = performance.now();
          await w;
          rest = performance.now();
          began += rest - t;
        }
        check(signal);
        if (samples) {
          try {
            const n = await samples.next();
            if (n.done) samples = null;
            else if (n.value) {
              (last as VideoSample | null)?.close();
              last = n.value;
            }
          } catch (e) {
            check(signal);
            /* 影片中途壞掉：停在最後的畫面，其餘照常 */ console.warn('export: video', e);
            samples = null;
            lost = true;
          }
        }
        painter.paint(at(i) * 1000, last ? frameOf(last) : null);
        await more(frameAt(i, fps) + 0.5);
        const t = frameAt(i, fps),
          length = frameLength(i, seconds, fps),
          f = new VideoSample(yuv.frame(painter.canvas, t, length), {
            timestamp: t,
            duration: length,
          });
        try {
          await source.add(f);
        } finally {
          f.close();
        }
        const now = performance.now();
        if (now - told > 120) {
          told = now;
          const r = (i + 1) / total;
          job.onprogress({ stage: 'video', ratio: r, left: remaining(r, now - began) });
        }
        if (now - rest > 14) {
          await breathe();
          rest = performance.now();
        }
      }
    } finally {
      (last as VideoSample | null)?.close();
      await samples?.return?.(undefined).catch(() => {});
    }
    const speed = total / ((performance.now() - began) / 1000);
    await more(Infinity);
    job.onprogress({ stage: 'finish', ratio: 1, left: null });
    source.close();
    audio.close();
    await output.finalize();
    check(signal);
    if (made !== total) throw new ExportFail('encode', new Error(`${made}/${total}`));
    const file = await sink.file(job.name),
      s = sink;
    done = true;
    return {
      file,
      seconds,
      frames: total,
      speed,
      noVideo: noVideo || lost,
      dispose: () => void s.dispose(),
    };
  } catch (e) {
    if (signal.aborted) throw abort();
    if (e instanceof ExportFail || e instanceof ApiFail || aborted(e)) throw e;
    console.error('export', e);
    throw new ExportFail((e as Error)?.name === 'QuotaExceededError' ? 'space' : 'encode', e);
  } finally {
    if (!done) {
      await output?.cancel().catch(() => {});
      await sink?.dispose();
    }
    clip?.dispose();
    (sound as Input | null)?.dispose();
    yuv?.dispose();
    painter?.dispose();
    document.removeEventListener('visibilitychange', awake);
    void (wake as WakeLockSentinel | null)?.release().catch(() => {});
    release();
  }
}
/** 伺服器混好的聲音。AAC 的封包原封不動放進影片，不再壓縮一次。 */
async function soundOf(
  job: Job,
  hold: (i: Input) => void,
): Promise<{ list: EncodedPacket[]; config: AudioDecoderConfig; seconds: number }> {
  const { download_url } = await api.takeMix(job.id, { ...job.mix, format: 'm4a' }, job.signal);
  check(job.signal);
  const data = await getFile(download_url, job.signal, (n) =>
      job.onprogress({ stage: 'mix', ratio: n, left: null }),
    ),
    input = new Input({ source: new BufferSource(data), formats: ALL_FORMATS });
  hold(input);
  try {
    const track = await input.getPrimaryAudioTrack(),
      config = await track?.getDecoderConfig();
    if (!track || !config || (await track.getCodec()) !== 'aac') throw new Error('not aac');
    const list: EncodedPacket[] = [];
    for await (const p of new EncodedPacketSink(track).packets()) list.push(p);
    if (!list.length) throw new Error('empty');
    /* 剪掉結尾時照範圍的長度，壓縮時補上的空白不算 */ const { cut } = job,
      all = Math.max(...list.slice(-2).map((p) => p.timestamp + p.duration));
    return {
      list,
      config,
      seconds: cut?.ends ? Math.min(all, (cut.to - cut.from) / 1000 / job.rate) : all,
    };
  } catch (e) {
    if (aborted(e)) throw e;
    throw new ExportFail('sound', e);
  }
}
/** 只要聲音：伺服器混好的檔案直接下載。 */
export async function exportSound(
  job: Pick<Job, 'id' | 'mix' | 'name' | 'signal' | 'onprogress' | 'wait'> & { seconds: number },
): Promise<Result> {
  const { signal } = job;
  await job.wait?.();
  check(signal);
  job.onprogress({ stage: 'mix', ratio: 0, left: null });
  const { download_url } = await api.takeMix(job.id, job.mix, signal),
    data = await getFile(download_url, signal, (n) =>
      job.onprogress({ stage: 'mix', ratio: n, left: null }),
    );
  check(signal);
  if (download_url.startsWith('blob:')) URL.revokeObjectURL(download_url);
  return {
    file: new File([data], job.name, {
      type: job.mix.format === 'flac' ? 'audio/flac' : 'audio/mp4',
    }),
    seconds: job.seconds,
    frames: 0,
    speed: 0,
    noVideo: false,
    dispose: () => {},
  };
}
/** 影片其中一格，和影片同樣大小的圖片。`at` 是歌曲毫秒。 */
export async function exportStill(o: {
  song: Song | null;
  painter: Painter;
  look: Look;
  cut: Cut | null;
  end: number;
  at: number;
  name: string;
  type: 'png' | 'jpeg';
}): Promise<File> {
  const { painter } = o,
    [w, h] = sizeOf(o.look.shape, o.look.res),
    clip = await Clip.open(painter.moving(o.look) ? o.song : null);
  let s: VideoSample | null = null;
  try {
    painter.retime(o.cut?.ends ? o.cut.to : o.end, o.cut);
    painter.set(o.look, w, h, clip?.ratio ?? null);
    if (clip) {
      const g = clip.frames([o.at / 1000]),
        n = await g.next();
      s = n.done ? null : n.value;
      await g.return?.(undefined).catch(() => {});
    }
    painter.paint(o.at, s ? frameOf(s) : null, false);
    const b = await new Promise<Blob | null>((ok) =>
      painter.canvas.toBlob(ok, `image/${o.type}`, 0.94),
    );
    if (!b) throw new ExportFail('encode');
    return new File([b], o.name, { type: b.type });
  } finally {
    s?.close();
    clip?.dispose();
    painter.dispose();
  }
}
