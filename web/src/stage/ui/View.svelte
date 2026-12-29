<script lang="ts">
  import { Eye, FastForward, Mic } from '@lucide/svelte';
  import { singerColors } from '../render/colors';
  import { onMount, untrack } from 'svelte';
  import type { Judge, Part } from '@/lib/api/types';
  import { go } from '@/app/router.svelte';
  import { t } from '@/lib/i18n';
  import { isOnline, rtc } from '@/lib/rtc';
  import CallStrip from '@/lib/rtc/CallStrip.svelte';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { skin } from '@/lib/state/skin.svelte';
  import { preload } from '@/lib/skin/pictures';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { trial } from '@/lib/state/trial';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { keyText } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { inviteUrl } from '@/pages/room/invite';
  import { interlude, skippable, type Rest, lineAt } from '../chart/prepare';
  import { stageIn, stageOut } from '@/lib/ui/motion';
  import { stageBack } from '@/app/stage-back.svelte';
  import { previewer } from '@/pages/songs/preview.svelte';
  import { LaneView } from '../render/lane';
  import { LyricsView } from '../render/lyrics';
  import { Perf } from '../render/perf';
  import { canvasScale, Governor } from '../render/quality';
  import { fontStack, loadFonts } from '../render/text';
  import { Stage } from '../stage.svelte';
  import Backdrop from './Backdrop.svelte';
  import Elsewhere, { tells } from './Elsewhere.svelte';
  import Dock, { type Panel } from './Dock.svelte';
  import Idle from './Idle.svelte';
  import Lobby from './Lobby.svelte';
  import RoomSheet from './RoomSheet.svelte';
  import Board from './Board.svelte';
  import RoundResult, { type Round } from './RoundResult.svelte';
  import WatchBar from './WatchBar.svelte';
  import Invite from '@/pages/room/Invite.svelte';
  import { alignOf, resolve, type ItemId, type Layout } from './layout';
  import LayoutEditor from './LayoutEditor.svelte';
  import MicSheet from './MicSheet.svelte';
  import { picker } from '@/app/lyrics/picker.svelte';
  import { queue } from '@/app/queue/state.svelte';
  import Cast from '@/pages/remote/Singers.svelte';
  import Songs from './Songs.svelte';
  import { SHOWN, type Track } from '../chart/hits';
  import Techniques, { type Tally } from './Techniques.svelte';
  import { DockTimer, zone } from './dock';
  import { isDir, move, nudge } from './nav';
  import Notices from './Notices.svelte';
  import Reactions from './Reactions.svelte';
  import Ready from './Ready.svelte';
  import RelayPlate from './RelayPlate.svelte';
  import Result from './Result.svelte';
  import TurnCue from '@/pages/remote/TurnCue.svelte';
  import Singers from './Singers.svelte';
  import StaticLyrics from './StaticLyrics.svelte';

  const mock = import.meta.env.MODE === 'mock',
    query = new URLSearchParams(location.search),
    stage = new Stage({ mics: !mock || query.has('mic') }),
    HIDE_MS = 3000,
    INFO_MS = 9000;
  let root = $state<HTMLElement>(),
    laneEl = $state<HTMLCanvasElement>(),
    lyricEl = $state<HTMLCanvasElement>(),
    W = $state(innerWidth),
    H = $state(innerHeight),
    shown = $state(false),
    castOpen = $state(false),
    panel = $state<Panel>(null),
    micOpen = $state(false),
    songsOpen = $state(false),
    inviteOpen = $state(false),
    roomOpen = $state(false),
    leaving = $state(false),
    wordless = $state(false),
    editing = $state(false),
    full = $state(false),
    loopFrom = $state<number | null>(null),
    now = $state<Part | null>(null),
    gap = $state<{ intro: boolean; left: number } | null>(null),
    rest = $state.raw<Rest | null>(null),
    tally = $state.raw<Tally[]>([]),
    dockH = $state(0),
    fonts = $state(0),
    edited = $state.raw<Layout | null>(null),
    fresh = $state(true),
    lineText = $state('');
  let staticEl = $state<HTMLElement>();
  let hideAt = 0,
    last = 0,
    tone = 0;
  const perf = new Perf(),
    governor = new Governor();
  let level = $state(0),
    video = $state(false);
  let lane = $state.raw<LaneView | null>(null),
    lyrics = $state.raw<LyricsView | null>(null);
  /**
   * When singing together there is a live ranking on the left. It does not fit on portrait screens,
   * so singers instead see their place under the score.
   */
  const boarded = $derived(
    stage.together && stage.scored && stage.singers.length > 1 && (!(H > W) || stage.watching),
  );
  const phase = $derived(room.room?.phase ?? 'idle'),
    song = $derived(room.current?.song ?? room.next?.song ?? null),
    /** The look after the skin is applied; `stage` is still your own setting */
    ui = $derived(skin.look),
    portrait = $derived(H > W),
    laneable = $derived(stage.scored && !!(stage.prep?.notes.length || stage.prep?.said.length)),
    lyricLayout = $derived(
      ui.lyrics.layout === 'on_pitch' && stage.prep && !laneable
        ? ('karaoke' as const)
        : ui.lyrics.layout,
    ),
    words = $derived(stage.prep?.text ?? null),
    shape = $derived({
      portrait,
      layout: lyricLayout,
      laneHeight: ui.pitch.height,
      raise: video && ui.stage.subtitles === 'raise',
      board: boarded,
    }),
    layout = $derived(edited ?? resolve(ui.stage.items, shape)),
    wordsOn = $derived(layout.lyrics.visible && (!song?.hide_lyrics || !!edited));
  const scale = $derived(
      Math.min(3, Math.max(1, Math.min(W / 1500, H / 860))) *
        { compact: 0.92, normal: 1, large: 1.25 }[ui.theme.density],
    ),
    singing = $derived(phase === 'singing'),
    solo = $derived(stage.singers.length < 2),
    calling = $derived(
      isOnline(room.room) && !stage.together && (rtc.use.call || rtc.peers.length > 0),
    ),
    colors = $derived(singerColors(ui.theme.colors, stage.singers.length)),
    /**
     * When a song has no parts, lyrics and notes belong to everyone, so no particular singer's
     * color is used
     */
    joint = $derived(solo || (stage.prep?.parts.length ?? 0) < 2),
    lyricColors = $derived(joint && !solo ? { ...colors, a: colors.all } : colors);
  /**
   * Singing together in an online room: waiting room, watching and results use their own screens.
   */
  const together = $derived(stage.together);
  /**
   * Result screen for singing together. A snapshot is kept, so it is not replaced when the room
   * moves to the next song while you are still looking or listening to the ensemble.
   */
  let round = $state.raw<Round | null>(null),
    early = $state(false),
    report = $state<{ busy(): boolean }>();
  $effect(() => {
    const r = room.room,
      results = stage.results,
      p = phase;
    if (!together || !r) {
      untrack(() => {
        round = null;
        early = false;
      });
      return;
    }
    const tonight = r.tonight,
      item = r.current;
    untrack(() => {
      if (p === 'result' && item) {
        if (!early)
          round = {
            item: round?.item ?? item,
            results: results ?? round?.results ?? null,
            tonight,
            round: r.round,
            until: round?.until ?? performance.now() + Math.max(r.party.show_result_ms, 20_000),
          };
        return;
      }
      early = false;
      if (p === 'singing' || !report?.busy()) round = null;
    });
  });
  function backToLobby() {
    if (phase === 'result') {
      early = true;
      room.send({ type: 'dismiss_result' });
    }
    round = null;
  }
  /**
   * While watching there is always one row at the bottom, and the toolbar is opened with "More".
   */
  const watching = $derived(stage.watching && singing);
  const dock = $derived(singing && !editing && (shown || panel !== null)),
    laneOn = $derived(layout.lane.visible && ui.pitch.style !== 'off' && laneable),
    info = $derived(editing || dock || fresh || !ui.stage.clean_video),
    lift = $derived(
      (dock || watching) && lyricLayout !== 'scroll'
        ? Math.max(0, dockH + 24 - H * (1 - layout.lyrics.y - layout.lyrics.h))
        : 0,
    );
  const url = $derived(
      room.room
        ? inviteUrl(room.room, session.info, location).url.replace(/^https?:\/\/|\/r\/.*/g, '')
        : '',
    ),
    nearEnd = $derived(!!song && singing && stage.pos > song.duration_ms - 20000 && !!room.next);
  /**
   * When singing a relay with your own phone, you need a reminder of your turn. On a TV or computer
   * the singer card is enough.
   */
  const mine = $derived(
    stage.relay && matchMedia('(pointer: coarse)').matches
      ? (stage.singers.find((s) => s.profile && s.profile.id === session.me?.profile.id)
          ?.scorePart ?? null)
      : null,
  );
  const css = (id: ItemId) => {
    const v = layout[id];
    return `left:${v.x * 100}%;top:${v.y * 100}%;width:${v.w * 100}%;height:${v.h * 100}%`;
  };

  // The music from song selection stays under the preparation screen and is removed only when
  // singing starts.
  $effect(() =>
    previewer.staged(phase, room.current?.song.id, room.transport?.key ?? room.current?.key),
  );
  // The skin's sound effects. Other screens in the same room get here too, so only the main one
  // makes sound.
  $effect(() => {
    if (stage.role !== 'mirror' && phase === 'ready') untrack(() => sound.play('start'));
  });
  // ---- Control bar visibility ----
  function wake(ms = HIDE_MS) {
    shown = true;
    hideAt = performance.now() + ms;
  }
  /**
   * Mouse: shown only when moved to the bottom of the screen, hidden on leaving. Keyboard, touch
   * and gamepad use the time from wake.
   */
  const pointer = new DockTimer();
  function hover(e: PointerEvent) {
    if (
      !singing ||
      editing ||
      (watching && !dock) ||
      e.pointerType !== 'mouse' ||
      Math.abs(e.movementX) + Math.abs(e.movementY) <= 1
    )
      return;
    const ms = pointer.move(
      e.clientY >= H - zone(H, dock ? dockH : 0) ||
        !!(e.target as Element).closest?.('.dock, .pop'),
    );
    if (ms !== null) wake(ms);
  }
  $effect(() => {
    if (!shown) return;
    const id = setInterval(() => {
      const a = document.activeElement;
      if (
        panel ||
        micOpen ||
        songsOpen ||
        leaving ||
        !room.transport?.playing ||
        (a instanceof HTMLElement && a.closest('.dock') && a.matches(':focus-visible'))
      ) {
        hideAt = Math.max(hideAt, performance.now() + 100);
        return;
      }
      if (performance.now() > hideAt) shown = false;
    }, 60);
    return () => clearInterval(id);
  });
  $effect(() => {
    if (singing) {
      fresh = true;
      if (!untrack(() => stage.watching)) wake(2500);
      const id = setTimeout(() => (fresh = false), INFO_MS);
      return () => clearTimeout(id);
    }
    panel = null;
    loopFrom = null;
    editing = false;
  });
  $effect(() => {
    if (singing && !watching && room.transport?.playing === false) wake();
  });
  // Songs without lyrics: explain in the lyrics position for the first 10 seconds, so it does not
  // look broken.
  $effect(() => {
    if (!singing || !stage.noChart) {
      wordless = false;
      return;
    }
    wordless = true;
    const id = setTimeout(() => (wordless = false), 10_000);
    return () => clearTimeout(id);
  });
  // The video may already have subtitles. Ask once on first playback; change it later under
  // "Appearance".
  const ASKED = 'kara_subtitles_asked';
  let subsAsked = $state(
    (() => {
      try {
        return !!localStorage.getItem(ASKED);
      } catch {
        return true;
      }
    })(),
  );
  /**
   * The sound is on the host: normally explained at the very bottom of the screen, and moved into
   * the toolbar when that appears, never blocking the lyrics.
   */
  const told = $derived(tells() && !editing);
  const askSubs = $derived(
    singing &&
      video &&
      !subsAsked &&
      ui.stage.subtitles === 'keep' &&
      stage.role !== 'mirror' &&
      !!stage.prep?.lines.length,
  );
  $effect(() => {
    if (askSubs) untrack(() => wake(12_000));
  });
  function answerSubs(v: 'keep' | 'dim' | 'raise') {
    subsAsked = true;
    try {
      localStorage.setItem(ASKED, '1');
    } catch {
      /* Private browsing */
    }
    if (v !== ui.stage.subtitles) {
      ui.stage.subtitles = v;
      prefs.save();
    }
    wake();
  }
  // The phone changed key or speed: say so when the control bar is not shown.
  let tuned: { id: string; key: number; rate: number } | null = null;
  $effect(() => {
    const x = room.current,
      tr = room.transport;
    if (!x || !tr || !singing) {
      tuned = null;
      return;
    }
    const next = { id: x.id, key: tr.key, rate: tr.rate };
    untrack(() => {
      const was = tuned;
      tuned = next;
      if (!was || was.id !== next.id || dock) return;
      if (was.key !== next.key)
        stage.notice(
          'tune',
          next.key ? t('stage.changed.key', { k: keyText(next.key) }) : keyText(0),
        );
      else if (was.rate !== next.rate)
        stage.notice('tune', t('stage.changed.rate', { n: Math.round(next.rate * 100) }));
    });
  });
  // Anything in the call that needs action (audio blocked, muted, asked to turn the microphone on)
  // must have a visible button.
  $effect(() => {
    if (singing && (rtc.blocked || rtc.silenced || rtc.asked)) wake(6000);
  });
  // ---- Canvas ----
  $effect(() => {
    if (!laneEl) return;
    const v = new LaneView(laneEl);
    lane = v;
    return () => {
      if (untrack(() => lane) === v) lane = null;
    };
  });
  $effect(() => {
    if (!lyricEl) return;
    const v = new LyricsView(lyricEl);
    lyrics = v;
    return () => {
      v.dispose();
      if (untrack(() => lyrics) === v) lyrics = null;
    };
  });
  const dpr = $derived.by(() => {
    void W;
    return Math.min(2, devicePixelRatio || 1) * canvasScale(level);
  });
  $effect(() => {
    void room.current?.id;
    if (governor.relax()) level = governor.level;
  });
  $effect(() => {
    const b = layout.lane;
    lane?.resize(W * b.w, H * b.h, dpr);
  });
  $effect(() => {
    const b = layout.lyrics;
    lyrics?.resize(W * b.w, H * b.h, dpr);
  });
  $effect(() => {
    const p = stage.prep,
      s = song;
    const font = ui.theme.font;
    if (p && s) void loadFonts(p.chart.lines, s.lang, font).then(() => fonts++);
  });
  $effect(() => {
    void preload([...Object.values(ui.draw.judges), ...Object.values(ui.draw.ranks)]);
  });
  $effect(() => {
    void fonts;
    lyrics?.set(stage.prep, {
      prefs: { ...$state.snapshot(ui.lyrics), layout: lyricLayout },
      colors: lyricColors,
      solo: joint,
      portrait,
      lang: song?.lang ?? 'unknown',
      font: ui.theme.font,
      draw: ui.draw,
    });
  });
  $effect(() => {
    lane?.set(stage.prep, stage.tracks, {
      prefs: $state.snapshot(ui.pitch),
      colors,
      solo: joint || together,
      crowd: watching,
      stack: fontStack(song?.lang ?? 'unknown', ui.theme.font),
      words: lyricLayout === 'on_pitch' && !song?.hide_lyrics,
      scale: Math.max(1, Math.min(3, H / 900, W / 1000)) * (portrait ? 1.1 : 1),
      judges: J,
      still: ui.theme.reduce_motion,
      draw: ui.draw,
    });
  });
  const J = Object.fromEntries(
    (['perfect', 'great', 'good', 'miss'] as const).map((k) => [k, t(`stage.judge.${k}`)]),
  ) as Record<Judge, string>;
  stage.onjudge = (part, judge) => lane?.judged(part, judge);
  $effect(() => {
    const p = stage.practice;
    lane?.setGhost(p?.take?.trail ?? []);
  });

  onMount(() => {
    let raf = requestAnimationFrame(function frame(at) {
      raf = requestAnimationFrame(frame);
      const gap = at - last,
        dt = Math.min(100, gap);
      last = at;
      if (!document.hidden && governor.frame(gap, singing && stage.st.status === 'ready'))
        level = governor.level;
      const a = performance.now(),
        pos = stage.tick();
      if (singing) {
        lane?.draw(pos, dt);
        lyrics?.draw(pos, dt, stage.rate, ui.theme.reduce_motion);
        if (at - tone > 200) {
          tone = at;
          side(pos);
        }
      }
      perf.add(at, performance.now() - a);
    });
    const size = () => {
        W = innerWidth;
        H = innerHeight;
      },
      fs = () => (full = !!document.fullscreenElement);
    addEventListener('resize', size);
    document.addEventListener('fullscreenchange', fs);
    (window as unknown as Record<string, unknown>).__stage = {
      stage,
      room,
      perf: () => perf.read(),
      reset: () => perf.reset(),
      level: () => level,
    };
    let off: (() => void) | undefined,
      gone = false;
    if (mock && !query.has('mic'))
      void import('../demo/sim').then((m) => {
        if (!gone) off = m.attach(stage);
      });
    return () => {
      gone = true;
      off?.();
      cancelAnimationFrame(raf);
      removeEventListener('resize', size);
      document.removeEventListener('fullscreenchange', fs);
      stage.dispose();
      delete (window as unknown as Record<string, unknown>).__stage;
    };
  });
  /**
   * Technique counts go on the left; when the online room ranking is already there, they go on the
   * right. With a horizontal row on the right, the skip intro button must move up.
   */
  const tallyLeft = $derived(ui.pitch.technique_side === 'left' && !boarded),
    tallyRight = $derived(
      !!tally.length && !tallyLeft && !portrait && ui.pitch.technique_style !== 'badge',
    );
  /**
   * Current technique counts for each singer. In a relay there are many people on one team, so they
   * are added together.
   */
  function count(): Tally[] {
    const of = (l: Track[]) =>
        Object.fromEntries(
          SHOWN.map((k) => [
            k,
            l.reduce((a, x) => a + x.marks.filter((m) => m.kind === k).length, 0),
          ]),
        ) as Tally['n'],
      on = stage.tracks.filter((x) => stage.live[x.part]);
    return !on.length
      ? []
      : stage.relay || stage.tracks.length < 2
        ? [{ id: 'all', color: null, n: of(on) }]
        : on.map((x) => ({ id: x.part, color: colors[x.part], n: of([x]) }));
  }
  /**
   * State for which five times a second is enough: whose turn it is, how long the break has left,
   * lyrics for screen readers.
   */
  function side(pos: number) {
    const p = stage.prep;
    if (!p) {
      now = null;
      gap = null;
      rest = null;
      tally = [];
      return;
    }
    const r =
      song && !room.transport?.loop_ms ? skippable(p, pos, stage.rate, song.duration_ms) : null;
    if (r?.kind !== rest?.kind || r?.to !== rest?.to) rest = r;
    const c = ui.pitch.show_technique_count ? count() : [];
    if (JSON.stringify(c) !== JSON.stringify(tally)) tally = c;
    const i = lineAt(p, pos),
      l = i < 0 ? null : p.lines[i],
      part = l && l.start_ms - pos < 2500 ? l.part : null;
    if (part !== now) {
      now = part;
      rtc.setActivePart(part);
    }
    const g = interlude(p, pos),
      left = g ? Math.ceil((g.end - pos) / 1000 / stage.rate) : 0;
    if (g && left > 3 && g.end - g.start > 8000) {
      if (gap?.left !== left) gap = { intro: g.intro, left };
    } else if (gap) gap = null;
    const s = l && pos >= l.start_ms ? l.tokens.map((x) => x.text).join('') : '';
    if (s && s !== lineText) lineText = s;
  }

  // ---- Actions ----
  /**
   * When the host plays the sound, leaving this screen does not stop the song, so the user decides.
   * With another stage still open, or without control of this song, leave right away.
   */
  const held = $derived(stage.role === 'native'),
    others = $derived(
      !!room.room?.members.some((m) => m.connected && m.kind === 'stage' && m.id !== room.memberId),
    );
  /** Ask first while a song is being sung; choosing to pause leaves the song where it is. */
  const leave = () => {
    if (!singing || stage.role === 'mirror' || !room.transport?.playing || stage.problem)
      void quit();
    else if (!held) leaving = true;
    else if (others || !stage.adjust || stageBack.leave === 'keep') void quit(false);
    else if (stageBack.leave === 'pause') void quit();
    else leaving = true;
  };
  /**
   * Fade the sound out before leaving; back on the song selection page, the preview continues from
   * where singing stopped.
   */
  async function quit(pause = true) {
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    const s = room.current?.song;
    if (pause && singing && s && stage.role !== 'mirror') {
      previewer.resume(s.id, stage.pos);
      await stage.rest(180);
    }
    go('/');
  }
  function fullscreen() {
    const el = document.documentElement;
    if (document.fullscreenElement) void document.exitFullscreen();
    else void el.requestFullscreen?.({ navigationUI: 'hide' }).catch(() => {});
  }
  function loop() {
    const tr = room.transport;
    if (!tr) return;
    if (tr.loop_ms) {
      clearLoop();
      return;
    }
    if (loopFrom === null) {
      loopFrom = stage.pos;
      return;
    }
    const [a, b] = [loopFrom, stage.pos].sort((x, y) => x - y);
    if (b - a < 1000) return;
    room.send({ type: 'set_loop', loop_ms: [a, b] });
    loopFrom = null;
  }
  function skipRest() {
    if (rest) stage.seek(rest.to);
  }
  function clearLoop() {
    loopFrom = null;
    if (stage.practice) stage.stopPractice();
    else room.send({ type: 'set_loop', loop_ms: null });
  }
  // Entered through "Practice" on the song info page or result page: ?song=<id>&practice=<line id,
  // or 1 for the first line>.
  let drill = query.get('practice');
  $effect(() => {
    const p = stage.prep;
    if (
      !drill ||
      !p?.lines.length ||
      stage.simple ||
      (phase !== 'ready' && phase !== 'singing') ||
      room.current?.song.id !== query.get('song')
    )
      return;
    const i = p.lines.findIndex((l) => l.id === drill);
    drill = null;
    untrack(() => stage.practise(Math.max(0, i)));
  });
  function practice() {
    const p = stage.prep;
    if (!p) return;
    const i = lineAt(p, stage.pos);
    stage.practise(i < 0 ? p.lines.length - 1 : i);
  }
  function section(d: 1 | -1) {
    const s = song?.sections ?? [],
      at = stage.pos;
    const to =
      d > 0
        ? s.find((x) => x.start_ms > at + 300)?.start_ms
        : [...s].reverse().find((x) => x.start_ms < at - 2000)?.start_ms;
    if (to !== undefined) stage.seek(to);
    else if (d < 0) stage.seek(0);
  }
  /** Toggle the original vocals; remembers the volume before turning off. */
  let leadWas = 0.8;
  function toggleLead() {
    const tr = room.transport;
    if (!tr || !stage.tunable) return;
    const on = tr.mix.lead > 0.02;
    if (on) leadWas = tr.mix.lead;
    room.send({ type: 'set_mix', mix: { ...$state.snapshot(tr.mix), lead: on ? 0 : leadWas } });
  }
  const cycle = <T,>(l: readonly T[], v: T) => l[(l.indexOf(v) + 1) % l.length];
  /** The primary button of this screen; screens that are exiting do not count. */
  const main = () =>
    [...(root?.querySelectorAll<HTMLElement>('[data-primary] :is(button, a)') ?? [])].find(
      (x) => !x.closest('[inert]'),
    );
  function key(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || editing) {
      if (editing && e.key === 'Escape') editing = false;
      return;
    }
    const el = e.target as HTMLElement,
      dialog = [...document.querySelectorAll<HTMLDialogElement>('dialog[open]')].at(-1),
      field = el.matches?.(
        'input:not([type=range]):not([type=checkbox]):not([type=radio]), textarea, select',
      );
    if (
      field &&
      e.key !== 'Escape' &&
      !(dialog && el.tagName === 'INPUT' && (e.key === 'ArrowUp' || e.key === 'ArrowDown'))
    )
      return;
    if (locked && !(together && !singing) && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault();
      void stage.unlock();
      return;
    }
    if (e.key === 'Escape') {
      if (dialog) {
        if (!e.isTrusted) dialog.close();
        return;
      }
      if (panel) {
        panel = null;
        return;
      }
      if (singing) {
        shown = false;
        (document.activeElement as HTMLElement | null)?.blur();
      } else leave();
      e.preventDefault();
      return;
    }
    if (isDir(e.key)) {
      const within =
        dialog ??
        (singing
          ? dock
            ? root?.querySelector<HTMLElement>(panel && el.closest('.pop') ? '.pop' : '.dock')
            : null
          : root);
      if (within && (dialog || !singing || (dock && el.closest?.('.dock, .pop')))) {
        if (nudge(el, e.key) || move(within, e.key)) e.preventDefault();
        wake();
        return;
      }
      if (singing) {
        e.preventDefault();
        if (staticEl && !dock && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
          staticEl.scrollBy({
            top: (e.key === 'ArrowUp' ? -1 : 1) * staticEl.clientHeight * 0.4,
            behavior: ui.theme.reduce_motion ? 'auto' : 'smooth',
          });
          return;
        }
        wake();
        if (e.key === 'ArrowLeft' || e.key === 'ArrowRight')
          stage.seek(stage.pos + (e.key === 'ArrowLeft' ? -5000 : 5000));
        else
          requestAnimationFrame(() =>
            root?.querySelector<HTMLElement>('.dock [data-primary] button')?.focus(),
          );
      }
      return;
    }
    if (dialog) return;
    const onControl = !!el.closest?.('button, a, input, [role=button]');
    if (e.key === 'Enter' && !onControl) {
      const b = main();
      if (singing) {
        toggle();
        wake();
      } else b?.click();
      e.preventDefault();
      return;
    }
    if (e.key === ' ' && !(onControl && el.matches('input[type=checkbox], input[type=radio]'))) {
      e.preventDefault();
      if (singing) {
        toggle();
        wake();
      } else main()?.click();
      return;
    }
    if (e.key === 'f' || e.key === 'F') {
      fullscreen();
      return;
    }
    if (!singing || !room.transport) return;
    const tr = room.transport,
      k = e.key.toLowerCase();
    let did = true;
    if (('-_=+'.includes(k) && !stage.tunable) || ('rnas'.includes(k) && !stage.disrupt)) wake();
    else if (k === '-' || k === '_') room.send({ type: 'set_key', key: Math.max(-12, tr.key - 1) });
    else if (k === '=' || k === '+') room.send({ type: 'set_key', key: Math.min(12, tr.key + 1) });
    else if (k === '[' || k === 'pageup') section(-1);
    else if (k === ']' || k === 'pagedown') section(1);
    else if (k === 'r') room.send({ type: 'restart' });
    else if (k === 'n') room.send({ type: 'skip' });
    else if (k === 's') skipRest();
    else if (k === 'a') loop();
    else if (k === 'm') panel = panel === 'mix' ? null : 'mix';
    else if (k === 'k') panel = panel === 'key' ? null : 'key';
    else if (k === 'v') toggleLead();
    else if (k === ',' || k === '.') stage.nudge(k === ',' ? -100 : 100);
    else if (k === 'l') {
      if (skin.controls('lyrics', 'layout')) toast(t('skin.locked'));
      else {
        prefs.ui.lyrics.layout = cycle(['karaoke', 'scroll', 'on_pitch'], ui.lyrics.layout);
        prefs.save();
      }
    } else if (k === 'p') {
      if (skin.controls('pitch', 'style')) toast(t('skin.locked'));
      else {
        prefs.ui.pitch.style = cycle(['line', 'curve', 'dots', 'bars', 'off'], ui.pitch.style);
        prefs.save();
      }
    } else did = false;
    if (did) {
      e.preventDefault();
      wake();
    }
  }
  const toggle = () => {
      const on = room.transport?.playing;
      if (on ? stage.adjust : stage.play) room.send({ type: on ? 'pause' : 'play' });
    },
    locked = $derived(
      stage.st.locked && !!stage.engine && phase !== 'idle' && stage.engine.kind === 'browser',
    );
  /**
   * Tapping the screen: first bring up the control bar; while scrolling lyrics, tapping a line
   * jumps there.
   */
  function tap(e: PointerEvent) {
    if (
      !singing ||
      editing ||
      (watching && !dock) ||
      (e.target as HTMLElement).closest('.dock, .pop, button, a')
    )
      return;
    if (panel) {
      panel = null;
      return;
    }
    if (
      lyricLayout === 'scroll' &&
      !words &&
      (shown || e.pointerType === 'mouse') &&
      lyricEl &&
      !lift
    ) {
      const r = lyricEl.getBoundingClientRect(),
        l = e.clientY > r.top && e.clientY < r.bottom ? lyrics?.hit(e.clientY - r.top) : null;
      if (l) {
        stage.seek(l.start_ms - 200);
        wake();
        return;
      }
    }
    if (e.pointerType === 'mouse') return;
    if (shown) shown = false;
    else wake();
  }
  $effect(() => {
    if (dock || watching)
      requestAnimationFrame(() => {
        dockH = root?.querySelector(dock ? '.dock' : '.watch')?.getBoundingClientRect().height ?? 0;
      });
    void stage.practice;
    void askSubs;
    void told;
  });
  $effect(() => {
    if (!singing && phase && root) {
      void phase;
      const id = requestAnimationFrame(() => {
        if (document.activeElement === document.body)
          main()?.focus({ focusVisible: false } as FocusOptions);
      });
      return () => cancelAnimationFrame(id);
    }
  });
