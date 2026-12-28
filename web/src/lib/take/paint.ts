/**
 * Draw one frame of the performance video onto the canvas. Depends only on song time, not the
 * clock, so preview and export are identical and the same frame is the same every time.
 */
import type {
  Judge,
  Lang,
  Line,
  LyricPrefs,
  Part,
  Performance,
  PitchFrame,
  Profile,
  Song,
  UiPrefs,
} from '@/lib/api/types';
import type { Take } from '@/lib/api/types/Take';
import { fileUrl } from '@/lib/api/client';
import { tones } from '@/lib/ui/card/color';
import { fontStack } from '@/lib/ui/lyricFont';
import { patternUrl, SLANT } from '@/lib/ui/card/pattern';
import { readings } from '@/lib/ui/reading';
import { badgeName } from '@/lib/ui/card/badges';
import type { Draw } from '@/lib/skin/overlay';
import { picture, preload, within } from '@/lib/skin/pictures';
import {
  block,
  cover,
  drawCard,
  FAMILY,
  image,
  rankColor,
  rankText,
  type Measure,
} from '@/pages/result/share';
import { Track } from '@/stage/chart/hits';
import { prepare, type Prepared } from '@/stage/chart/prepare';
import { singerColors } from '@/stage/render/colors';
import { LaneView, type Flash } from '@/stage/render/lane';
import { LyricsView } from '@/stage/render/lyrics';
import { loadFonts } from '@/stage/render/text';
import { shadeAt } from '@/stage/ui/shade';
import type { Chart } from '@/lib/api/types';
import { applyPlan, EACH } from './plan';
import {
  cardsOf,
  ease,
  endFrom,
  introOf,
  marksOf,
  scoreAt,
  settle,
  shownAt,
  singingAt,
  turns,
  type Cards,
  type Intro,
  type Mark,
  type Mode,
} from './schedule';
import { levelAt, type Cut } from './range';
import { placeOf, SCALE, type Look, type Place } from './settings';

type G = CanvasRenderingContext2D;
/** One frame of video, or a playing `<video>`. */
export type Frame = {
  w: number;
  h: number;
  draw(
    g: G,
    sx: number,
    sy: number,
    sw: number,
    sh: number,
    dx: number,
    dy: number,
    dw: number,
    dh: number,
  ): void;
};
export type Words = {
  next: string;
  together: string;
  average: string;
  judges: Record<Judge, string>;
};
export type Singer = {
  id: string;
  /** Color */
  part: Part;
  /** Which lines they sing */
  sings: Part;
  name: string;
  profile: Profile | null;
  perf: Performance;
};
export type Scene = {
  song: Song | null;
  title: string;
  artist: string;
  prep: Prepared;
  mode: Mode;
  singers: Singer[];
  rate: number;
  /** Length of the music, in song milliseconds */
  end: number;
  ui: UiPrefs & { draw?: Draw };
  words: Words;
};
export type Pics = {
  cover: HTMLImageElement | null;
  /** A background the user chose */
  own?: ImageBitmap | null;
  cards: { art: HTMLImageElement | null; avatar: HTMLImageElement | null }[];
};

/**
 * Organize one performance: who sings which lines and in what color. `traces` are results that
 * include pitch traces; without them the voice is not drawn.
 */
export function sceneOf(o: {
  take: Take;
  id: string;
  song: Song | null;
  chart: Chart | null;
  traces?: Performance[];
  end: number;
  ui: UiPrefs & { draw?: Draw };
  words: Words;
  nameless: string;
}): Scene {
  const { take, chart } = o,
    me = take.performances.find((p) => p.id === o.id) ?? take.performances[0],
    plan = take.performances.find((p) => p.relay)?.relay,
    empty: Chart = {
      version: 1,
      song_id: me?.song_id ?? '',
      lines: [],
      notes: [],
      offset_ms: 0,
      beats_ms: [],
      downbeats_ms: [],
    },
    prep = prepare(applyPlan(chart ?? empty, plan));
  // Relays are ordered by turn on stage; others by part
  const relay = !!plan && take.performances.length > 1,
    order = [...take.performances].sort((a, b) => (a.part < b.part ? -1 : a.part > b.part ? 1 : 0)),
    used = new Set<Part>(),
    parts = prep.parts.filter((p) => p !== 'all').length,
    colors = singerColors(o.ui.theme.colors, order.length);
  const singers = order.map((p): Singer => {
    const part =
        p.part !== 'all' && !used.has(p.part) ? p.part : (EACH.find((x) => !used.has(x)) ?? 'h'),
      own = take.profiles.find((x) => x.id === p.profile_id) ?? null,
      /*
       * In a relay the card has the same color as the lyrics, as on the stage, so it is clear whose
       * line it is
       */
      profile = own && relay ? { ...own, card: { ...own.card, color: colors[part] } } : own;
    used.add(part);
    return {
      id: p.id,
      part,
      sings: order.length === 1 || (parts < 2 && !relay) ? 'all' : p.part,
      name: profile?.name ?? o.nameless,
      profile,
      perf: { ...p, score: o.traces?.find((x) => x.id === p.id)?.score ?? p.score },
    };
  });
  return {
    song: o.song,
    title: me?.song_title ?? '',
    artist: me?.song_artist ?? '',
    prep,
    mode: relay ? 'relay' : singers.length > 1 ? 'group' : 'solo',
    singers,
    rate: me?.rate || 1,
    end: o.end,
    ui: o.ui,
    words: o.words,
  };
}
/** Words that already have a kana (or Zhuyin) reading get no romaji. */
export function plainRoman(
  p: Prepared,
  lang: Lang,
  prefs: Pick<LyricPrefs, 'ruby' | 'chinese_reading'>,
): Prepared {
  const f = <T extends Line>(l: T): T => {
    const up = readings(l, lang, prefs);
    return up.some(Boolean)
      ? { ...l, tokens: l.tokens.map((x, i) => (up[i] ? { ...x, roman: null } : x)) }
      : l;
  };
  return { ...p, lines: p.lines.map((l) => ({ ...f(l), under: l.under.map(f) })) };
}
export async function loadPics(s: Scene): Promise<Pics> {
  const names = s.singers.map((x) => x.name).join(''),
    all = [
      s.title,
      s.artist,
      names,
      s.singers.map((x) => badgeName(x.profile?.title) ?? '').join(''),
      s.words.next,
      s.words.together,
      s.words.average,
      'SABCD+Lv0123456789.×PERFECTGREATGOOD',
    ].join('');
  const [art, cards] = await Promise.all([
    image(s.song?.cover ? fileUrl(s.song.id, s.song.cover.path) : null),
    Promise.all(
      s.singers.map(async ({ profile: p }) => ({
        art: await image(p ? (p.banner ?? patternUrl(p.card.pattern, p.card.color, p.id)) : null),
        avatar: await image(p?.avatar),
      })),
    ),
    loadFonts(s.prep.chart.lines, s.song?.lang ?? 'unknown', s.ui.theme.font),
    preload([...Object.values(s.ui.draw?.judges ?? {}), ...Object.values(s.ui.draw?.ranks ?? {})]),
    ...[500, 700, 900].map((w) => document.fonts.load(font(w, 40), all).catch(() => [])),
  ]);
  return { cover: art, cards };
}
const font = (weight: number, size: number) => `${weight} ${size}px ${FAMILY}`;
const surface = (w: number, h: number) => {
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(w));
    c.height = Math.max(1, Math.round(h));
    return c;
  },
  pen = (c: HTMLCanvasElement) => c.getContext('2d')!;
