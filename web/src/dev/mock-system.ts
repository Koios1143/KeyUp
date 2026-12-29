/**
 * Demo data for settings, models, devices, import and first-time setup. URL options: ?setup
 * (first-time setup), ?code (setup code required, the correct value is ABCD2345), ?native (native
 * audio), ?nogpu, ?sysfail (settings fail to load), ?many (56 import jobs), ?confirm (songs waiting
 * for review, see mock-confirm), ?host (compute host connected; the correct pairing code is
 * 123456), ?tools (tools must be downloaded before searching), ?need (3 songs with a missing
 * model), ?hostdown (compute host unreachable), ?hosts (three processing hosts, one unreachable),
 * ?library (song library connected; add =on_demand to download only when a song is requested).
 */
import {
  ApiFail,
  type AppSettings,
  type ArchiveInfo,
  type ComputeLibrary,
  type ComputeShare,
  type ComputeStatus,
  type ComputeSync,
  type LibraryDownload,
  type LinkStatus,
  type ConfirmRequest,
  type LyricSearch,
  type AudioDevice,
  type ErrorCode,
  type HardwareInfo,
  type ImportJob,
  type ImportRequest,
  type Me,
  type ModelInfo,
  type PlanRequest,
  type Playlist,
  type PlaylistItem,
  type Profile,
  type SearchHit,
  type ServerInfo,
  type Song,
  type Stage,
} from '@/lib/api';
import { DEFAULT_PREFS } from '@/lib/state/prefs.svelte';
import { room } from '@/lib/state/room.svelte';
import { socket } from '@/lib/state/socket';
import { DEFAULT_FX, presetFx } from '@/lib/ui/voice-fx/fx';
import { apply, type Patch } from '@/pages/settings/patch';
import { mockScenes, mockSwitch, preset, withScene } from './mock-scenes';
import { placeJob, stepJob } from './mock-queue';
import { announceBackgrounds, backgroundState } from './mock-backgrounds';
import { asks, nameless, reviewOf, searchLyrics, settle } from './mock-confirm';
import { real } from './mock-library';
import { mockExtra, mockOptions, mockPlan } from './mock-plan';
import { serversMock } from './mock-servers';
import { UNHANDLED } from './mock-profile';
import { mockUpkeep } from './mock-upkeep';

const flag = (k: string) => new URLSearchParams(location.search).has(k),
  GB = 1e9;
const fail = (code: ErrorCode, status = 400) =>
  new ApiFail({ code, message: 'mock', retryable: false }, status);
const m = (
  id: string,
  name: string,
  tasks: string,
  tier: ModelInfo['tier'],
  gb: number,
  vram_mb: number,
  license: string,
  commercial_use: boolean,
  state: ModelInfo['state'] = 'missing',
  progress = 0,
): ModelInfo => ({
  id,
  name,
  tasks: tasks.split(' '),
  tier,
  bytes: gb * GB,
  vram_mb,
  license,
  commercial_use,
  homepage: 'https://huggingface.co',
  state,
  progress,
});
const ALIGN = 'align.zh align.yue align.nan align.ko align.other',
  ASR = 'asr.yue asr.ja asr.ko asr.zh asr.nan asr.en asr.other lid';
type World = {
  info: ServerInfo;
  me: Me;
  profiles: Profile[];
  songs: Song[];
  jobs: ImportJob[];
  hits: (q: string) => SearchHit[];
};

