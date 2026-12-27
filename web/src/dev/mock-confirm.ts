/**
 * Demo data for import review. ?confirm (6 songs waiting for review, also ?confirm=40),
 * ?confirm&nolyrics (no lyrics found for any), ?confirm&noinfo (the first song has no song info).
 * Searching for "沒有" finds no lyrics; for "失敗", two sources do not respond. All lyrics are
 * original.
 */
import type {
  ConfirmMode,
  ConfirmRequest,
  Doubt,
  ImportJob,
  LyricCandidate,
  LyricOrigin,
  LyricSearch,
  LyricSearchResult,
  Song,
  SongReview,
} from '@/lib/api';

const WORDS = [
  [
    '巷口的燈還亮著',
    '等一個晚歸的人',
    '雨把影子拉得很長',
    '我把傘留在門邊',
    '你說明天會放晴',
    '我就相信到天明',
  ],
  [
    '駅の時計が止まったまま',
    '夏が少しずつ遠くなる',
    '手を振る君を見ていた',
    '青い切符をにぎりしめ',
    '次の電車はまだ来ない',
    '風だけが先に行く',
  ],
  [
    'Paper boats along the river',
    'Carry every word we said',
    'I will fold another morning',
    'Out of all the ones we had',
    'Hold the light a little longer',
    'Let the water bring it home',
  ],
  [
    '海風吹過第三月台',
    '收音機唱著舊的歌',
    '你的外套還有太陽',
    '我數著浪慢慢地走',
    '沒有寄出的那封信',
    '在口袋裡過了一秋',
  ],
];
const OTHER = ['同名的另一首歌', '內容和這首不同', '只是剛好叫這個名字'];
const other = (s: Song) =>
  (s.lang === 'ja' ? ['同じ名前の別の歌', '中身はまったく違う', '題名だけが似ている'] : OTHER).join(
    '\n',
  );
const candidate = (
  s: Song,
  i: number,
  origin: LyricOrigin,
  x: Partial<LyricCandidate> = {},
): LyricCandidate => ({
  origin,
  external_id: `${origin}-${s.id}`,
  title: s.title,
  artist: s.artist,
  duration_ms: s.duration_ms,
  has_line_sync: true,
  has_word_sync: false,
  match_score: null,
  preview: WORDS[s.lang === 'ja' ? 1 : s.lang === 'en' ? 2 : i % 2 ? 3 : 0].join('\n'),
  ...x,
});
const KINDS: { doubts: Doubt[]; make?: (r: SongReview, s: Song) => void }[] = [
  { doubts: [] },
  {
    doubts: ['artist_unsure'],
    make: (r, s) => {
      r.artist = s.artist.slice(0, 2);
      r.guesses = [
        { title: s.title, artist: s.artist, source: 'heard', confidence: 0.7, origin: null },
      ];
    },
  },
  {
    doubts: ['length_differs'],
    make: (r, s) => {
      r.lyrics!.duration_ms = s.duration_ms + 47000;
    },
  },
  { doubts: [] },
  {
    doubts: ['no_lyrics'],
    make: (r) => {
      r.lyrics = null;
      r.others = [];
    },
  },
  {
    doubts: ['title_unsure', 'artist_unsure', 'low_match'],
    make: (r, s) => {
      r.guesses = [
        { title: s.title, artist: s.artist, source: 'video_title', confidence: 0.4, origin: null },
        { title: '第三月台', artist: '海岸線', source: 'heard', confidence: 0.35, origin: null },
      ];
      r.title = '20240817 現場';
      r.artist = '';
    },
  },
  {
    doubts: ['other_version'],
    make: (r) => {
      r.lang = 'unknown';
    },
  },
  { doubts: ['changed_after_confirm'] },
];
export function reviewOf(s: Song, i: number, bare = false): SongReview {
  const c = candidate(s, i, i % 3 ? 'netease' : 'lrclib', { has_word_sync: i % 3 === 1 }),
    k = KINDS[bare ? 4 : i % KINDS.length],
    { match_score: _, ...rest } = c;
  const r: SongReview = {
    title: s.title,
    artist: s.artist,
    lang: s.lang,
    duration_ms: s.duration_ms,
    lyrics: {
      ...rest,
      match_score: 0.64,
      duration_ms: s.duration_ms,
      lines: 38,
      first_line_ms: 14200,
      has_translation: i % 4 === 1,
    },
    others: [
      candidate(s, i, 'qq', { duration_ms: s.duration_ms + 900, match_score: 0.61 }),
      candidate(s, i, 'amll', {
        has_word_sync: true,
        match_score: 0.38,
        title: `${s.title}（Live）`,
        duration_ms: s.duration_ms + 31000,
      }),
      candidate(s, i, 'kugou', {
        artist: '其他歌手',
        match_score: 0.08,
        has_line_sync: false,
        duration_ms: s.duration_ms - 26000,
        preview: other(s),
      }),
    ],
    guesses: [],
    heard: i % 2 === 0,
    doubts: [...k.doubts],
    query: `${s.title} ${s.artist}`,
    can_transcribe: true,
    original: s.stems.original?.path ?? null,
    duet_model:
      new URLSearchParams(location.search).has('duet') && i === 0
        ? 'bs-roformer-duet-sucial'
        : null,
  };
  k.make?.(r, s);
  return r;
}
/** The file carries no song info at all (?noinfo). */
export const nameless = (r: SongReview): SongReview => ({
  ...r,
  title: '',
  artist: '',
  lyrics: null,
  others: [],
  guesses: [],
  query: '',
  doubts: ['title_unsure', 'artist_unsure', 'no_lyrics'],
  file_name: 'track01.flac',
  first_voice_ms: 21400,
});
/** The setting decides whether to ask. */
export const asks = (r: SongReview, mode: ConfirmMode) =>
  mode === 'always' || (mode === 'unsure' && r.doubts.length > 0);
export async function searchLyrics(
  j: ImportJob | null,
  s: Song,
  b: LyricSearch,
  wait = 1200,
): Promise<LyricSearchResult> {
  await new Promise((r) => setTimeout(r, wait));
  const q =
    b.query ?? `${b.title ?? j?.review?.title ?? ''} ${b.artist ?? j?.review?.artist ?? ''}`;
  if (j?.review) j.review.query = q.trim();
  const failed: LyricSearchResult['failed'] = q.includes('失敗')
    ? [
        { origin: 'qq', code: 'rate_limited' },
        { origin: 'kugou', code: 'source_unavailable' },
      ]
    : [];
  return q.includes('沒有')
    ? { candidates: [], failed }
    : {
        candidates: [
          candidate(s, 3, 'lrclib', {
            external_id: 'found-1',
            title: b.title ?? s.title,
            artist: b.artist ?? s.artist,
          }),
          candidate(s, 3, 'netease', {
            external_id: 'found-2',
            has_word_sync: true,
            duration_ms: s.duration_ms - 1200,
          }),
          ...(failed.length
            ? []
            : [
                candidate(s, 0, 'qq', {
                  external_id: 'found-3',
                  artist: '其他歌手',
                  duration_ms: s.duration_ms + 62000,
                  preview: other(s),
                }),
              ]),
        ],
        failed,
      };
}
export function settle(j: ImportJob, b: Partial<ConfirmRequest> = {}): ImportJob {
  if (j.review)
    Object.assign(j, {
      title: b.title ?? j.review.title,
      artist: b.artist ?? j.review.artist,
      review: null,
    });
  return j;
}