type Box = { x: number; y: number; w: number; h: number };
type Layout = {
  u: number;
  m: number;
  /** Position of the video on portrait and square frames; null is fill */
  band: Box | null;
  lane: Box;
  lyrics: Box;
  card: Box;
  /** The left picture when side by side */
  side: Box | null;
  /** Small tiles for singing together: how many per row and how far right they go */
  cols: number;
  right: number;
};
/** Aspect ratio of the singer card, the same as landscape cards elsewhere. */
const CARD = 3.4;
/** Shrink to this width before blurring, so no blocks show when enlarged. */
const TINY = 96;

export function layoutOf(
  W: number,
  H: number,
  o: {
    lane: boolean;
    laneHeight: number;
    raise: boolean;
    /** Portrait and square: a video of similar shape fills the frame */
    full: boolean;
    place?: Place;
    /** Large text was chosen */
    large?: boolean;
  },
): Layout {
  const place = o.place ?? 'bottom',
    rest = { side: null, cols: 4 },
    free = o.full || place !== 'bottom';
  if (W > H && place === 'side') {
    const u = H / 1080,
      m = 92 * u,
      cw = 450 * u,
      h = Math.max(0.2, Math.min(0.34, o.laneHeight)) * H,
      top = o.lane ? 0.05 * H + h + 24 * u : 200 * u,
      y = o.lane ? top : 0.08 * H,
      bottom = 0.94 * H;
    return {
      u,
      m,
      band: null,
      lane: { x: 0, y: 0.05 * H, w: W, h },
      lyrics: { x: 0.505 * W, y, w: 0.46 * W, h: bottom - y },
      card: { x: m, y: bottom - cw / CARD, w: cw, h: cw / CARD },
      side: { x: m, y: top, w: 0.475 * W - m, h: bottom - top },
      cols: 3,
      right: 0.475 * W,
    };
  }
  if (W > H) {
    const u = H / 1080,
      m = 92 * u,
      bottom = (o.raise ? 0.8 : 0.945) * H,
      h = (o.large ? 0.5 : 0.42) * H,
      cw = 450 * u;
    return {
      ...rest,
      right: W - m,
      u,
      m,
      band: null,
      lane: { x: 0, y: 0.05 * H, w: W, h: Math.max(0.2, Math.min(0.34, o.laneHeight)) * H },
      lyrics: { x: 0.05 * W, y: bottom - h, w: 0.9 * W, h },
      card: { x: m, y: bottom - h, w: cw, h: cw / CARD },
    };
  }
  // Square: video on top, lyrics below it
  if (W === H) {
    const u = W / 1080,
      m = 56 * u,
      bottom = 0.96 * H,
      h = 400 * u,
      cw = 440 * u,
      band: Box = { x: 0, y: 136 * u, w: W, h: 580 * u };
    return {
      ...rest,
      right: W - m,
      u,
      m,
      band: free ? null : band,
      lane: { x: 0, y: (place === 'middle' ? 200 : 326) * u, w: W, h: 200 * u },
      lyrics: { x: 0.035 * W, y: bottom - h, w: 0.93 * W, h },
      card: { x: m, y: bottom - h, w: cw, h: cw / CARD },
    };
  }
  // About the bottom fifth is covered by the interface of short video platforms, so the lyrics go
  // above it
  const u = W / 1080,
    m = 60 * u,
    bottom = 0.828 * H,
    h = 480 * u,
    cw = 540 * u,
    band: Box = { x: 0, y: 0.115 * H, w: W, h: 680 * u };
  return {
    ...rest,
    right: W - m,
    u,
    m,
    band: free ? null : band,
    lane: { x: 0, y: place === 'middle' ? 0.16 * H : band.y + band.h - 270 * u, w: W, h: 270 * u },
    lyrics: { x: 0.035 * W, y: bottom - h, w: 0.93 * W, h },
    card: { x: m, y: bottom - h, w: cw, h: cw / CARD },
  };
}
/**
 * After the lyrics are laid out and the tallest block (`tall`) is known, decide the heights of the
 * lyrics, singer cards and pitch guide. `people` is the number singing together, null when cards
 * are not shown. Returns how tall the lyrics may be at most.
 */
export function arrange(
  L: Layout,
  H: number,
  o: {
    place: Place;
    wide: boolean;
    lane: boolean;
    tall: number;
    people: number | null;
    /** Aspect ratio of the pictures when side by side */
    ratio: number;
  },
): number {
  const { u, card: c, lyrics: l, lane } = L,
    rows = Math.ceil((o.people || 0) / L.cols),
    stack = o.people === null ? 0 : rows ? rows * c.h * 0.72 + (rows - 1) * 22 * u : c.h;
  if (L.side) {
    const b = L.side,
      gap = stack ? 36 * u : 0,
      k = Math.min(b.w, (b.h - stack - gap) * o.ratio),
      h = k / o.ratio,
      x = rows ? b.x : b.x + (b.w - k) / 2,
      y = b.y + (b.h - h - gap - stack) / 2;
    b.x += (b.w - k) / 2;
    b.y = y;
    b.w = k;
    b.h = h;
    c.x = x;
    c.y = y + h + gap + stack - c.h;
    const mid = l.h - (l.h - Math.min(l.h, o.tall)) / 2;
    l.y += mid - l.h;
    return l.h;
  }
  const need = stack ? stack + 28 * u : 0,
    least = o.wide ? 0.05 * H : H / u < 1200 ? 130 * u : 230 * u;
  const most = l.y + l.h;
  let bottom = most;
  // With many people or large text, move the pitch guide up first, and shrink the lyrics only if
  // that is not enough
  if (o.lane)
    lane.y = Math.max(
      Math.min(lane.y, least),
      Math.min(lane.y, bottom - o.tall - need - 12 * u - lane.h),
    );
  const top = (o.lane ? lane.y + lane.h + 12 * u : 0.2 * H) + need;
  if (o.place === 'middle') bottom = Math.min(bottom, Math.max((H + o.tall) / 2, top + o.tall));
  l.y = bottom - l.h;
  c.y = Math.max(top - need + stack - c.h, bottom - o.tall - c.h - 28 * u);
  return most - top;
}
/** Crop the source to the target ratio, keeping the middle as far as possible. */
export function crop(
  w: number,
  h: number,
  to: number,
): [sx: number, sy: number, sw: number, sh: number] {
  return w / h > to ? [(w - h * to) / 2, 0, h * to, h] : [0, (h - w / to) / 2, w, w / to];
}