</script>

<svelte:window onkeydown={key} />

<main
  bind:this={root}
  style:--foot="{watching ? dockH : 0}px"
  data-skin="stage"
  data-phase={phase}
  class={['stage', { portrait, light: level > 0 }]}
  style:--scale={scale}
  style:--a={colors.a}
  onpointermove={hover}
  onpointerleave={() => {
    const ms = pointer.leave();
    if (ms !== null) wake(ms);
  }}
  onpointerup={tap}
  aria-label={t('stage.title')}
>
  <Backdrop
    {song}
    {stage}
    quiet={!singing}
    {level}
    lane={singing && laneOn ? layout.lane : null}
    words={wordsOn ? layout.lyrics.y : 1}
    bind:playing={video}
  />
  <Reactions items={stage.reactions} {level} words={singing && wordsOn ? layout.lyrics.y : null} />
  {#if !room.room}<div class="mid">
      <Empty
        title={room.refused === 'room_closed'
          ? t('room.closed_title')
          : room.refused === 'removed_from_room' || room.refused === 'left'
            ? t('room.removed_title')
            : room.refused
              ? t('common.cannot_connect')
              : t('common.loading')}
        hint={room.refused && room.refused !== 'left'
          ? t(`error.${room.refused as 'internal'}`)
          : undefined}
      >
        {#if room.refused}<Button onclick={leave}>{t('stage.leave')}</Button>{/if}
      </Empty>
    </div>
  {:else if together && round && !singing}<div
      class="screen"
      in:stageIn={{ delay: 260 }}
      out:stageOut
    >
      <RoundResult
        bind:this={report}
        {stage}
        {round}
        colors={singerColors(ui.theme.colors, round.item.singers.length)}
        onback={backToLobby}
        onleave={leave}
      />
    </div>
  {:else if together && !singing && !(phase === 'ready' && stage.problem)}<div
      class="screen"
      in:stageIn
      out:stageOut
    >
      <Lobby
        {stage}
        early={phase === 'result'}
        colors={singerColors(ui.theme.colors, 8)}
        onleave={leave}
        onmic={() => (micOpen = true)}
        onsongs={() => (songsOpen = true)}
        oninvite={() => (inviteOpen = true)}
        onroom={() => (roomOpen = true)}
      />
    </div>
  {:else if phase === 'idle'}<div class={['screen', { calling, told }]} in:stageIn out:stageOut>
      <Idle {stage} onleave={leave} />
    </div>
  {:else if stage.problem && phase !== 'result'}<div class="mid">
      <Empty
        title={t('stage.problem.title')}
        hint={stage.engine ? t('stage.problem.hint') : t('stage.problem.engine')}
      >
        <Button onclick={() => stage.retry()}>{t('common.retry')}</Button><span data-primary>
          <Button
            variant="primary"
            disabled={together && !stage.disrupt}
            onclick={() => room.send({ type: 'skip' })}
          >
            {t('common.skip')}
          </Button>
        </span><Button variant="ghost" onclick={leave}>{t('stage.leave')}</Button>
      </Empty>
    </div>
  {:else if phase === 'ready'}<div class={['screen', { calling, told }]} in:stageIn out:stageOut>
      <Ready
        {stage}
        onmic={() => (micOpen = true)}
        onsingers={() => (castOpen = true)}
        onleave={leave}
      />
    </div>
  {:else if phase === 'result'}<div
      class={['screen', { calling, told }]}
      in:stageIn={{ delay: 260 }}
      out:stageOut
    >
      <Result {stage} onleave={leave} />
    </div>
  {:else}<div class="screen play" out:stageOut={{ to: 1.06 }}>
      {#if laneOn || (editing && layout.lane.visible)}<canvas
          bind:this={laneEl}
          class="el"
          style={css('lane')}
          aria-hidden="true"
        ></canvas>{/if}
      {#if words}{#if wordsOn}<StaticLyrics
            lines={words}
            low={dock ? dockH + 16 : 0}
            bind:el={staticEl}
          />{/if}{:else if wordsOn}<canvas
          bind:this={lyricEl}
          class="el lyr"
          style={css('lyrics')}
          style:transform="translateY({-lift}px)"
          aria-hidden="true"
        ></canvas>{/if}
      {#if boarded && !editing}{const top = $derived(
          (laneOn ? layout.lane.y + layout.lane.h : 0.2) * H,
        )}{const space = $derived(
          (wordsOn && lyricLayout !== 'scroll' ? layout.lyrics.y * H - lift : H * 0.8) - top,
        )}{#if !lift || space >= H * 0.12}<div class="board" style:top="{top}px">
            <Board {stage} {colors} room={Math.max(H * 0.12, space)} />
          </div>{/if}{/if}
      <p class="sr" aria-live="off">{song?.hide_lyrics ? '' : lineText}</p>
      {#if layout.song.visible && song}<div
          data-skin="stage-song"
          class={['el', 'song', alignOf(layout.song), { gone: !info }]}
          style={css('song')}
        >
          <b class="cut">{song.title}</b><span class="cut">{song.artist}</span>
        </div>{/if}
      {#if watching && !editing}<div class="seat">
          <span>
            <Eye size={20} aria-hidden="true" />{t('together.watch_on')}
          </span>{#if room.self && room.self.kind !== 'viewer'}<Button
              pressed={!room.self.watching}
              onclick={() =>
                room.send({
                  type: 'set_member',
                  mic: null,
                  order: null,
                  latency_ms: null,
                  watching: !room.self!.watching,
                })}
            >
              {t(room.self.watching ? 'together.sing_next' : 'together.sing_queued')}
            </Button>{/if}
        </div>{:else if layout.singers.visible}<div
          class="el box"
          data-skin="singers"
          style={css('singers')}
        >
          {#if stage.relay}<RelayPlate
              {stage}
              {colors}
              align={alignOf(layout.singers)}
            />{:else}<Singers
              {stage}
              {now}
              place={together && portrait}
              align={alignOf(layout.singers)}
            />{/if}
        </div>{/if}
      {#if (layout.next.visible || (nearEnd && !editing)) && room.next}<div
          data-skin="next-song"
          class={['el', 'note', alignOf(layout.next)]}
          style={css('next')}
        >
          <span class="cut">{t('stage.up_next', { title: room.next.song.title })}</span>
        </div>{/if}
      {#if layout.code.visible}<div
          data-skin="room-code"
          class={['el', 'note', alignOf(layout.code)]}
          style={css('code')}
        >
          <span class="cut num">{t('stage.room', { url, code: room.room.code })}</span>
        </div>{/if}
      {#if layout.progress.visible && song && !dock}<div
          class="el prog"
          data-skin="progress"
          style={css('progress')}
        >
          <i style:transform="scaleX({Math.min(1, stage.pos / song.duration_ms)})"></i>
        </div>{/if}
      {#if gap && !stage.practice && !dock}<p class="rest num">
          {gap.intro ? t('stage.intro') : t('stage.interlude')}<b>{gap.left}</b>
        </p>{/if}
      {#if rest && stage.disrupt && !stage.practice && !editing && !words}<div
          class="jump"
          style:top="{Math.max(0.2, layout.lyrics.visible ? layout.lyrics.y : 0.7) * 100}%"
          style:transform="translateY(calc(-100% - 12px{tallyRight ? ' - var(--tv) * 1.8' : ''}))"
        >
          <Button onclick={skipRest}>
            <FastForward size={20} />{t(`common.skip_rest.${rest.kind}`)}
          </Button>
        </div>{/if}
      {#if !stage.practice && !editing}{const left = $derived(tallyLeft),
          /*
           * A vertical column goes only on the right: on the left it would cover sung notes and
           * scrolling lyrics.
           */
          aside = $derived(ui.pitch.technique_style === 'badge' && !portrait && !left),
          row = $derived(!!tally.length && !aside)}
        {const top = $derived(
            `${Math.max(0.2, layout.lyrics.visible ? layout.lyrics.y : 0.7) * 100}%`,
          ),
          /*
           * Stays in place when the toolbar appears; hidden when the lyrics move up so far that
           * they would hit it.
           */
          up = $derived(
            portrait && lyricLayout !== 'scroll'
              ? 'translateY(8px)'
              : 'translateY(calc(-100% - 12px))',
          )}
        {#if row && lift <= (boarded ? 0 : H * 0.07)}<div
            class={['edge', { left }]}
            style:top
            style:transform={up}
          >
            <Techniques list={tally} look={ui.pitch.technique_style} {left} />
          </div>{/if}
        {#if tally.length && aside}<div
            class="edge"
            style:top="{(layout.singers.y + layout.singers.h) * 100}%"
          >
            <Techniques list={tally} look="badge" column />
          </div>{/if}
      {/if}
      {#if wordless && stage.noChart && wordsOn}<p
          class="wordless"
          role="status"
          style:top="{(layout.lyrics.y + layout.lyrics.h * 0.5) * 100}%"
          style:transform="translate(-50%, calc(-50% - {lift}px))"
        >
          {t('stage.no_lyrics')}
        </p>{/if}
      {#if stage.practice}{const pr = $derived(stage.practice)}
        <p class="prac" role="status" style:top="{(portrait ? 0.158 : 0.115) * 100}%">
          <b>
            {pr.listen ? t('stage.practice.listen') : t('stage.practice.sing')}
          </b>{#if pr.take?.score}<span class="num">
              {t('stage.practice.score', { n: Math.round(pr.take.score.score) })}{t(
                'common.sep.comma',
              )}{t(`profile.result.tip.${pr.take.score.tip}`)}
            </span>{/if}
        </p>{/if}
      {#if stage.mute && !editing}<div class="ask" data-safe>
          <Button
            variant="primary"
            onclick={() => {
              if (stage.micDenied) micOpen = true;
              else void stage.unlock();
            }}
          >
            <Mic size={20} />{t(stage.micDenied ? 'stage.ready.mic_denied' : 'stage.ready.mic_on')}
          </Button>
        </div>{/if}
      {#if stage.st.status === 'loading' || stage.st.buffering}<p class="gap load" role="status">
          {stage.st.buffering ? t('stage.buffering') : t('common.loading')}
        </p>{/if}
      {#if watching && !dock && !editing}<WatchBar
          {stage}
          {colors}
          onmore={() => wake(6000)}
        />{/if}
      {#if dock}<Dock
          {stage}
          bind:panel
          onsongs={trial
            ? null
            : () => {
                panel = null;
                songsOpen = true;
              }}
          onsubs={askSubs ? answerSubs : null}
          {told}
          {full}
          {loopFrom}
          onfull={fullscreen}
          onleave={leave}
          onmic={() => {
            panel = null;
            micOpen = true;
          }}
          onsingers={!trial && stage.recastable && room.current && !queue.can.edit(room.current)
            ? () => {
                panel = null;
                castOpen = true;
              }
            : null}
          onwords={song && !trial
            ? () => {
                panel = null;
                picker.open(song!);
              }
            : undefined}
          onlead={toggleLead}
          onarrange={() => {
            panel = null;
            edited = layout;
            editing = true;
          }}
          onloop={loop}
          onclear={clearLoop}
          onpractice={practice}
        />{/if}
      {#if editing && edited}<LayoutEditor
          bind:layout={() => edited!, (v) => (edited = v)}
          {shape}
          onclose={() => (editing = false)}
        />{/if}
    </div>{/if}
  {#if singing && mine}<TurnCue
      turns={stage.turns}
      ms={stage.pos}
      rate={stage.rate}
      {mine}
      playing={!!room.transport?.playing}
      color={colors[mine]}
    />{/if}
  {#if calling && !singing}<div class="call"><CallStrip size={36} /></div>{/if}
  <Notices {stage} low={portrait} />
  {#if told && !dock && !(gap && portrait)}<div class="where"><Elsewhere /></div>{/if}
  {#if locked && !(together && phase !== 'singing')}<div class="lock" data-safe>
      <h1>{t('stage.unlock')}</h1>
      <p>{t('stage.unlock_hint')}</p>
      <Button variant="primary" onclick={() => void stage.unlock()}>{t('stage.unlock_go')}</Button>
    </div>{/if}
  {#if !room.online && !room.refused}<p class="off" role="status">{t('common.offline')}</p>{/if}
  <MicSheet {stage} bind:open={micOpen} /><Sheet bind:open={castOpen} title={t('remote.singers')}>
    <Cast onswap={stage.swap} />
  </Sheet><Songs bind:open={songsOpen} />
  {#if together && room.room}<Sheet bind:open={inviteOpen} title={t('together.invite')}>
      <div class="invite"><Invite room={room.room} /></div>
    </Sheet><RoomSheet bind:open={roomOpen} />{/if}
  <Sheet bind:open={leaving} title={t('stage.leave')} center>
    <p>{t(held ? 'stage.leave_native' : 'stage.leave_ask')}</p>
    {#snippet footer()}<Button variant="ghost" onclick={() => (leaving = false)}>
        {t('common.cancel')}
      </Button>{#if held}<Button onclick={() => quit(false)}>
          {t('stage.leave_keep')}
        </Button>{/if}<Button variant="primary" onclick={() => quit()}>
        {t(held ? 'stage.leave_pause' : 'stage.leave_go')}
      </Button>{/snippet}
  </Sheet>
</main>

<style>
  .where {
    position: absolute;
    left: 3%;
    right: 3%;
    bottom: 0;
    height: clamp(44px, 6vh, 60px);
    display: flex;
    align-items: center;
    max-width: 70%;
  }
  .portrait .where {
    max-width: none;
  }
  .screen.told {
    bottom: clamp(44px, 6vh, 60px);
  }
  /*
   * The stage scales text and controls to the screen size, so size variables are recomputed here
   * without changing global settings.
   */
  .stage {
    position: fixed;
    inset: 0;
    overflow: hidden;
    background: #000;
    user-select: none;
    -webkit-user-select: none;
    font-size: var(--t);
    --t-xs: calc(14px * var(--scale));
    --t-sm: calc(15px * var(--scale));
    --t: calc(16px * var(--scale));
    --t-lg: calc(20px * var(--scale));
    --t-xl: calc(28px * var(--scale));
    --t-2xl: calc(40px * var(--scale));
    --ctl: calc(44px * var(--scale));
    --tv: var(--t-lg);
  }
  :global(:where(.stage > :not(.bd))) {
    z-index: 1;
  }
  .stage :global(svg.lucide) {
    flex: none;
  }
  .stage :global(svg.lucide[width='24']) {
    width: calc(24px * var(--scale));
    height: calc(24px * var(--scale));
  }
  .stage :global(svg.lucide:is([width='18'], [width='20'])) {
    width: calc(20px * var(--scale));
    height: calc(20px * var(--scale));
  }
  .stage :global(svg.lucide[width='16']) {
    width: calc(16px * var(--scale));
    height: calc(16px * var(--scale));
  }
  .el {
    position: absolute;
  }
  canvas.el {
    pointer-events: none;
  }
  .lyr {
    transition: transform 0.28s var(--ease);
  }
  .light :global(.glass) {
    -webkit-backdrop-filter: none;
    backdrop-filter: none;
    background: rgb(14 14 17 / 0.92);
  }
  .song,
  .note,
  .box {
    container-type: size;
  }
  .song {
    transition: opacity 0.5s;
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.6);
  }
  .gone {
    opacity: 0;
  }
  .song b,
  .song span {
    display: block;
  }
  .song b {
    font-weight: 700;
    font-size: max(17px, 34cqh);
    line-height: 1.3;
  }
  .song span {
    font-size: max(14px, 24cqh);
    color: var(--ink-2);
    line-height: 1.4;
  }
  .center {
    text-align: center;
  }
  .right {
    text-align: right;
  }
  .note span {
    display: block;
    font-size: max(14px, 56cqh);
    font-weight: 700;
    line-height: 1.5;
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.6);
  }
  .prog {
    background: rgb(255 255 255 / 0.16);
  }
  .prog i {
    display: block;
    height: 100%;
    min-height: 2px;
    background: var(--accent);
    transform-origin: 0;
  }
  /* During a call the member row is on top, and other content moves down to make room. */
  .screen {
    position: absolute;
    inset: 0;
  }
  .play {
    overflow: hidden;
  }
  /*
   * Singing starts: pitch enters from the top and lyrics from the bottom, and the title and singers
   * fade in last.
   */
  .play > canvas.el {
    animation: lane-in 0.7s 0.12s var(--ease) both;
  }
  .play > canvas.lyr {
    animation: lyr-in 0.7s 0.2s var(--ease) both;
  }
  .play > :is(.song, .note, .box, .prog) {
    animation: soft-in 0.6s 0.35s both;
  }
  @keyframes lane-in {
    from {
      opacity: 0;
      translate: 0 -48px;
    }
  }
  @keyframes lyr-in {
    from {
      opacity: 0;
      translate: 0 60px;
    }
  }
  @keyframes soft-in {
    from {
      opacity: 0;
    }
  }
  :global(.calm-motion) .play > canvas.el {
    animation-name: soft-in;
  }
  .calling {
    top: 60px;
  }
  .call {
    position: absolute;
    top: 10px;
    left: clamp(20px, 6vw, 200px);
    right: 20px;
  }
  .mid {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    overflow: auto;
  }
  .gap {
    position: absolute;
    left: 50%;
    transform: translate(-50%, -50%);
    font-size: var(--t-xl);
    font-weight: 700;
    color: var(--ink-2);
    display: flex;
    align-items: baseline;
    gap: 0.6em;
    text-shadow: 0 1px 10px rgb(0 0 0 / 0.6);
  }
  .load {
    top: 50%;
  }
  /*
   * The break countdown goes at the bottom right above the progress line, not blocking the middle
   * of the video.
   */
  .rest {
    position: absolute;
    right: 3%;
    bottom: calc(max(14px, 1.3vh) + var(--foot, 0px));
    display: flex;
    align-items: baseline;
    gap: 0.5em;
    font-size: var(--tv);
    line-height: 1.2;
    font-weight: 700;
    color: var(--ink-2);
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.7);
    animation: rest 0.4s;
  }
  .rest b {
    color: var(--ink);
    min-width: 1.3em;
    text-align: right;
  }
  @keyframes rest {
    from {
      opacity: 0;
    }
  }
  .invite :global(.code) {
    font-size: 42px;
  }
  .invite :global(svg[role='img']) {
    width: 150px;
  }
  .board {
    position: absolute;
    left: 3.25%;
    pointer-events: none;
  }
  .seat {
    position: absolute;
    right: 3%;
    top: max(18px, 2.6vh);
    display: flex;
    align-items: center;
    gap: 14px;
    font-weight: 700;
  }
  .seat span {
    display: flex;
    align-items: center;
    gap: 8px;
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.6);
  }
  .portrait .seat {
    top: calc(8px + env(safe-area-inset-top));
  }
  /*
   * Placed above the control bar's trigger area, so moving the mouse to it does not bring up the
   * control bar first.
   */
  .jump {
    position: absolute;
    right: 3%;
    animation: rest 0.4s;
  }
  .edge {
    position: absolute;
    right: 3%;
    pointer-events: none;
  }
  .edge.left {
    left: 3%;
    right: auto;
  }
  .ask {
    position: absolute;
    top: max(14px, 2vh);
    left: 50%;
    translate: -50%;
  }
  .wordless {
    position: absolute;
    left: 50%;
    max-width: 90%;
    font-size: var(--t-xl);
    font-weight: 700;
    text-align: center;
    text-shadow: 0 1px 10px rgb(0 0 0 / 0.7);
  }
  /* TVs are viewed from three meters away: text at least 28px at 1080p. */
  @media (min-width: 900px) and (min-height: 600px) {
    :global(:root:has(main.stage)) {
      --toast-bottom: 15vh;
      --toast-size: max(16px, 2.6vh);
    }
    .stage {
      --tv: max(var(--t-lg), 2.6vh);
    }
    .screen,
    .off,
    .lock,
    .mid {
      --floor: 2.6vh;
      --t-xs: 2.6vh;
      --t-sm: 2.6vh;
      --t: 2.6vh;
      --t-lg: max(calc(20px * var(--scale)), 2.9vh);
      font-size: var(--t);
    }
  }
  .prac {
    position: absolute;
    left: 0;
    right: 0;
    text-align: center;
    font-size: var(--t-lg);
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0 1em;
    padding: 0 16px;
    text-shadow: 0 1px 10px rgb(0 0 0 / 0.7);
  }
  .prac b {
    font-weight: 900;
  }
  .lock {
    position: absolute;
    z-index: 20 !important;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 12px;
    padding: 24px;
    text-align: center;
    background: rgb(0 0 0 / 0.82);
  }
  .lock h1 {
    font-size: var(--t-2xl);
  }
  .lock p {
    color: var(--ink-2);
    margin-bottom: 12px;
  }
  .off {
    position: absolute;
    left: 50%;
    bottom: 12px;
    translate: -50%;
    z-index: 9 !important;
    color: var(--warn);
    font-weight: 700;
    font-size: var(--tv);
    text-align: center;
    text-shadow: 0 1px 6px #000;
  }
</style>