export function systemMock({ info, me, profiles, songs, jobs, hits }: World) {
  const setup = flag('setup'),
    native = flag('native') || flag('elsewhere');
  let code = flag('code');
  info.native_audio = native;
  const s: AppSettings = {
    setup_done: !setup,
    scenario: 'console',
    skin: { id: null, off: [] },
    library_path: 'D:\\Karaoke\\library',
    locale: 'zh-Hant',
    backgrounds: { enabled: true, when: 'no_artwork', seconds: 20, shuffle: true },
    difficulty: 'normal',
    ui: DEFAULT_PREFS,
    scenes: {},
    start: 'songs',
    features: {
      microphone: true,
      phone_mic: true,
      scoring: true,
      video: true,
      phone_remote: true,
      online_rooms: false,
      online_import: true,
      accounts: true,
      approve_accounts: true,
      guests: true,
      recording: true,
      public_api: false,
    },
    audio: {
      mic_wiring: null,
      screen_delay_ms: 0,
      engine: 'auto',
      output_device: native ? 'out-1' : null,
      mics: [
        {
          id: 'mic-1',
          device_id: native ? 'in-1' : 'default',
          channel: 0,
          label: '麥克風 1',
          gain_db: 0,
          fx: DEFAULT_FX,
          enabled: true,
          profile_id: 'p1',
        },
        {
          id: 'mic-2',
          device_id: native ? 'in-1' : 'gone',
          channel: 1,
          label: '麥克風 2',
          gain_db: 4,
          fx: presetFx('ballad'),
          enabled: !native,
          profile_id: null,
        },
      ],
      exclusive: false,
      buffer_frames: null,
      monitor: 'hardware',
      round_trip_ms: 23.4,
      video_offset_ms: 0,
      cancel_bleed: true,
      master: 0.9,
    },
    models: {
      tier: 'auto',
      languages: ['zh', 'ja', 'ko', 'en'],
      overrides: {},
      start_vram_mb: null,
      wait_for_vram: true,
      parallel_jobs: 1,
      mirror: null,
      split_backing: true,
      read_titles: true,
      compute_hosts: [],
      prefer_hosts: true,
    },
    network: {
      port: 7800,
      lan: true,
      https: 'self_signed',
      https_port: 7843,
      cert_path: null,
      key_path: null,
      public_url: null,
      ice_servers: [],
    },
    import: {
      max_video_height: 1080,
      keep_original_audio: true,
      lyric_providers: ['lrclib', 'amll', 'netease', 'qq', 'kugou'],
      cookies_file: null,
      proxy: null,
      storage_limit_gb: null,
      confirm: 'always',
      mode: 'full',
    },
    party: {
      fair_queue: true,
      can_skip: 'members',
      can_insert: 'members',
      can_reorder: 'members',
      can_control: 'members',
      can_sing: 'everyone',
      can_clear: 'members',
      can_lock: 'members',
      can_once: 'everyone',
      can_import: 'members',
      start_countdown_s: 4,
      host_name: 'KeyUp',
      singer_defaults: { guide_level: 0.15, fill_in: false },
      allow_duplicates: true,
      max_per_person: null,
      max_queue: 20,
      max_list_songs: 5,
      max_song_minutes: 30,
      keep_requests: false,
      autoplay: true,
      show_result_ms: 12000,
      reactions: 'full',
      stage_tuning: 'person',
    },
  };
  info.scenario = s.scenario;
  info.start = s.start;
  let cur = s,
    invite: LinkStatus = { state: 'off', changed: false };
  // ?link: the invite link is already created; ?linkfail: creation fails; ?own: a custom URL is set
  if (flag('link')) {
    invite = {
      state: 'ready',
      url: 'https://quiet-river-song-lamp.trycloudflare.com',
      changed: false,
    };
    info.link = invite.url;
  }
  if (flag('linkfail')) invite = { state: 'failed', problem: 'blocked', changed: false };
  if (flag('own')) {
    cur.network.public_url = 'https://sing.example.com';
    if (!flag('ownwait')) info.own_url = cur.network.public_url;
  }
  /**
   * Notify every open page of a settings change, like the server does; other tabs receive it too.
   * ?far: this tab acts as a phone and is removed when the host turns the remote off.
   */
  const spread = () => {
    info.features = cur.features;
    info.scenario = cur.scenario;
    info.start = cur.start;
    info.urls = cur.network.lan
      ? ['http://192.168.1.20:7800', 'http://karaoke.local:7800']
      : ['http://localhost:7800'];
    info.secure_urls =
      cur.network.lan && cur.network.https !== 'off' ? ['https://192.168.1.20:7843'] : [];
    for (const f of (
      socket as unknown as { handlers: Map<string, Set<(m: unknown) => void>> }
    ).handlers.get('info_changed') ?? [])
      f({ type: 'info_changed' });
    if (flag('far') && !info.features.phone_remote) {
      const out = () => {
        if (room.room?.phase === 'singing') setTimeout(out, 500);
        else if (room.room) room.shutOut();
      };
      out();
    }
  };
  const tabs = new BroadcastChannel('keyup-mock');
  tabs.onmessage = (e: MessageEvent<AppSettings>) => {
    cur = e.data;
    spread();
  };
  const down = flag('hostdown');
  const farm = [
    { id: 'a', url: 'https://home-pc.tail1234.ts.net', name: '家裡的電腦', token: '' },
    { id: 'b', url: 'http://192.168.1.31:7800', name: '阿哲的電腦', token: '' },
    { id: 'c', url: 'http://192.168.1.32:7800', name: '書房', token: '' },
  ];
  if (flag('host') || flag('hosts') || down)
    s.models.compute_hosts = flag('hosts') ? farm : farm.slice(0, 1);
  let lib: ComputeLibrary | null = null;
  const newLib = (): ComputeLibrary => ({
    online: !down,
    name: '客廳的 NAS',
    total: 312,
    here: 268,
    to_send: 1,
    older: 14,
    missing_bytes: 4.2e9,
    used_bytes: 12.4e9,
    now: down ? null : { title: songs[3].title, upload: false, progress: 0.1 },
    error: down ? { code: 'offline', message: '', retryable: true } : null,
  });
  if (flag('library')) {
    s.library_host = {
      url: 'http://192.168.1.30:7800',
      name: '客廳的 NAS',
      download:
        new URLSearchParams(location.search).get('library') === 'on_demand' ? 'on_demand' : 'all',
      keep_gb: 20,
      since: 0,
      token: '',
    };
    lib = newLib();
  }
  setInterval(() => {
    if (lib?.now) {
      lib.now.progress += 0.15;
      if (lib.now.progress >= 1) {
        lib.now.progress = 0;
        lib.here = Math.min(lib.total, lib.here + 1);
      }
    }
  }, 1000);
  const remote = [
    {
      id: 'r1',
      name: '聚會必唱',
      host: '家裡的電腦',
      count: 32,
      missing: 32,
      missing_bytes: 3.1e9,
    },
    { id: 'r2', name: '日文歌', host: '家裡的電腦', count: 18, missing: 5, missing_bytes: 4.6e8 },
    { id: 'r3', name: '練習中', host: '阿哲的電腦', count: 7, missing: 0, missing_bytes: 0 },
  ];
  let sync: ComputeSync | null = null;
  let share: ComputeShare = {
    enabled: flag('share'),
    process: true,
    library: flag('share'),
    keep: true,
    playlists: ['pl1'],
    urls: ['https://home-pc.tail1234.ts.net', 'http://192.168.1.20:7800'],
    code: null,
    code_expires_at: null,
    clients: [
      {
        id: 'c1',
        name: '聚會用筆電',
        created_at: Date.now() - 5e8,
        last_seen_at: Date.now() - 3e4,
      },
      {
        id: 'c2',
        name: '阿哲的電腦',
        created_at: Date.now() - 9e8,
        last_seen_at: Date.now() - 4e8,
      },
    ],
  };
  /** The second job is handed to the other computer; the third cannot connect. */
  const hostStatus = (n = 0): ComputeStatus => {
    const name = cur.models.compute_hosts[n]?.name ?? '家裡的電腦',
      gpu = ['NVIDIA GeForce RTX 4070 SUPER', 'NVIDIA GeForce RTX 3060', null][n] ?? null;
    return down || n === 2
      ? {
          online: false,
          name,
          version: '',
          gpu: null,
          queued: 0,
          error: { code: 'offline', message: '', retryable: true },
          process: false,
          songs: null,
          path: [],
          hosts: [],
          busy: null,
          parallel: 0,
          tier: null,
        }
      : {
          online: true,
          name,
          version: '0.1.0',
          gpu,
          queued: 2,
          error: null,
          process: true,
          songs: null,
          path: [{ id: 'abc'[n] ?? 'z', name, gpu }],
          hosts: [],
          busy: 2 - n,
          parallel: 1,
          tier: 'standard',
        };
  };
  setInterval(() => {
    if (sync?.state !== 'running') return;
    sync.bytes_done = Math.min(sync.bytes_total, sync.bytes_done + sync.bytes_total / 40);
    sync.done = Math.floor((sync.bytes_done / sync.bytes_total) * sync.total);
    sync.eta_ms = ((sync.bytes_total - sync.bytes_done) / sync.bytes_total) * 28_000;
    if (sync.bytes_done >= sync.bytes_total) {
      sync.state = 'done';
      for (const l of remote)
        if (sync.playlist_ids.includes(l.id)) Object.assign(l, { missing: 0, missing_bytes: 0 });
    }
  }, 700);
  const got = (st: ModelInfo['state']): ModelInfo['state'] => (setup ? 'missing' : st);
  const models: ModelInfo[] = [
    m(
      'bs-roformer-leap-xe',
      'BS-RoFormer Leap Xe (vocals)',
      'separation',
      'max',
      0.268,
      5000,
      'unspecified',
      false,
      got('ready'),
    ),
    m('htdemucs-ft-vocals', 'HT-Demucs FT 人聲', 'separation', 'light', 0.17, 3500, 'MIT', true),
    m(
      'mel-roformer-kim',
      'Mel-Band RoFormer (Kim)',
      'separation',
      'standard',
      0.913,
      3500,
      'MIT',
      true,
      got('ready'),
    ),
    m(
      'bs-roformer-karaoke-anvuew',
      'BS-RoFormer Karaoke (lead / backing)',
      'separation.karaoke',
      'standard',
      0.204,
      4000,
      'GPL-3.0',
      true,
      got('ready'),
    ),
    m(
      'bs-roformer-duet-sucial',
      'BS-RoFormer Duet (male / female)',
      'separation.voices',
      'standard',
      0.527,
      1400,
      'CC-BY-NC-SA-4.0',
      false,
      got(flag('duet') ? 'missing' : 'ready'),
    ),
    m(
      'melband-roformer-duet',
      'MelBand RoFormer Duet',
      'separation.duet',
      'standard',
      0.63,
      1400,
      'unspecified',
      false,
    ),
    m(
      'firered-asr2-aed',
      'FireRedASR2-AED',
      'asr.zh asr.nan',
      'max',
      4.732,
      4500,
      'Apache-2.0',
      true,
    ),
    m(
      'qwen3-asr-1.7b',
      'Qwen3-ASR 1.7B',
      ASR,
      'max',
      4.088,
      5500,
      'Apache-2.0',
      true,
      got('ready'),
    ),
    m('qwen3-asr-0.6b', 'Qwen3-ASR 0.6B', ASR, 'light', 1.576, 2500, 'Apache-2.0', true),
    m(
      'cohere-transcribe-2',
      'Cohere Transcribe 2',
      'asr.en asr.ja asr.ko asr.zh',
      'max',
      4.298,
      5500,
      'Apache-2.0',
      true,
      got('failed'),
    ),
    m(
      'cohere-transcribe-2-nano',
      'Cohere Transcribe 2 Nano',
      'asr.en asr.ja asr.ko asr.zh',
      'standard',
      0.916,
      1800,
      'Apache-2.0',
      true,
    ),
    m('whisper-large-v3', 'Whisper large-v3', ASR, 'max', 3.092, 4500, 'Apache-2.0', true),
    m(
      'mms-fa',
      'MMS forced aligner (300M)',
      `${ALIGN} align.ja align.en`,
      'standard',
      1.262,
      2200,
      'CC-BY-NC-4.0',
      false,
      got('ready'),
    ),
    m(
      'wav2vec2-ja',
      'wav2vec2 XLSR-53 Japanese',
      'align.ja',
      'standard',
      1.272,
      2200,
      'Apache-2.0',
      true,
    ),
    m(
      'hubert-en',
      'HuBERT large (LS-960)',
      'align.en',
      'standard',
      1.262,
      2200,
      'Apache-2.0',
      true,
      got('ready'),
    ),
    m(
      'w2v-bert-lyrics',
      'w2v-BERT 2.0 music lyrics CTC',
      `${ALIGN} align.ja align.en`,
      'standard',
      2.327,
      3500,
      'MIT',
      true,
    ),
    m('rmvpe', 'RMVPE', 'f0', 'light', 0.181, 1500, 'MIT', true, got('ready')),
    m('game-1.0.3-large', 'GAME 1.0.3 large', 'notes', 'max', 0.362, 0, 'MIT', true, got('ready')),
    m('game-1.0.3-medium', 'GAME 1.0.3 medium', 'notes', 'standard', 0.18, 0, 'MIT', true),
    m('game-1.0.3-small', 'GAME 1.0.3 small', 'notes', 'light', 0.046, 0, 'MIT', true),
    m('firered-lid', 'FireRedLID', 'lid', 'max', 3.55, 3500, 'Apache-2.0', true),
    m('beat-this', 'Beat This! (final0)', 'beats', 'light', 0.081, 800, 'MIT', true, got('ready')),
    m(
      'firered-vad',
      'FireRedVAD (speech / singing / music)',
      'vad',
      'light',
      0.0024,
      0,
      'Apache-2.0',
      true,
      got('ready'),
    ),
  ];
  const extra = mockExtra(setup);
  if (flag('tools'))
    for (const x of extra) if (x.id === 'yt-dlp' || x.id === 'js-runtime') x.state = 'missing';
  /** Online search and reading links need the tools first. */
  const needTools = () => {
    const items = extra
      .filter((x) => x.state !== 'ready' && (x.id === 'yt-dlp' || x.id === 'js-runtime'))
      .map(({ id, name, bytes }) => ({ id, name, bytes }));
    if (items.length)
      throw new ApiFail({ code: 'tools_missing', message: 'mock', retryable: false, items }, 503);
  };
  for (const x of models) if (x.state === 'failed') x.error = 'offline';
  setInterval(
    () =>
      [...models, ...extra].forEach((x) => {
        if (x.state === 'downloading') {
          if (flag('held') && x.progress > 0.05) {
            x.progress = 1;
            x.error = 'file_held';
            return;
          }
          x.progress += 0.012;
          if (x.progress >= 1) Object.assign(x, { state: 'ready', progress: 1 });
        }
      }),
    700,
  );
  const hw: HardwareInfo = {
    os: 'Windows 11',
    cpu: 'Intel Core i7-14700K',
    cores: 20,
    threads: 28,
    ram_mb: 65536,
    gpus: flag('nogpu')
      ? []
      : [
          {
            name: 'NVIDIA GeForce RTX 4070 SUPER',
            vram_total_mb: 12282,
            vram_free_mb: 1190,
            cuda: true,
            mps: false,
          },
        ],
    disk_free_gb: 214,
    recommended_tier: flag('nogpu') ? 'light' : 'max',
  };
  const dev = (
    id: string,
    name: string,
    input: boolean,
    host: string,
    channels = 2,
    is_default = false,
  ): AudioDevice => ({ id, name, input, host, channels, is_default, sample_rates: [48000, 44100] });
  const devices = [
    dev('out-1', '電視 (NVIDIA High Definition Audio)', false, 'WASAPI', 2, true),
    dev('out-2', 'Scarlett 4i4 USB', false, 'WASAPI'),
    dev('in-1', 'Scarlett 4i4 USB', true, 'WASAPI', 4, true),
    dev('in-2', '麥克風 (USB PnP Audio Device)', true, 'WASAPI', 1),
  ];
  const tls = () => ({
    mode: cur.network.https,
    active: cur.network.https !== 'off',
    secure_urls: info.secure_urls,
    ca_url: ['self_signed', 'fixed'].includes(cur.network.https) ? '/api/v1/tls/ca.crt' : null,
    error: null,
    tailscale_name: null,
    connected_securely: false,
    instructions: [
      {
        platform: 'ios',
        steps: [
          '用 Safari 開啟下載連結，允許下載描述檔',
          '開啟「設定」→「已下載描述檔」→ 安裝',
          '到「設定」→「一般」→「關於本機」→「憑證信任設定」，開啟這張憑證',
          '重新開啟 https 網址',
        ],
      },
      {
        platform: 'android',
        steps: [
          '下載憑證檔',
          '開啟「設定」，搜尋「CA 憑證」並選擇安裝',
          '選取剛才下載的檔案',
          '重新開啟 https 網址',
        ],
      },
      {
        platform: 'windows',
        steps: [
          '下載並開啟憑證檔，選「安裝憑證」',
          '選「目前使用者」→「受信任的根憑證授權單位」',
          '重新開啟瀏覽器',
        ],
      },
    ],
  });

  // ---- Import ----
  const ORDER: Stage[] = [
      'fetch',
      'separate',
      'lyrics',
      'transcribe',
      'verify',
      'align',
      'melody',
      'package',
    ],
    now = Date.now();
  const job = (
    id: string,
    title: string,
    artist: string,
    at: number,
    x: Partial<ImportJob> = {},
    order = ORDER,
  ): ImportJob => ({
    id,
    song_id: null,
    title,
    artist,
    thumbnail: null,
    state: 'running',
    progress: 0,
    eta_ms: 150000,
    created_at: at,
    notes: [],
    stages: order.map((stage) => ({ stage, state: 'pending', progress: 0 })),
    mode: order.length > 3 ? 'full' : 'simple',
    temporary: false,
    for_room: false,
    ...x,
  });
  const SIMPLE: Stage[] = ['fetch', 'lyrics', 'package'],
    order = (r: { mode?: string }) => (r.mode === 'simple' ? SIMPLE : ORDER);
  const step = (j: ImportJob, p: number) => {
    const all = j.stages.map((s) => s.stage),
      f = p * all.length;
    j.progress = p;
    j.eta_ms = (1 - p) * 60000;
    j.stages = all.map((stage, i) => ({
      stage,
      state: f >= i + 1 ? 'done' : f > i ? 'running' : 'pending',
      progress: Math.min(1, Math.max(0, f - i)),
      ...(stage === 'align' && f > i && f < i + 1
        ? { done: Math.round((f - i) * 48), total: 48 }
        : {}),
    }));
    if (f >= (all.length > 3 ? 2 : 3))
      j.song_id ??= songs[((j.created_at | 0) % 8) & 7]?.id ?? 'song0';
    if (p >= 1) {
      j.state = 'done';
      j.finished_at = Date.now();
      j.eta_ms = null;
    }
  };
  // ?nohear: no installed model can transcribe.
  if (flag('nohear'))
    for (const m of models)
      if (m.tasks.some((k) => k.startsWith('asr') || k === 'vad')) m.state = 'missing';
  if (!setup && jobs.length < 2) {
    const thumb = (i: number) => songs[i].cover!.path;
    Object.assign(jobs[0], { thumbnail: thumb(9), stages: job('', '', '', 0).stages });
    step(jobs[0], 0.7);
    jobs.push(
      job('j2', '夏の終わりの駅', '青木ミナ', now - 1e4, {
        notes: ['title_by_rules'],
        state: 'waiting_for_gpu',
        thumbnail: thumb(1),
        eta_ms: null,
      }),
      job('j3', '一部需要登入才能觀看而且標題非常長的現場演唱會完整版影片', '', now - 2e4, {
        state: 'failed',
        error: { code: 'source_needs_login', message: '', retryable: false },
      }),
      job('j4', 'Paper Lanterns', 'North Harbour', now - 9e4, { thumbnail: thumb(2) }),
      job('j6', '港邊的燈', '蔡明峰', now - 15e3, {
        state: 'downloading_model',
        thumbnail: thumb(4),
        eta_ms: null,
      }),
      job('j5', '半島的雨', '何詠琪', now - 12e4, {
        state: 'failed',
        thumbnail: thumb(5),
        error: { code: 'gpu_out_of_memory', message: '', retryable: true },
      }),
    );
    {
      const j = jobs.find((x) => x.id === 'j2')!;
      step(j, 0.42);
      Object.assign(j, {
        state: 'waiting_for_gpu',
        eta_ms: null,
        gpu: { needed_mb: 5068, free_mb: 3950, try_smaller: true },
      });
    }
    if (flag('need'))
      for (let i = 0; i < 3; i++)
        jobs.push(
          job(
            `need${i}`,
            ['家後', '傷心酒店', '浪子回頭'][i],
            ['江蕙', '江蕙、施文彬', '茄子蛋'][i],
            Date.now() + i * 1000,
            {
              state: 'waiting_for_models',
              progress: 0.35,
              eta_ms: null,
              needs_models: {
                items: [{ id: 'firered-asr2-aed', name: 'FireRedASR2-AED', bytes: 4.732 * GB }],
                lang: 'nan',
                can_use_installed: i < 2,
                can_skip: true,
                error: i ? null : { code: 'offline', message: '', retryable: true },
              },
            },
          ),
        );
    if (flag('confirm')) {
      const n = Number(new URLSearchParams(location.search).get('confirm')) || 6;
      for (let i = 0; i < n; i++) {
        const x = songs[(i + (real ? 0 : 10)) % songs.length],
          j = job(`c${i}`, x.title, x.artist, now - 6e5 + i * 1000, {
            thumbnail: x.cover?.path,
            requested_by: i % 5 === 3 ? 'p4' : me.profile.id,
          });
        step(j, i % 3 === 1 ? 1 : 0.3 + (i % 5) * 0.05);
        j.song_id = x.id;
        j.review = reviewOf(x, i, flag('nolyrics'));
        if (flag('noinfo') && !i) {
          j.review = nameless(j.review);
          j.title = 'track01';
          j.thumbnail = null;
        }
        jobs.push(j);
      }
    }
    if (s.models.compute_hosts.length)
      Object.assign(jobs[0], { host: s.models.compute_hosts[0].name });
    if (s.models.compute_hosts.length > 1)
      Object.assign(
        jobs.find((j) => j.id === 'j6')!,
        { host: s.models.compute_hosts[1].name, state: 'running' },
      );
    if (down)
      Object.assign(
        jobs.find((j) => j.id === 'j2')!,
        { state: 'waiting_for_host', host: '家裡的電腦' },
      );
    const done = jobs.find((j) => j.id === 'j4')!;
    step(done, 1);
    done.song_id = 'song2';
    // Songs waiting for review do not appear again in the progress list.
    {
      const asked = new Set(jobs.filter((j) => j.review).map((j) => j.title));
      jobs.splice(0, jobs.length, ...jobs.filter((j) => j.review || !asked.has(j.title)));
    }
  }
  if (flag('many')) {
    const at = (i: number) => now - 36e5 + i * 1000;
    jobs.splice(
      0,
      jobs.length,
      ...Array.from({ length: 56 }, (_, i) => {
        const x = songs[i % songs.length],
          j = job(`m${i}`, `${x.title} ${i + 1}`, x.artist, at(i), {
            state: 'queued',
            eta_ms: null,
            thumbnail: x.cover?.path,
          });
        if (i < 14) {
          step(j, 1);
          j.finished_at = now - (14 - i) * 14e4;
          j.song_id = x.id;
        } else if (i < 18)
          Object.assign(j, {
            state: 'failed',
            finished_at: now - 6e4,
            error: {
              code: i % 2 ? 'source_unavailable' : 'source_needs_login',
              message: '',
              retryable: true,
            },
          });
        else if (i < 20) {
          j.state = 'running';
          step(j, i === 18 ? 0.6 : 0.15);
        }
        return j;
      }),
    );
  }
  // ---- Playlists, batches, song files ----
  const entry = (x: Song, i: number): PlaylistItem => ({
    id: `pi${Math.random()}`,
    song: x,
    job: null,
    key: null,
    added_by: me.profile.id,
    added_at: now - i * 1000,
  });
  const playlist = (
    id: string,
    name: string,
    items: PlaylistItem[],
    x: Partial<Playlist> = {},
  ): Playlist => ({
    id,
    name,
    owner: me.profile,
    shared: true,
    collaborative: false,
    items,
    covers: [],
    count: 0,
    ready: 0,
    duration_ms: 0,
    created_at: now - 864e5,
    updated_at: now,
    ...x,
  });
  const lists = [
    playlist('pl1', '明天聚會', songs.slice(0, 6).map(entry)),
    playlist('pl2', '大家一起加', songs.slice(4, 9).map(entry), {
      owner: profiles[1],
      collaborative: true,
    }),
    playlist('pl3', '別人的歌單', songs.slice(2, 5).map(entry), { owner: profiles[1] }),
  ];
  const view = (l: Playlist, items = true): Playlist => {
    const all = l.items.map((i) => {
      const j = i.job && jobs.find((x) => x.id === i.job!.id);
      return j
        ? {
            ...i,
            job: j.state === 'done' ? null : j,
            song: j.song_id ? (songs.find((x) => x.id === j.song_id) ?? null) : null,
          }
        : i;
    });
    return structuredClone({
      ...l,
      covers: all
        .flatMap((i) =>
          i.song ? [{ song_id: i.song.id, path: i.song.cover?.path ?? null, color: null }] : [],
        )
        .slice(0, 4),
      count: all.length,
      ready: all.filter((i) => i.song).length,
      duration_ms: all.reduce((n, i) => n + (i.song?.duration_ms ?? 0), 0),
      items: items ? all : [],
    });
  };
  const packed = (id: string): ArchiveInfo => {
    const l = songs.slice(0, 7).map((x, index) => ({
      index,
      title: x.title,
      artist: x.artist,
      duration_ms: x.duration_ms,
      bytes: 6e7 + index * 2.4e7,
      has_video: index % 3 !== 1,
      duplicate_of: index === 1 || index === 4 ? x.id : null,
      problem: index === 5 ? '檔案損壞：伴奏的檢查碼不符' : null,
    }));
    return {
      upload_id: id,
      playlist_name: '明天聚會',
      songs: l,
      bytes: l.reduce((n, x) => n + x.bytes, 0),
    };
  };
  /**
   * In this demo, songs the user imported that stay in the library: once lyrics are found, ask the
   * user to check them.
   */
  const mine = new Set<string>(),
    added = (j: ImportJob, b: ImportRequest) => {
      j.requested_by = me.profile.id;
      if (!b.temporary) mine.add(j.id);
      if (b.enqueue_room) {
        j.for_room = true;
        placeJob(j, b);
        if (!b.title) naming.add(j.id);
      }
    };
  const announce = (j: ImportJob) => {
    for (const f of (
      socket as unknown as { handlers: Map<string, Set<(m: unknown) => void>> }
    ).handlers.get('job') ?? [])
      f({ type: 'job', job: j });
  };
  const find = (j: ImportJob) => songs.find((x) => x.id === j.song_id) ?? songs[0];
  /** A song requested for the room: halfway through the download, first ask which song it is. */
  const naming = new Set<string>();
  setInterval(
    () =>
      jobs.forEach((j) => {
        if (!naming.has(j.id) || j.progress < 0.03) return;
        naming.delete(j.id);
        const x =
            songs.find((y) => j.title.includes(y.title)) ?? songs[jobs.indexOf(j) % songs.length],
          g = (title: string, artist: string) => ({
            title,
            artist,
            source: 'video_title' as const,
            confidence: 0.5,
            origin: null,
          });
        j.asks_name = {
          guesses: flag('noinfo') ? [] : [g(x.title, x.artist), g(songs[3].title, songs[3].artist)],
        };
        announce(structuredClone(j));
      }),
    500,
  );
  setInterval(
    () =>
      jobs.forEach((j) => {
        if (mine.has(j.id) && j.progress > 0.06) {
          mine.delete(j.id);
          j.song_id ??= songs[(jobs.indexOf(j) + 4) % songs.length].id;
          const v = reviewOf(find(j), jobs.length % 4);
          if (asks(v, cur.import.confirm)) {
            j.review = v;
            announce(structuredClone(j));
          }
        }
        if (j.state === 'running') {
          step(j, Math.min(1, j.progress + 0.008));
          if (j.for_room) stepJob(j, find(j));
        }
      }),
    600,
  );

  return async (method: string, p: string, q: URLSearchParams, body: unknown): Promise<unknown> => {
    const id = decodeURIComponent(p.split('/')[2] ?? '');
    if (p === '/link') {
      if (method === 'POST')
        invite = (body as { download?: boolean }).download
          ? {
              state: 'ready',
              url: 'https://quiet-river-song-lamp.trycloudflare.com',
              changed: false,
            }
          : {
              state: 'needs_download',
              changed: false,
              tool: {
                id: 'cloudflared',
                kind: 'tool',
                name: 'cloudflared',
                tasks: [],
                languages: [],
                bytes: 56006800,
                approximate: false,
                license: 'Apache-2.0',
                commercial_use: true,
                homepage: 'https://github.com/cloudflare/cloudflared',
                state: 'missing',
                progress: 0,
              },
            };
      else if (method === 'DELETE') invite = { state: 'off', changed: false };
      info.link = invite.url ?? null;
      return invite;
    }
    if (p === '/link/check') return { url: cur.network.public_url ?? '', latency_ms: 48 };
    if (p === '/setup' && method === 'GET')
      return {
        setup_done: info.setup_done,
        allowed: !code,
        code: code ? null : 'ABCD2345',
        scenario: 'personal',
        library_path: null,
      };
    if (p === '/setup') {
      const b = body as {
        scenario: AppSettings['scenario'];
        owner: { name: string };
        tier: AppSettings['models']['tier'];
        overrides?: Record<string, string>;
        split_backing?: boolean;
        languages?: AppSettings['models']['languages'];
      };
      cur = apply(withScene({ ...cur, scenario: b.scenario }, b.scenario, preset(b.scenario)), {
        setup_done: true,
        models: {
          tier: b.tier,
          ...(b.overrides ? { overrides: b.overrides } : {}),
          ...(b.split_backing === undefined ? {} : { split_backing: b.split_backing }),
          ...(b.languages ? { languages: b.languages } : {}),
        },
      } as Patch<AppSettings>);
      info.setup_done = true;
      info.features = cur.features;
      me.profile = { ...me.profile, name: b.owner.name, role: 'owner' };
      return { token: 'mock', settings: cur };
    }
    if (p === '/hardware') {
      if (code) {
        const h = (await import('@/lib/api/client')).extraHeaders['x-setup-code'];
        if (h !== 'ABCD2345') throw fail('forbidden', 403);
        code = false;
      }
      await new Promise((r) => setTimeout(r, 500));
      return hw;
    }
    if (p === '/settings/scenes') {
      if (flag('sysfail')) throw fail('offline', 0);
      if (method === 'GET') return mockScenes(cur);
      cur = mockSwitch(cur, body as Parameters<typeof mockSwitch>[1]);
      spread();
      tabs.postMessage(cur);
      return cur;
    }
    if (p === '/settings') {
      if (flag('sysfail')) throw fail('offline', 0);
      if (method === 'PATCH') {
        const b = body as Patch<AppSettings>;
        if (b.network?.port === 80) throw fail('conflict', 409);
        cur = apply(cur, b);
        if (b.models && 'tier' in b.models)
          for (const j of jobs)
            if (j.state === 'waiting_for_gpu') {
              Object.assign(j, { state: 'running', gpu: null });
              announce(structuredClone(j));
            }
        if (b.backgrounds) {
          backgroundState.settings = cur.backgrounds;
          announceBackgrounds();
        }
        if (b.audio && 'mic_wiring' in b.audio && room.room)
          room.room.shared_mic = b.audio.mic_wiring === 'mixed' || b.audio.mic_wiring === 'room';
        if (b.audio && 'feedback_guard' in b.audio && room.room)
          room.room.feedback.setting = b.audio.feedback_guard ?? null;
        spread();
        tabs.postMessage(structuredClone(cur));
      }
      return structuredClone(cur);
    }
    const up = await mockUpkeep(method, p, body, cur.features.public_api);
    if (up !== UNHANDLED) return up;
    if (p === '/models') return structuredClone(models);
    if (p === '/models/plan') {
      await new Promise((r) => setTimeout(r, 200));
      return mockPlan(models, extra, cur.models, hw.recommended_tier, (body ?? {}) as PlanRequest);
    }
    if (p === '/models/options') return mockOptions(models, cur.models, hw);
    if (p === '/models/python-env/repair') {
      if (flag('busy')) throw fail('conflict', 409);
      Object.assign(
        extra.find((y) => y.id === 'python-env')!,
        { state: 'downloading', progress: 0 },
      );
      return mockPlan(models, extra, cur.models, hw.recommended_tier, {});
    }
    if (p === '/models/install') {
      for (const x of [...models, ...extra])
        if ((body as { ids: string[] }).ids.includes(x.id) && x.state !== 'ready')
          Object.assign(x, { state: 'downloading', progress: 0 });
      return mockPlan(models, extra, cur.models, hw.recommended_tier, {});
    }
    if (p.startsWith('/models/')) {
      const x = models.find((y) => y.id === id) ?? extra.find((y) => y.id === id)!;
      if (method === 'DELETE') {
        Object.assign(x, { state: 'missing', progress: 0 });
        return undefined;
      }
      Object.assign(x, { state: 'downloading', progress: 0 });
      return { ...x };
    }
    if (p === '/audio/devices') return devices;
    if (p === '/audio/calibrate') {
      await new Promise((r) => setTimeout(r, 2500));
      cur = apply(cur, { audio: { round_trip_ms: 18.6 } } as Patch<AppSettings>);
      return { round_trip_ms: 18.6, confidence: 0.92 };
    }
    if (p === '/tls') return tls();
    if (p === '/profiles' && method === 'POST' && me.profile.role === 'owner') {
      const b = body as { name: string; pin?: string };
      if (profiles.some((x) => x.name === b.name)) throw fail('conflict', 409);
      const n: Profile = {
        ...profiles[1],
        id: `u${Math.random()}`,
        name: b.name,
        has_pin: !!b.pin,
        level: 1,
        last_seen_at: null,
        avatar: null,
      };
      profiles.push(n);
      return { token: 'other', me: { ...me, profile: n } };
    }
    if (/^\/profiles\/[^/]+$/.test(p) && method !== 'GET') {
      const i = profiles.findIndex((x) => x.id === id);
      if (method === 'DELETE') {
        profiles.splice(i, 1);
        return undefined;
      }
      const b = body as {
        role?: Profile['role'];
        reset_pin?: boolean;
        pin?: string;
        approve?: boolean;
      };
      if (i < 0 || 'queue_limit' in b || 'name' in b) return UNHANDLED;
      profiles[i] = {
        ...profiles[i],
        ...(b.approve ? { pending: false, role: 'member' as const } : {}),
        ...(b.role ? { role: b.role } : {}),
        ...(b.reset_pin ? { has_pin: false } : {}),
        ...(b.pin ? { has_pin: true } : {}),
      };
      return profiles[i];
    }
    const music = await serversMock(songs, method, p, q, body);
    if (music !== UNHANDLED) return music;
    if (p === '/search') {
      const site = q.get('platform');
      if (site !== 'bilibili') needTools();
      await new Promise((r) => setTimeout(r, site === 'bilibili' ? 1000 : 4000));
      if ((q.get('q') ?? '').includes('失敗') && site === 'bilibili')
        throw fail('source_unavailable', 502);
      if ((q.get('q') ?? '').includes('沒有')) return [];
      return hits(q.get('q') ?? '').filter((h) => h.platform === site);
    }
    if (p === '/compute/host') {
      if (method === 'POST') {
        const b = body as { url: string; code?: string; for: string[]; download?: LibraryDownload };
        await new Promise((r) => setTimeout(r, 900));
        if (b.url.includes('10.0.0.9')) throw fail('offline', 0);
        if (
          b.code
            ? b.code !== '123456'
            : ![cur.library_host?.url, ...cur.models.compute_hosts.map((h) => h.url)].includes(
                b.url,
              )
        )
          throw fail('forbidden', 403);
        if (b.for.includes('process')) {
          const old = cur.models.compute_hosts.filter((h) => h.url !== b.url),
            name = farm[old.length]?.name ?? new URL(b.url).hostname;
          if (old.length >= 8) throw fail('invalid_input');
          cur = apply(cur, {
            models: { compute_hosts: [...old, { id: '', url: b.url, name, token: '' }] },
          } as Patch<AppSettings>);
        }
        if (b.for.includes('library')) {
          cur = apply(cur, {
            library_host: {
              url: b.url,
              name: '客廳的 NAS',
              download: b.download ?? 'all',
              keep_gb: 20,
              since: 0,
              token: '',
            },
          } as Patch<AppSettings>);
          lib = newLib();
        }
        return hostStatus();
      }
      if (method === 'DELETE') {
        const url = q.get('url');
        cur = apply(cur, {
          models: { compute_hosts: cur.models.compute_hosts.filter((h) => url && h.url !== url) },
        } as Patch<AppSettings>);
        if (!cur.models.compute_hosts.length) sync = null;
        return undefined;
      }
      await new Promise((r) => setTimeout(r, 500));
      return cur.models.compute_hosts.length ? hostStatus() : null;
    }
    if (p === '/compute/hosts') {
      await new Promise((r) => setTimeout(r, 500));
      return cur.models.compute_hosts.map((h, n) => {
        const status = hostStatus(n);
        return { url: h.url, name: h.name, jobs: status.online ? 1 : 0, status };
      });
    }
    if (p.startsWith('/compute/library')) {
      if (method === 'DELETE') {
        cur = apply(cur, { library_host: null } as Patch<AppSettings>);
        lib = null;
        return undefined;
      }
      if (method === 'POST' && lib && (body as { older?: boolean }).older) {
        lib.total += lib.older;
        lib.here += lib.older;
        lib.older = 0;
      }
      return structuredClone(lib);
    }
    if (p === '/compute/host/playlists') {
      if (down) throw fail('offline', 0);
      return structuredClone(remote);
    }
    if (p === '/compute/host/sync') {
      if (method === 'POST') {
        const ids = (body as { playlist_ids: string[] }).playlist_ids,
          l = remote.filter((x) => ids.includes(x.id));
        sync =
          sync?.state === 'stopped'
            ? { ...sync, state: 'running' }
            : {
                state: 'running',
                playlist_ids: ids,
                done: 0,
                total: l.reduce((n, x) => n + x.missing, 0),
                bytes_done: 0,
                bytes_total: l.reduce((n, x) => n + x.missing_bytes, 0),
                eta_ms: null,
                error: null,
              };
      } else if (method === 'DELETE') {
        if (sync) sync.state = 'stopped';
        return undefined;
      }
      return structuredClone(sync);
    }
    if (p.startsWith('/compute/share')) {
      if (method === 'PATCH') share = { ...share, ...(body as Partial<ComputeShare>) };
      else if (p.endsWith('/code'))
        share = { ...share, code: '482915', code_expires_at: Date.now() + 6e5 };
      else if (method === 'DELETE')
        share = { ...share, clients: share.clients.filter((c) => c.id !== p.split('/').at(-1)) };
      return structuredClone(share);
    }
    if (p === '/import/resolve') {
      needTools();
      const text = (body as { text: string }).text;
      await new Promise((r) => setTimeout(r, 2500));
      if (text.includes('fail')) throw fail('source_unavailable', 502);
      if (text.includes('empty')) return [];
      const base = hits('').filter(
          (h) => h.platform === (text.includes('bilibili') ? 'bilibili' : 'youtube'),
        ),
        n = /list|space/.test(text) ? (text.includes('200') ? 200 : 24) : text.split('\n').length;
      return Array.from({ length: n }, (_, i): SearchHit => {
        const x = songs[i % songs.length],
          h = base[i % base.length];
        return {
          ...h,
          url: `${h.url}-${i}`,
          external_id: `${h.external_id}-${i}`,
          title: `${x.artist}《${x.title}》Official MV`,
          uploader: x.artist,
          duration_ms: x.duration_ms,
          thumbnail: x.cover?.path ?? null,
          song_id: i % 9 === 3 ? x.id : null,
        };
      });
    }
    if (p === '/imports/batch') {
      const b = body as { items: ImportRequest[]; playlist_id: string | null },
        l = lists.find((x) => x.id === b.playlist_id);
      const made = b.items.map((r, i) => {
        const x = songs[i % songs.length],
          j = job(
            `j${Math.random()}`,
            r.title ?? r.shown_title ?? x.title,
            r.artist ?? x.artist,
            Date.now() + i,
            {
              temporary: r.temporary,
              state: i < 2 ? 'running' : 'queued',
              eta_ms: null,
              thumbnail: x.cover?.path,
            },
            order(r),
          );
        if (i < 2) step(j, 0.02);
        added(j, r);
        l?.items.push({
          id: `pi${Math.random()}`,
          song: null,
          job: j,
          key: null,
          added_by: me.profile.id,
          added_at: Date.now(),
        });
        return j;
      });
      jobs.unshift(...made.toReversed());
      return structuredClone(made);
    }
    if (p === '/playlists') {
      if (method !== 'POST') return lists.map((l) => view(l, false));
      const b = body as { name: string; shared?: boolean; collaborative?: boolean },
        l = playlist(`pl${Math.random()}`, b.name, [], {
          shared: b.shared ?? true,
          collaborative: b.collaborative ?? false,
          created_at: Date.now(),
        });
      lists.push(l);
      return view(l);
    }
    if (p.startsWith('/playlists/')) {
      const l = lists.find((x) => x.id === id),
        item = p.split('/')[4];
      if (!l) throw fail('not_found', 404);
      if (item) {
        if (method === 'DELETE') l.items = l.items.filter((x) => x.id !== item);
        else
          l.items = l.items.map((x) =>
            x.id === item ? { ...x, ...(body as Partial<PlaylistItem>) } : x,
          );
      } else if (p.endsWith('/items')) {
        if (method === 'POST') {
          const b = body as { song_id: string; key: number | null };
          l.items.push({
            ...entry(
              songs.find((x) => x.id === b.song_id)!,
              0,
            ),
            key: b.key,
          });
        } else {
          const o = (body as { order: string[] }).order;
          l.items.sort((a, b) => o.indexOf(a.id) - o.indexOf(b.id));
        }
      } else if (method === 'DELETE') {
        lists.splice(lists.indexOf(l), 1);
        return undefined;
      } else if (method === 'PATCH') Object.assign(l, body);
      return view(l);
    }
    if (p === '/songs/export') {
      await new Promise((r) => setTimeout(r, 600));
      return { download_url: 'data:application/zip;base64,UEsFBgAAAAAAAAAAAAAAAAAAAAAAAA==' };
    }
    if (p.startsWith('/archives/')) {
      await new Promise((r) => setTimeout(r, 900));
      if (p.endsWith('/import')) {
        const b = body as { indexes: number[]; on_duplicate: string };
        return b.indexes
          .filter((i) => !(b.on_duplicate === 'skip' && (i === 1 || i === 4)))
          .map((i) => songs[i]);
      }
      return packed(id);
    }
    if (p === '/uploads') return { upload_id: `up${Math.random()}`, name: 'x' };
    if (p === '/imports' && method === 'POST') {
      const b = body as ImportRequest,
        h =
          b.source.type === 'url'
            ? hits('').find((x) => b.source.type === 'url' && x.url === b.source.url)
            : undefined;
      const j = job(
        `j${Math.random()}`,
        b.title ??
          h?.title ??
          (b.source.type === 'url'
            ? b.source.url
            : b.source.type === 'file'
              ? b.source.path
              : '檔案'),
        b.artist ?? h?.uploader ?? '',
        Date.now(),
        { thumbnail: h?.thumbnail, temporary: b.temporary },
        order(b),
      );
      step(j, 0.02);
      added(j, b);
      jobs.unshift(j);
      return structuredClone(j);
    }
    if (p === '/imports') return structuredClone(jobs);
    if (p === '/imports/confirm') {
      await new Promise((x) => setTimeout(x, 500));
      return (body as { ids: string[] }).ids.map((x) => {
        const j = jobs.find((y) => y.id === x);
        return j
          ? { id: x, job: structuredClone(settle(j)), error: null }
          : { id: x, job: null, error: { code: 'not_found', message: 'mock', retryable: false } };
      });
    }
    if (p.startsWith('/imports/')) {
      const j = jobs.find((x) => x.id === id);
      if (!j) throw fail('not_found', 404);
      if (method === 'DELETE') {
        if (j.review || j.state === 'done' || j.state === 'failed' || j.state === 'cancelled')
          jobs.splice(jobs.indexOf(j), 1);
        else {
          j.state = 'cancelled';
          j.finished_at = Date.now();
        }
        return undefined;
      }
      if (p.endsWith('/info')) {
        const b = body as { title?: string; artist?: string; dismiss?: boolean };
        if (!b.dismiss) Object.assign(j, { title: b.title, artist: b.artist });
        j.asks_name = null;
        announce(structuredClone(j));
        return structuredClone(j);
      }
      if (p.endsWith('/models')) {
        const b = body as { answer: string; all: boolean };
        for (const x of b.all ? jobs.filter((y) => y.needs_models) : [j])
          Object.assign(x, {
            needs_models: null,
            state: b.answer === 'download' ? 'downloading_model' : 'running',
            progress: 0.4,
          });
        return structuredClone(j);
      }
      if (p.endsWith('/confirm')) {
        await new Promise((x) => setTimeout(x, 400));
        return structuredClone(settle(j, body as ConfirmRequest));
      }
      if (p.endsWith('/search')) return searchLyrics(j, find(j), body as LyricSearch);
      if (p.endsWith('/retry')) {
        if ((body as { local?: boolean } | undefined)?.local) j.host = null;
        const mode = (body as { mode?: ImportJob['mode'] } | undefined)?.mode;
        if (mode)
          Object.assign(j, { mode, stages: job('', '', '', 0, {}, order({ mode })).stages });
        j.state = 'running';
        j.error = null;
        step(j, 0.02);
      }
      return structuredClone(j);
    }
    return UNHANDLED;
  };
}