export class Painter {
  readonly canvas: HTMLCanvasElement;
  private g: G;
  private L!: Layout;
  private look!: Look;
  private W = 0;
  private H = 0;
  private lyricBox = surface(1, 1);
  private laneBox = surface(1, 1);
  private lyrics = new LyricsView(this.lyricBox);
  private lane = new LaneView(this.laneBox);
  private faces = new Map<string, HTMLCanvasElement>();
  private still: HTMLCanvasElement | null = null;
  private stillKey = '';
  private bandBox = surface(1, 1);
  private tiny = [surface(TINY * 4, TINY * 4), surface(TINY, TINY), surface(TINY, TINY)];
  private shades = new Map<string, CanvasGradient>();
  private bandFade: CanvasGradient | null = null;
  private tall = 0;
  private cards!: Cards;
  private intro!: Intro;
  private marks: Mark[][];
  private tail = 0;
  private colors: Record<Part, string>;
  private solo: boolean;
  private tracks: Track[] = [];
  private own: [number, number][][];
  private fed = NaN;
  private last = NaN;
  private measure: Measure;
  private strip = false;
  private place: Place = 'bottom';
  private mine: ImageBitmap | null = null;
  constructor(
    private s: Scene,
    private pics: Pics,
    canvas = surface(2, 2),
  ) {
    this.canvas = canvas;
    this.g = canvas.getContext('2d', { alpha: false })!;
    this.measure = (t, size) => {
      this.g.font = font(900, size);
      return this.g.measureText(t).width;
    };
    const { prep, singers, ui } = s,
      one = singers.length < 2,
      colors = singerColors(ui.theme.colors, singers.length);
    this.solo = one || prep.parts.length < 2;
    this.colors = this.solo && !one ? { ...colors, a: colors.all } : colors;
    this.marks = singers.map((x) => marksOf(x.perf.score, prep));
    // In a relay the microphone may also pick up others' voices, so draw only during one's own turn
    const list = turns(prep);
    this.own = singers.map((x) =>
      x.sings === 'all'
        ? []
        : list
            .filter((q) => q.part === x.sings || q.part === 'all')
            .map((q): [number, number] => [q.start - 600, q.end + 700]),
    );
    this.laneColors = colors;
    this.retime(s.end);
  }
  private laneColors: Record<Part, string>;
  private cut: Cut | null = null;
  /**
   * The exact length is known only after the music loads. `end` is where in the song the video
   * ends, and `cut` is set when only a segment of the song is wanted.
   */
  retime(end: number, cut: Cut | null = null) {
    const { prep, singers, mode, rate } = this.s;
    const from = cut?.from ?? 0;
    this.cut = cut;
    this.s = { ...this.s, end };
    this.cards = cardsOf(
      prep,
      singers.map((x) => x.part),
      mode,
      end,
      rate,
      from,
    );
    this.intro = introOf(prep, end, rate, from);
    /* With the end trimmed there is no outro to use, so the results go in the last four seconds */
    this.tail = cut?.ends
      ? Math.max(from + 1000 * rate, end - 4000 * rate)
      : endFrom(prep.end, end, rate);
    this.last = NaN;
  }
  get rate() {
    return this.s.rate;
  }
  /** `ratio` is the video's aspect ratio, null without a video. */
  set(look: Look, w: number, h: number, ratio: number | null) {
    const { s } = this,
      ui = s.ui,
      pic = this.pics.cover,
      own = ratio ?? (pic ? pic.naturalWidth / pic.naturalHeight : 16 / 9),
      fresh = w !== this.W || h !== this.H,
      video = ratio !== null,
      lang = s.song?.lang ?? 'unknown',
      wish = placeOf(look),
      /* There is no picture to put on the left */
      place = (this.place = wish === 'side' && !video && !pic ? 'middle' : wish),
      mine = (this.mine = (look.back === 'own' && this.pics.own) || null),
      auto = place === 'bottom' && !mine && look.back !== 'blur';
    this.look = look;
    this.W = w;
    this.H = h;
    this.strip = video && auto && ui.stage.subtitles === 'dim';
    if (fresh) {
      this.canvas.width = w;
      this.canvas.height = h;
      this.faces.clear();
    }
    const L = (this.L = layoutOf(w, h, {
      lane: this.laned,
      laneHeight: ui.pitch.height,
      raise: video && auto && ui.stage.subtitles === 'raise',
      full: !auto || (video && (h > w ? own < 0.85 : h === w && own > 0.75 && own < 1.34)),
      place,
      large: look.size === 'large',
    }));
    this.shades.clear();
    this.stillKey = '';
    this.bandFade = null;
    this.last = NaN;
    const prefs = {
      ...ui.lyrics,
      layout: 'karaoke' as const,
      scale: look.size ? SCALE[look.size] : ui.lyrics.scale,
      roman: look.roman ?? ui.lyrics.roman,
    };
    this.lyrics.resize(L.lyrics.w, L.lyrics.h, 1);
    this.lyrics.set(prefs.roman && !look.both ? plainRoman(s.prep, lang, prefs) : s.prep, {
      prefs,
      colors: this.colors,
      solo: this.solo,
      portrait: h >= w || !!L.side,
      lang,
      font: ui.theme.font,
      draw: ui.draw,
    });
    // Cards go above the lyrics without covering the tallest block; if they do not fit, the lyrics
    // shrink
    const fit = () =>
        arrange(L, h, {
          place,
          wide: w > h,
          lane: this.laned,
          tall: (this.tall = this.lyrics.tall),
          people: !look.card ? null : s.mode === 'group' ? s.singers.length : 0,
          ratio: own,
        }),
      room = fit();
    if (!L.side && this.tall > room + 1) {
      const less = Math.max(0.12 * h, room);
      L.lyrics.y += L.lyrics.h - less;
      L.lyrics.h = less;
      this.lyrics.resize(L.lyrics.w, less, 1);
      fit();
    }
    this.lane.resize(L.lane.w, L.lane.h, 1);
    this.tracks = [];
    this.fed = NaN;
  }
  /** Whether the current look uses the song video. */
  moving(look: Look) {
    return !(look.back === 'own' && this.pics.own) || placeOf(look) === 'side';
  }
  private get laned() {
    return this.look.lane && this.s.prep.notes.length > 0;
  }
  /** When the position jumps (seek, restart), scrolling and traces must be recomputed. */
  private jumped(t: number) {
    return !(t >= this.last && t - this.last < 400 * this.s.rate);
  }

