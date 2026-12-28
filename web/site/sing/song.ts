import type { Asset, Song } from '@/lib/api/types';

/** The files are not in the repository; see web/site/README.md. */
export function trialSong(media: string): Song {
  // Ogg Opus where the browser can decode it; older Safari gets AAC.
  const opus = new Audio().canPlayType('audio/ogg; codecs=opus') !== '',
    stem = (name: string): Asset => ({
      path: `${media}${name}.${opus ? 'ogg' : 'm4a'}`,
      mime: opus ? 'audio/ogg' : 'audio/mp4',
      bytes: 0,
      gain_db: -10,
    });
  return {
    id: 'trial',
    title: 'キスのひとつで',
    artist: '佐咲紗花',
    lang: 'ja',
    duration_ms: 105488,
    bpm: 87.56,
    musical_key: 'G',
    tags: [],
    source: {
      platform: 'youtube',
      url: 'https://www.youtube.com/watch?v=93_UY1Z2U0k',
      external_id: '93_UY1Z2U0k',
    },
    stems: { instrumental: stem('instrumental'), lead: stem('lead'), backing: stem('backing') },
    video: { path: `${media}video.mp4`, mime: 'video/mp4', bytes: 0, gain_db: 0 },
    cover: { path: `${media}cover.jpg`, mime: 'image/jpeg', bytes: 0, gain_db: 0 },
    color: '#54abed',
    preview_ms: 30295,
    sections: [
      { kind: 'verse', start_ms: 840, end_ms: 30605 },
      { kind: 'chorus', start_ms: 30605, end_ms: 67160 },
      { kind: 'outro', start_ms: 67160, end_ms: 105488 },
    ],
    range: { low: 53.57, high: 77.04, p10: 60.01, p90: 73.96 },
    difficulty: 6.96,
    parts: 1,
    hide_lyrics: false,
    readiness: {
      playable: true,
      stems: true,
      lyrics: true,
      timing: true,
      melody: true,
      video: true,
    },
    quality: {
      lyrics: 0.895,
      timing: 1,
      melody: 0.855,
      origin: 'kugou',
      needs_review: false,
      conflicts: 0,
    },
    added_at: 0,
    play_count: 0,
    mode: 'full',
    temporary: false,
    confirmed: true,
    away: false,
  };
}
