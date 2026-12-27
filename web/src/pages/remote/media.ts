import type { Song } from '@/lib/api/types';
import { fileUrl } from '@/lib/api';

/** 鎖定畫面控制。瀏覽器只在頁面有音訊播放時才顯示，所以循環播放一段無聲音訊；不播放歌曲。 */
let el: HTMLAudioElement | null = null;
function silence() {
  const rate = 8000,
    n = rate * 10,
    b = new DataView(new ArrayBuffer(44 + n)),
    s = (o: number, x: string) => [...x].forEach((c, i) => b.setUint8(o + i, c.charCodeAt(0)));
  s(0, 'RIFF');
  b.setUint32(4, 36 + n, true);
  s(8, 'WAVEfmt ');
  b.setUint32(16, 16, true);
  b.setUint16(20, 1, true);
  b.setUint16(22, 1, true);
  b.setUint32(24, rate, true);
  b.setUint32(28, rate, true);
  b.setUint16(32, 1, true);
  b.setUint16(34, 8, true);
  s(36, 'data');
  b.setUint32(40, n, true);
  new Uint8Array(b.buffer, 44).fill(128);
  return URL.createObjectURL(new Blob([b.buffer], { type: 'audio/wav' }));
}
export type MediaActions = {
  play: () => void;
  pause: () => void;
  next: (() => void) | null;
  restart: (() => void) | null;
  seek: ((ms: number) => void) | null;
};
export const mediaSupported = 'mediaSession' in navigator;
/** 必須在使用者操作中呼叫一次。 */
export async function mediaStart() {
  if (!mediaSupported || el) return;
  const a = new Audio(silence());
  a.loop = true;
  try {
    await a.play();
    el = a;
  } catch {
    /* 沒有使用者操作時會被拒絕 */
  }
}
export function mediaStop() {
  el?.pause();
  if (el) URL.revokeObjectURL(el.src);
  el = null;
  if (mediaSupported) {
    navigator.mediaSession.metadata = null;
    navigator.mediaSession.playbackState = 'none';
  }
}
export function mediaUpdate(
  song: Song | null,
  playing: boolean,
  ms: number,
  rate: number,
  a: MediaActions,
) {
  if (!mediaSupported || !el) return;
  const m = navigator.mediaSession,
    set = (k: MediaSessionAction, f: MediaSessionActionHandler | null) => {
      try {
        m.setActionHandler(k, f);
      } catch {
        /* 不支援的動作 */
      }
    };
  m.metadata = song
    ? new MediaMetadata({
        title: song.title,
        artist: song.artist,
        artwork: song.cover
          ? [
              {
                src: new URL(fileUrl(song.id, song.cover.path), location.href).href,
                sizes: '512x512',
                type: song.cover.mime,
              },
            ]
          : [],
      })
    : null;
  m.playbackState = song ? (playing ? 'playing' : 'paused') : 'none';
  if (playing) void el.play().catch(() => {});
  else el.pause();
  set('play', a.play);
  set('pause', a.pause);
  set('nexttrack', a.next);
  set('previoustrack', a.restart);
  set(
    'seekto',
    a.seek
      ? (d) => {
          if (d.seekTime !== undefined && d.seekTime !== null) a.seek!(d.seekTime * 1000);
        }
      : null,
  );
  if (song)
    try {
      m.setPositionState({
        duration: song.duration_ms / 1000,
        position: Math.min(song.duration_ms, Math.max(0, ms)) / 1000,
        playbackRate: rate,
      });
    } catch {
      /* 數值不合時略過 */
    }
}