  /** `fades` is the fade in and out at both ends; not wanted for a paused view or a saved image. */
  paint(t: number, frame: Frame | null, fades = true) {
    const { g, L, look, s } = this,
      end = look.end ? settle((t - this.tail) / (700 * s.rate)) : 0,
      jump = this.jumped(t),
      dt = jump ? Infinity : (t - this.last) / s.rate;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.globalAlpha = 1;
    this.backdrop(frame);
    const live = 1 - ease((t - this.tail + 200) / (350 * s.rate)) * (look.end ? 1 : 0);
    if (live > 0) {
      if (this.laned) this.pitch(t, dt, live);
      this.lyrics.draw(t, Number.isFinite(dt) ? dt : 1e6, s.rate, true);
      g.globalAlpha = live;
      g.drawImage(this.lyricBox, Math.round(L.lyrics.x), Math.round(L.lyrics.y));
      g.globalAlpha = 1;
      this.title(t, live);
      if (look.card) this.card(t, live);
    }
    if (end > 0) this.finale(t, end);
    this.last = t;
    const k = fades ? levelAt(this.cut, t, s.rate) : 1;
    if (k < 1) {
      g.globalAlpha = 1;
      g.fillStyle = `rgba(0,0,0,${1 - ease(k)})`;
      g.fillRect(0, 0, this.W, this.H);
    }
  }

  // ── Background ──────────────────────────────
  private shade(k: string, y: number, h: number, at: (y: number) => number) {
    let v = this.shades.get(k);
    if (!v) {
      v = this.g.createLinearGradient(0, y, 0, y + h);
      for (let i = 0; i <= 40; i++) v.addColorStop(i / 40, `rgba(0,0,0,${at(i / 40).toFixed(3)})`);
      this.shades.set(k, v);
    }
    this.g.fillStyle = v;
    this.g.fillRect(0, y, this.W, h);
  }
  private backdrop(frame: Frame | null) {
    const { mine, L } = this;
    if (frame && !mine) {
      this.picture(this.g, frame, true);
      if (L.side) this.sleeve(this.g, frame, L.side, 1);
      return;
    }
    const key = `${this.W}x${this.H}:${this.look.lane}:${!frame}`;
    if (this.stillKey !== key || !this.still) {
      this.still = surface(this.W, this.H);
      const g = pen(this.still),
        pic = this.pics.cover,
        f: Frame | null = pic && {
          w: pic.naturalWidth,
          h: pic.naturalHeight,
          draw: (c, ...a) => c.drawImage(pic, ...a),
        };
      if (mine) this.chosen(g, mine);
      else if (f) this.picture(g, f, false);
      else this.plain(g);
      if (L.side && f && !frame) this.sleeve(g, f, L.side, 1);
      this.stillKey = key;
    }
    this.g.drawImage(this.still, 0, 0);
    if (L.side && frame) this.sleeve(this.g, frame, L.side, 1);
  }
  /** No video and no cover: use the song's color, as on the stage. */
  private plain(g: G) {
    const { W, H } = this,
      c = tones(this.s.song?.color ?? '#30313a'),
      v = g.createLinearGradient(W * 0.62, 0, W * 0.38, H);
    v.addColorStop(0, c.mid);
    v.addColorStop(0.72, c.deep);
    g.fillStyle = v;
    g.fillRect(0, 0, W, H);
    g.fillStyle = 'rgba(0,0,0,.28)';
    g.fillRect(0, 0, W, H);
  }
  /**
   * Your own picture: fill, darken by the chosen amount, and darken a bit more behind the lyrics.
   */
  private chosen(g: G, pic: ImageBitmap) {
    const { W, H, L } = this,
      [sx, sy, sw, sh] = crop(pic.width, pic.height, W / H);
    g.imageSmoothingQuality = 'high';
    g.drawImage(pic, sx, sy, sw, sh, 0, 0, W, H);
    g.fillStyle = `rgba(0,0,0,${this.look.dim})`;
    g.fillRect(0, 0, W, H);
    const v = g.createLinearGradient(0, 0, 0, H),
      lane = this.laned ? { y: L.lane.y / H, h: L.lane.h / H } : null;
    for (let i = 0; i <= 40; i++)
      v.addColorStop(i / 40, `rgba(0,0,0,${this.veil(i / 40, 0, lane, null).toFixed(3)})`);
    g.fillStyle = v;
    g.fillRect(0, 0, W, H);
  }
  private picture(g: G, f: Frame, moving: boolean) {
    const { W, H, L } = this,
      dim = this.s.ui.stage.dim,
      fit = f.w / f.h / (W / H),
      loss = 1 - Math.min(fit, 1 / fit),
      square = !moving && (f.w / f.h < 1.5 || H >= W),
      main = g === this.g,
      soft = this.look.back === 'blur' || !!L.side;
    g.imageSmoothingQuality = 'high';
    if (soft) {
      this.blur(g, f);
      g.fillStyle = 'rgba(0,0,0,.3)';
      g.fillRect(0, 0, W, H);
    } else if (L.band ? false : loss < 0.2 && !square) {
      const [sx, sy, sw, sh] = crop(f.w, f.h, W / H);
      f.draw(g, sx, sy, sw, sh, 0, 0, W, H);
    } else {
      this.blur(g, f);
      g.fillStyle = `rgba(0,0,0,${L.band ? 0.5 : 0.36})`;
      g.fillRect(0, 0, W, H);
      if (L.band) {
        if (square) this.sleeve(g, f, L.band);
        else this.banded(g, f, L.band);
      } else if (square) {
        if (!this.laned && this.place === 'bottom')
          this.sleeve(g, f, { x: 0, y: 0.075 * H, w: W, h: 0.43 * H });
      } else {
        const w = Math.min(W, (H * f.w) / f.h),
          h = (w * f.h) / f.w;
        f.draw(g, 0, 0, f.w, f.h, (W - w) / 2, (H - h) / 2, w, h);
      }
    }
    const lane = this.laned ? { y: L.lane.y / H, h: L.lane.h / H } : null,
      strip = this.strip ? L.lyrics.y / H : null;
    if (!main) {
      const v = g.createLinearGradient(0, 0, 0, H);
      for (let i = 0; i <= 40; i++)
        v.addColorStop(
          i / 40,
          `rgba(0,0,0,${this.veil(i / 40, square || soft ? dim * 0.35 : dim, lane, strip).toFixed(3)})`,
        );
      g.fillStyle = v;
      g.fillRect(0, 0, W, H);
    } else this.shade('all', 0, H, (y) => this.veil(y, dim, lane, strip));
  }
  /**
   * Landscape is the same as the stage; a portrait video sits in the middle, so only the lyrics
   * side needs darkening.
   */
  private veil(
    y: number,
    dim: number,
    lane: { y: number; h: number } | null,
    strip: number | null,
  ) {
    const {
        place,
        H,
        W,
        L: { band, lyrics },
      } = this,
      below = place === 'bottom';
    if (below && !band && !(H >= W && (this.mine || this.look.back === 'blur')))
      return shadeAt({ dim, lane, strip }, y);
    const l = lane
      ? 0.42 * ease((y - lane.y + 0.05) / 0.07) * (1 - ease((y - lane.y - lane.h) / 0.05))
      : 0;
    if (!below) {
      /* Lyrics in the middle or on the side: the dark area follows the lyrics */
      const b = (lyrics.y + lyrics.h) / H,
        a = Math.min(b - this.tall / H, lane?.y ?? 1),
        k =
          place === 'side' ? 0.3 : 0.42 * ease((y - a + 0.12) / 0.12) * (1 - ease((y - b) / 0.12));
      return 1 - (1 - dim * 0.6) * (1 - k) * (1 - 0.3 * (1 - ease(y / 0.2)));
    }
    return 1 - (1 - dim * 0.4) * (1 - 0.42 * ease((y - 0.44) / 0.2)) * (1 - l);
  }
  /**
   * Shrink very small, average a few neighboring pixels, then enlarge: done on every frame, so it
   * cannot read back from the graphics card.
   */
  private blur(g: G, f: Frame) {
    const { W, H, tiny } = this,
      w = W > H ? TINY : Math.round((TINY * W) / H),
      h = W > H ? Math.round((TINY * H) / W) : TINY,
      [a, b, c] = tiny,
      [sx, sy, sw, sh] = crop(f.w, f.h, W / H),
      big = pen(a),
      x = pen(b),
      y = pen(c);
    big.imageSmoothingQuality = x.imageSmoothingQuality = 'high';
    f.draw(big, sx, sy, sw, sh, 0, 0, w * 4, h * 4);
    x.globalAlpha = 1;
    x.drawImage(a, 0, 0, w * 4, h * 4, 0, 0, w, h);
    let from = b,
      to = c;
    for (const [dx, dy] of [
      [2, 0],
      [0, 2],
      [3, 0],
      [0, 3],
      [1, 0],
      [0, 1],
    ] as const) {
      const p = to === c ? y : x;
      [0, -1, 1, -2, 2].forEach((k, i) => {
        p.globalAlpha = 1 / (i + 1);
        p.drawImage(from, 0, 0, w, h, k * dx, k * dy, w, h);
      });
      p.globalAlpha = 1;
      [from, to] = [to, from];
    }
    // The four edges blend into transparency, so they are cropped off when enlarging
    const e = 5;
    g.drawImage(from, e, e, w - 2 * e, h - 2 * e, 0, 0, W, H);
  }
  private banded(g: G, f: Frame, b: Box) {
    const c = this.bandBox,
      w = Math.round(b.w),
      h = Math.round(b.h),
      p = pen(c);
    if (c.width !== w || c.height !== h || !this.bandFade) {
      c.width = w;
      c.height = h;
      const v = (this.bandFade = p.createLinearGradient(0, 0, 0, h));
      for (let i = 0; i <= 12; i++) {
        v.addColorStop((i / 12) * 0.09, `rgba(0,0,0,${ease(i / 12)})`);
        v.addColorStop(1 - (i / 12) * 0.16, `rgba(0,0,0,${ease(i / 12)})`);
      }
    }
    p.globalCompositeOperation = 'copy';
    p.imageSmoothingQuality = 'high';
    const r = Math.max(b.w / b.h, Math.min(f.w / f.h, 1.6)),
      [sx, sy, sw, sh] = crop(f.w, f.h, r),
      dh = Math.max(h, w / r);
    f.draw(p, sx, sy, sw, sh, 0, (h - dh) / 2, w, dh);
    p.globalCompositeOperation = 'destination-in';
    p.fillStyle = this.bandFade!;
    p.fillRect(0, 0, w, h);
    g.drawImage(c, Math.round(b.x), Math.round(b.y));
  }
  /** Cover: a sharp copy on a blurred backdrop. */
  private sleeve(g: G, f: Frame, b: Box, fill = 0.86) {
    const k = Math.min((b.w * fill) / f.w, b.h / f.h),
      w = f.w * k,
      h = f.h * k,
      x = b.x + (b.w - w) / 2,
      y = b.y + (b.h - h) / 2,
      r = 14 * this.L.u;
    g.save();
    g.shadowColor = 'rgba(0,0,0,.5)';
    g.shadowBlur = 60 * this.L.u;
    g.shadowOffsetY = 14 * this.L.u;
    g.fillStyle = '#111';
    g.beginPath();
    g.roundRect(x, y, w, h, r);
    g.fill();
    g.restore();
    g.save();
    g.beginPath();
    g.roundRect(x, y, w, h, r);
    g.clip();
    f.draw(g, 0, 0, f.w, f.h, x, y, w, h);
    g.restore();
  }

