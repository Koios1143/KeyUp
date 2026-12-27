/**
 * Timing of each video frame. The video is as long as the audio: the last frame's duration makes up
 * the difference exactly.
 */
export const frameCount = (seconds: number, fps: number) =>
  Math.max(1, Math.ceil(seconds * fps - 1e-6));
export const frameAt = (i: number, fps: number) => i / fps;
export const frameLength = (i: number, seconds: number, fps: number) =>
  Math.max(1e-4, Math.min(1 / fps, seconds - i / fps));

/** Linear fades, the same as the server mix. `left` is the distance from that end. */
export const fadeGain = (left: number, length: number) =>
  length <= 0 ? 1 : Math.max(0, Math.min(1, left / length));
/** 1:02.5 */
export const stamp = (ms: number) => {
  const s = Math.max(0, Math.round(ms / 100));
  return `${Math.floor(s / 600)}:${String(Math.floor((s % 600) / 10)).padStart(2, '0')}.${s % 10}`;
};

/** Seconds remaining. Inaccurate at first, so not shown before two seconds or 1%. */
export function remaining(done: number, elapsedMs: number): number | null {
  return elapsedMs < 2000 || done < 0.01
    ? null
    : done >= 1
      ? 0
      : (elapsedMs / 1000) * (1 / done - 1);
}

/**
 * Bitrate by picture size and frame rate. Lyric edges are sharp, so give somewhat more than for
 * ordinary video.
 */
export const bitrate = (w: number, h: number, fps: number) =>
  Math.round((w * h * 30 * 0.17 * (fps > 40 ? 1.2 : 1)) / 1e5) * 1e5;
export type Res = 1080 | 720;
export type Shape = 'wide' | 'tall' | 'square';
/** The short side is fixed and both sides are even. */
export const sizeOf = (shape: Shape, res: Res): [number, number] => {
  const long = (res * 16) / 9;
  return shape === 'wide' ? [long, res] : [res, shape === 'tall' ? long : res];
};

const RESERVED = /^(con|prn|aux|nul|com\d|lpt\d)$/i,
  bytes = (s: string) => new TextEncoder().encode(s).length;
/**
 * "Artist - Title (singers)", with characters removed that some system does not allow in file
 * names. When too long, drop the singers first, then shorten the title. `part`, which segment of
 * the video it is, is always kept.
 */
export function fileName(
  artist: string,
  title: string,
  singers: string[],
  ext: string,
  part = '',
): string {
  const clean = (s: string) =>
      s
        .replace(/[\u0000-\u001f\u007f\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '')
        .replace(/[\\/:*?"<>|]/g, '_')
        .replace(/\s+/g, ' ')
        .trim(),
    note = part && ` [${clean(part.replaceAll(':', '.'))}]`,
    MAX = 180 - bytes(note);
  const head = [clean(artist), clean(title)].filter(Boolean).join(' - ') || 'KeyUp',
    names = singers.map(clean).filter(Boolean),
    tail = (n: number) =>
      n
        ? ` (${names.slice(0, n).join(', ')}${n < names.length ? ` +${names.length - n}` : ''})`
        : '';
  let n = names.length;
  while (n && bytes(head + tail(n)) > MAX) n--;
  let s = head + tail(n);
  while (bytes(s) > MAX) s = [...s].slice(0, -1).join('');
  s = s.replace(/^\.+/, '').replace(/[. ]+$/, '') || 'KeyUp';
  return `${RESERVED.test(s) ? `_${s}` : s}${note}.${ext}`;
}