  // ── Pitch guide ──────────────────────────────
  private pitch(t: number, dt: number, alpha: number) {
    const { s, L, g } = this,
      portrait = this.H >= this.W;
    if (!this.tracks.length) {
      this.tracks = s.singers.map((x) => new Track(x.part, x.sings, s.prep));
      this.fed = NaN;
      this.lane.set(s.prep, this.tracks, {
        prefs: { ...s.ui.pitch, style: s.ui.pitch.style === 'off' ? 'line' : s.ui.pitch.style },
        colors: this.laneColors,
        solo: this.solo,
        stack: fontStack(s.song?.lang ?? 'unknown', s.ui.theme.font),
        words: s.ui.lyrics.layout === 'on_pitch',
        scale: L.u * (portrait ? 1.35 : 1.3),
        judges: s.words.judges,
        single: s.mode === 'relay',
        draw: s.ui.draw,
      });
    }
    // Fill in the voice from the start or from 9 seconds earlier, so the visible part on the left
    // of the chart is complete
    if (!(t >= this.fed) || !Number.isFinite(dt)) {
      this.fed = Math.max(0, t - 9000);
      for (const k of this.tracks) k.clearFrom(this.fed);
    }
    this.tracks.forEach((k, i) => this.feed(k, s.singers[i].perf, this.own[i], this.fed, t));
    this.fed = t;
    const now = t / s.rate,
      flashes: Flash[] = [];
    s.singers.forEach((x, i) => {
      const m = this.marks[i].findLast((q) => q.at <= t);
      if (m && m.judge !== 'miss' && t - m.at < 1200 * s.rate)
        flashes.push({
          part: x.part,
          text: s.words.judges[m.judge],
          at: m.at / s.rate,
          judge: m.judge,
          run: m.run,
        });
    });
    this.lane.show(flashes);
    this.lane.draw(t, Number.isFinite(dt) ? dt : 1e6, now);
    g.globalAlpha = alpha;
    g.drawImage(this.laneBox, Math.round(L.lane.x), Math.round(L.lane.y));
    g.globalAlpha = 1;
  }
  private feed(k: Track, p: Performance, own: [number, number][], from: number, to: number) {
    const sc = p.score;
    if (!sc?.trace.length) return;
    const hop = sc.trace_hop_ms || 20,
      keys = p.voice?.keys ?? [],
      keyAt = (ms: number) => keys.findLast((x) => x.at_ms <= ms)?.key ?? p.key;
    let batch: PitchFrame[] = [],
      key = keyAt(from);
    for (let i = Math.floor(from / hop) + 1; i * hop <= to && i < sc.trace.length; i++) {
      const ms = i * hop,
        v = sc.trace[i],
        on = v > 0 && (!own.length || own.some(([a, b]) => ms >= a && ms <= b)),
        now = keyAt(ms);
      if (now !== key) {
        k.push(batch, key);
        batch = [];
        key = now;
      }
      batch.push({ t_ms: ms, midi: on ? v / 100 : null, confidence: 1, rms_db: -20 });
    }
    k.push(batch, key);
    k.mark(sc.techniques.filter((x) => x.end_ms > from && x.end_ms <= to));
  }

  // ── Text ──────────────────────────────
  private text(
    s: string,
    x: number,
    y: number,
    size: number,
    o: { weight?: number; color?: string; align?: CanvasTextAlign; alpha?: number } = {},
  ) {
    const g = this.g;
    g.save();
    g.font = font(o.weight ?? 900, size);
    g.textAlign = o.align ?? 'left';
    g.textBaseline = 'alphabetic';
    g.globalAlpha = o.alpha ?? 1;
    g.fillStyle = o.color ?? '#fff';
    g.shadowColor = 'rgba(0,0,0,.6)';
    g.shadowBlur = size * 0.3;
    g.shadowOffsetY = size * 0.03;
    g.fillText(s, x, y);
    g.restore();
  }
  private fit(s: string, w: number, from: number, to: number) {
    const b = block(s, { x: 0, y: 0, w }, from, to, 1, this.measure);
    return { s: b.lines[0] ?? '', size: b.size };
  }
  /**
   * The title at the start. With a long enough intro it takes the lyrics position, otherwise the
   * top left; portrait also keeps small text above the video throughout.
   */
  private title(t: number, live: number) {
    const { s, L, W, H, intro } = this,
      u = L.u,
      portrait = H >= W,
      k = settle((t - intro.from) / (800 * s.rate)),
      out = ease((intro.to - t) / (420 * s.rate)),
      alpha = live * Math.min(1, k * 1.4) * out;
    if (portrait) {
      const on =
        live *
        (intro.big
          ? ease((t - intro.to) / (500 * s.rate))
          : ease((t - intro.from) / (500 * s.rate)));
      if (on > 0) {
        const a = this.fit(s.title, W - 2 * L.m, 46 * u, 30 * u),
          b = this.fit(s.artist, W - 2 * L.m, 30 * u, 24 * u),
          y = this.L.band ? this.L.band.y - 74 * u : (W === H ? 62 : 150) * u;
        this.text(a.s, L.m, y, a.size, { alpha: on });
        this.text(b.s, L.m, y + 44 * u, b.size, { weight: 700, alpha: on * 0.78 });
      }
    }
    if (alpha <= 0 || (portrait && !intro.big)) return;
    const rise = (1 - k) * 26 * u;
    if (!intro.big) {
      const a = this.fit(s.title, W * 0.6, 54 * u, 36 * u),
        b = this.fit(s.artist, W * 0.6, 32 * u, 26 * u);
      this.text(a.s, L.m, 112 * u + rise, a.size, { alpha });
      this.text(b.s, L.m, 162 * u + rise, b.size, { weight: 700, alpha: alpha * 0.82 });
      return;
    }
    const side = !!L.side,
      left = side ? L.lyrics.x : L.m,
      w = side ? L.lyrics.w : portrait ? W - 2 * L.m : W * 0.8,
      a = block(
        s.title,
        { x: left, y: 0, w },
        (side ? 88 : portrait ? 104 : 108) * u,
        56 * u,
        2,
        this.measure,
        1.16,
      ),
      b = this.fit(s.artist, w, 44 * u, 30 * u);
    let y =
      (side
        ? (H - a.h - 46 * u) / 2
        : this.look.card
          ? this.lineupBottom() + 34 * u
          : L.lyrics.y + L.lyrics.h - a.h - 90 * u) + rise;
    for (const l of a.lines) {
      this.text(l, left, y + a.size * 0.94, a.size, { alpha });
      y += a.lead;
    }
    this.text(b.s, left, y + 46 * u, b.size, { weight: 700, alpha: alpha * 0.84 });
  }
  private lineupBottom() {
    return this.L.card.y + this.L.card.h;
  }

  // ── Singer cards ──────────────────────────────
  /** One person gets a full card; many people get one portrait per tile. Drawn once and kept. */
  private face(who: number[], w: number): HTMLCanvasElement {
    const W = Math.round(w),
      key = `${who.join()}@${W}`,
      had = this.faces.get(key);
    if (had) return had;
    const h = Math.round(W / CARD),
      c = surface(W, h),
      g = pen(c);
    this.faces.set(key, c);
    const p = this.s.singers[who[0]]?.profile;
    if (who.length === 1 && p) {
      drawCard(g, p, { x: 0, y: 0, w: W, h }, this.pics.cards[who[0]]);
      return c;
    }
    const cut = h * SLANT,
      n = who.length,
      step = (W + cut) / n,
      named = n <= 4;
    g.beginPath();
    g.roundRect(0, 0, W, h, 0.024 * W);
    g.clip();
    who.forEach((i, j) => {
      const x = j * step,
        right = j === n - 1 ? W + cut : x + step;
      g.save();
      g.beginPath();
      g.moveTo(j ? x : 0, 0);
      g.lineTo(right, 0);
      g.lineTo(right - cut, h);
      g.lineTo(j ? x - cut : 0, h);
      g.clip();
      const l = j ? x - cut : 0,
        r = j === n - 1 ? W : x + step;
      this.portrait(g, i, { x: l, y: 0, w: r - l, h }, named ? 0.42 : 0.5);
      if (named) {
        const v = g.createLinearGradient(0, h * 0.42, 0, h);
        v.addColorStop(0, 'rgba(0,0,0,0)');
        v.addColorStop(1, 'rgba(0,0,0,.78)');
        g.fillStyle = v;
        g.fillRect(x - cut, 0, step + cut, h);
        const room = step - cut - 0.02 * W,
          f = this.short(g, this.s.singers[i].name, room, h * 0.2, h * 0.14);
        g.fillStyle = '#fff';
        g.textAlign = 'center';
        g.textBaseline = 'alphabetic';
        g.fillText(f, x - cut + (step + (j ? 0 : cut * 0.4)) / 2, h * 0.92);
      }
      g.restore();
      if (j) {
        g.strokeStyle = 'rgba(0,0,0,.55)';
        g.lineWidth = Math.max(1.5, 0.006 * W);
        g.beginPath();
        g.moveTo(x, 0);
        g.lineTo(x - cut, h);
        g.stroke();
      }
    });
    return c;
  }
  private short(g: G, s: string, room: number, from: number, to: number) {
    let size = from;
    const w = (x: string) => {
      g.font = font(900, size);
      return g.measureText(x).width;
    };
    while (w(s) > room && size > to) size *= 0.94;
    let x = s;
    while (x && w(x === s ? x : `${x}…`) > room) x = [...x].slice(0, -1).join('');
    return x === s ? s : `${x}…`;
  }
  /** Portrait; the first character of the name when there is no picture. */
  private portrait(g: G, i: number, b: Box, mid = 0.5) {
    const { profile, name } = this.s.singers[i],
      c = tones(profile?.card.color),
      pic = this.pics.cards[i]?.avatar;
    g.fillStyle = c.base;
    g.fillRect(b.x, b.y, b.w, b.h);
    if (pic) {
      cover(g, pic, b);
      return;
    }
    g.fillStyle = c.ink;
    g.font = font(900, Math.min(b.h * 0.56, b.w * 0.5));
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.fillText([...name.trim()][0]?.toUpperCase() ?? '?', b.x + b.w / 2, b.y + b.h * mid);
  }
  private slanted(g: G, b: Box) {
    const c = b.h * SLANT;
    g.beginPath();
    g.moveTo(b.x + c, b.y);
    g.lineTo(b.x + b.w, b.y);
    g.lineTo(b.x + b.w - c, b.y + b.h);
    g.lineTo(b.x, b.y + b.h);
    g.closePath();
  }
  private card(t: number, live: number) {
    const { s, L, g, cards } = this,
      c = L.card,
      u = L.u,
      now = shownAt(cards.cards, t, s.rate);
    if (now && cards.mode === 'group') this.row(t, now.k, now.alpha * live);
    else if (now) {
      const k = settle(now.k),
        f = this.face(now.who, c.w),
        x = Math.round(c.x),
        y = Math.round(c.y),
        cut = c.h * SLANT,
        edge = (c.w + cut) * k;
      g.save();
      g.globalAlpha = now.alpha * live;
      g.shadowColor = 'rgba(0,0,0,.45)';
      g.shadowBlur = 26 * u;
      g.shadowOffsetY = 6 * u;
      if (now.over) {
        g.drawImage(this.face(now.over, c.w), x, y);
        g.shadowColor = 'transparent';
      }
      if (k < 1) {
        g.beginPath();
        g.moveTo(x - 40 * u, y - 40 * u);
        g.lineTo(x + edge, y - 40 * u);
        g.lineTo(x + edge - cut, y + c.h + 40 * u);
        g.lineTo(x - 40 * u, y + c.h + 40 * u);
        g.clip();
      }
      g.drawImage(f, x, y);
      g.restore();
      if (now.over || k < 1) {
        /* A bright line along the slanted edge that sweeps across with the new card */
        const a = (1 - k) * now.alpha * live;
        if (edge < c.w + cut && a > 0.01) {
          g.save();
          g.beginPath();
          g.rect(x, y, c.w, c.h);
          g.clip();
          g.globalAlpha = a;
          g.strokeStyle = '#fff';
          g.lineWidth = 5 * u;
          g.beginPath();
          g.moveTo(x + edge, y);
          g.lineTo(x + edge - cut, y + c.h);
          g.stroke();
          g.restore();
        }
      }
      // The line underneath is this person's color in the lyrics
      if (now.who.length === 1) {
        g.save();
        g.globalAlpha = now.alpha * live;
        g.fillStyle = this.colors[s.mode === 'solo' ? 'a' : s.singers[now.who[0]].part];
        if (s.mode === 'relay') {
          g.beginPath();
          g.roundRect(x, y + c.h + 8 * u, c.w * k, 6 * u, 3 * u);
          g.fill();
        }
        g.restore();
      }
      const i = now.who.length === 1 ? now.who[0] : -1,
        v = this.look.score && i >= 0 ? scoreAt(this.marks[i], t, s.rate) : null;
      if (v !== null)
        this.text(v.toFixed(1), x + c.w + 26 * u, y + c.h * 0.42, 50 * u, {
          alpha: now.alpha * live * ease(now.k),
        });
    }
    const n = shownAt(cards.next, t, s.rate);
    if (!n) return;
    const a = n.alpha * ease(n.k) * live,
      h = c.h * 0.46,
      x = c.x + c.w + 24 * u + (1 - settle(n.k)) * 30 * u,
      y = c.y + c.h - h,
      w = h * (n.who.length > 1 ? 1.75 : 1.24),
      slot: Box = { x, y, w, h };
    g.save();
    g.globalAlpha = a;
    this.slanted(g, slot);
    g.shadowColor = 'rgba(0,0,0,.5)';
    g.shadowBlur = 18 * u;
    g.fillStyle = '#111';
    g.fill();
    g.shadowColor = 'transparent';
    g.clip();
    if (n.who.length > 1)
      n.who
        .slice(0, 4)
        .forEach((i, j, all) =>
          this.portrait(g, i, { x: x + (w / all.length) * j, y, w: w / all.length + 1, h }),
        );
    else this.portrait(g, n.who[0], slot);
    g.restore();
    const room = Math.min(L.right - (x + w + 14 * u), 360 * u),
      label = this.fit(
        n.who.length > 1 ? s.words.together : s.singers[n.who[0]].name,
        room,
        h * 0.5,
        h * 0.34,
      );
    this.text(s.words.next, x + w + 14 * u, y + h * 0.36, h * 0.3, { weight: 700, alpha: a * 0.8 });
    this.text(label.s, x + w + 12 * u, y + h * 0.9, label.size, { alpha: a });
  }
  /** Singing together: one small tile per person, dimmer for those not singing. */
  private row(t: number, enter: number, alpha: number) {
    const { s, L, g } = this,
      { cols } = L,
      u = L.u,
      n = s.singers.length,
      h = L.card.h * 0.72,
      w = h * 1.24,
      most = (L.right - L.card.x) / Math.min(n, cols),
      names = s.singers.map((x) => this.fit(x.name, most - w - 40 * u, h * 0.4, h * 0.26)),
      rows = Math.ceil(n / cols),
      y0 = L.card.y + L.card.h - rows * h - (rows - 1) * 22 * u;
    // Arranged by name length, at most `cols` people per row
    const wide = names.map(
        (x) => w + 14 * u + Math.max(this.measure(x.s, x.size), this.look.score ? h * 1.1 : 0),
      ),
      xs = names.map(
        (_, i) => L.card.x + wide.slice(i - (i % cols), i).reduce((a, b) => a + b + 52 * u, 0),
      );
    s.singers.forEach((x, i) => {
      const k = settle(enter * 1.4 - i * 0.12),
        on = singingAt(s.prep, x.sings, t) || !s.prep.lines.length ? 1 : 0.5,
        b: Box = { x: xs[i] + (1 - k) * 30 * u, y: y0 + Math.floor(i / cols) * (h + 22 * u), w, h },
        a = alpha * k * (this.solo ? 1 : on),
        tx = b.x + w + 14 * u,
        v = this.look.score ? scoreAt(this.marks[i], t, s.rate) : null,
        name = names[i];
      g.save();
      g.globalAlpha = alpha * k;
      this.slanted(g, b);
      g.shadowColor = 'rgba(0,0,0,.5)';
      g.shadowBlur = 18 * u;
      g.fillStyle = '#111';
      g.fill();
      g.shadowColor = 'transparent';
      g.clip();
      g.globalAlpha = a;
      this.portrait(g, i, b);
      g.restore();
      if (!this.solo) {
        g.save();
        g.globalAlpha = a;
        g.strokeStyle = this.colors[x.part];
        g.lineWidth = 5 * u;
        g.beginPath();
        g.moveTo(b.x + 2 * u, b.y + h + 7 * u);
        g.lineTo(b.x + w - h * SLANT - 2 * u, b.y + h + 7 * u);
        g.stroke();
        g.restore();
      }
      this.text(name.s, tx, v === null ? b.y + h * 0.64 : b.y + h * 0.42, name.size, { alpha: a });
      if (v !== null) this.text(v.toFixed(1), tx, b.y + h * 0.9, h * 0.42, { alpha: a });
    });
  }

  // ── Ending ──────────────────────────────
  private finale(t: number, k: number) {
    const { s, g, W, H, L } = this,
      u = L.u,
      portrait = H >= W,
      even = H === W,
      at = (i: number) => settle((t - this.tail - 160 * s.rate - i * 70 * s.rate) / (700 * s.rate)),
      n = s.singers.length,
      scored = s.singers.map((x) => x.perf.score),
      totals = scored.flatMap((x) => (x ? [x.total] : [])),
      average =
        s.mode === 'relay' && totals.length > 1
          ? totals.reduce((a, b) => a + b, 0) / totals.length
          : null;
    g.fillStyle = `rgba(4,4,6,${0.8 * k})`;
    g.fillRect(0, 0, W, H);
    const left = portrait ? L.m : 0.075 * W,
      tw = portrait ? W - 2 * L.m : 0.4 * W,
      head = block(
        s.title,
        { x: left, y: 0, w: tw },
        (even ? 72 : portrait ? 92 : 88) * u,
        48 * u,
        even ? 2 : 3,
        this.measure,
        1.16,
      ),
      who = this.fit(s.artist, tw, 40 * u, 28 * u);
    // One row of results: singer card, rank, score. With many people, split into two columns and
    // shrink
    const cols = portrait ? (n > (even ? 2 : 6) ? 2 : 1) : n > 4 ? 2 : 1,
      rows = Math.ceil(n / cols),
      area: Box = portrait
        ? { x: L.m, y: 0, w: W - 2 * L.m, h: 0 }
        : { x: cols > 1 ? 0.47 * W : 0.53 * W, y: 0, w: cols > 1 ? 0.465 * W : 0.4 * W, h: 0 },
      gap = (portrait ? 30 : 26) * u,
      cell = (area.w - (cols - 1) * gap) / cols,
      stacked = cols > 1,
      big = n === 1;
    const cw = big ? Math.min(cell, 640 * u) : stacked ? cell : Math.min(cell * 0.6, 520 * u),
      ch = cw / CARD,
      under = big ? 190 * u : stacked ? 64 * u : 0,
      rh = ch + under,
      listH = rows * rh + (rows - 1) * gap,
      headH = head.h + 62 * u + (average === null ? 0 : 150 * u);
    const space = (even ? 44 : 80) * u,
      /* Shrink the whole list when it does not fit in a square */
      zoom = even ? Math.min(1, (0.9 * H - headH - space) / listH) : 1,
      top = even
        ? Math.max(0.05 * H, (H - headH - space - listH * zoom) / 2)
        : portrait
          ? Math.max(0.1 * H, (0.86 * H - headH - space - listH) / 2 + 0.04 * H)
          : (H - headH) / 2,
      listY = portrait ? top + headH + space : (H - listH) / 2;
    let y = top + (1 - at(0)) * 24 * u;
    const a0 = Math.min(1, at(0) * 1.2);
    for (const l of head.lines) {
      this.text(l, left, y + head.size * 0.94, head.size, { alpha: a0 });
      y += head.lead;
    }
    this.text(who.s, left, y + 44 * u, who.size, { weight: 700, alpha: a0 * 0.8 });
    y += 62 * u;
    if (average !== null) {
      this.text(s.words.average, left, y + 62 * u, 28 * u, { weight: 700, alpha: at(1) * 0.8 });
      this.text(average.toFixed(2), left, y + 138 * u, 76 * u, { alpha: at(1) });
    }
    g.save();
    g.translate(area.x, listY);
    g.scale(zoom, zoom);
    g.translate(-area.x, -listY);
    s.singers.forEach((_, i) => {
      const e = at(i + 1),
        x = area.x + (i % cols) * (cell + gap) + (1 - e) * 40 * u,
        cy = listY + Math.floor(i / cols) * (rh + gap),
        sc = scored[i];
      if (e <= 0) return;
      g.save();
      g.globalAlpha = Math.min(1, e * 1.2);
      g.drawImage(this.face([i], cw), Math.round(x), Math.round(cy));
      g.restore();
      if (!sc) return;
      const total = sc.total.toFixed(2),
        rank = rankText(sc.rank),
        alpha = Math.min(1, e * 1.2),
        color = rankColor(sc.rank),
        pic = picture(s.ui.draw?.ranks[sc.rank]),
        /** Rank; draws the image when the skin has one. Returns the width */
        mark = (x: number, y: number, size: number, right = false) => {
          if (!pic) {
            this.text(rank, x, y, size, { color, alpha, align: right ? 'right' : 'left' });
            return this.measure(rank, size);
          }
          const b = within(pic, size * 3, size * 1.24);
          g.save();
          g.globalAlpha = alpha;
          g.drawImage(pic, right ? x - b.w : x, y - size * 0.36 - b.h / 2, b.w, b.h);
          g.restore();
          return b.w;
        };
      if (big) {
        const size = 150 * u,
          y1 = cy + ch + 160 * u;
        const rw = mark(x, y1, size * 0.86);
        this.text(total, x + rw + 30 * u, y1, size, { alpha });
      } else if (stacked) {
        const y1 = cy + ch + 48 * u;
        mark(x + 4 * u, y1, 38 * u);
        this.text(total, x + cw, y1, 42 * u, { alpha, align: 'right' });
      } else {
        const right = area.x + cell + (1 - e) * 40 * u,
          mid = cy + ch / 2,
          size = Math.min(74 * u, (cell - cw - 24 * u) / 2.6);
        this.text(total, right, mid + size * 0.62, size, { alpha, align: 'right' });
        mark(right, mid - size * 0.42, size * 0.56, true);
      }
    });
    g.restore();
  }
  dispose() {
    this.lyrics.dispose();
    for (const c of [
      this.lyricBox,
      this.laneBox,
      this.bandBox,
      this.still,
      ...this.tiny,
      ...this.faces.values(),
    ])
      if (c) c.width = c.height = 0;
    this.faces.clear();
  }
}
