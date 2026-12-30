import {
  AudioLines,
  Boxes,
  Code,
  Download,
  Gauge,
  Info,
  Library,
  MonitorSpeaker,
  Palette,
  PartyPopper,
  Share2,
  UserRound,
  Users,
  Wifi,
} from '@lucide/svelte';
import { t, type Key } from '@/lib/i18n';
import type zh from '@/lib/i18n/zh-Hant';

export type ItemId = keyof (typeof zh)['settings']['items'];
export type SectionId = keyof (typeof zh)['settings']['section'];
type Section = {
  id: SectionId;
  icon: typeof Info;
  /** Visible to everyone */
  open?: boolean;
  /** Also visible to people with an account */
  member?: boolean;
  items: ItemId[];
  /** Extra search terms */
  words?: string;
  /** Content is on another page: the left list links straight to it */
  href?: string;
  /** Items on that page */
  links?: { id: string; l: Key; h?: Key }[];
};
const own = (id: string, l: Key, h?: Key) => ({ id, l, h });

/** The left list and the search index. Add new settings here too, so that search finds them. */
export const SECTIONS: Section[] = [
  {
    id: 'scenario',
    icon: MonitorSpeaker,
    items: [
      'scenario',
      'start',
      'host_name',
      'f_microphone',
      'f_phone_mic',
      'f_scoring',
      'f_video',
      'f_phone_remote',
      'f_online_rooms',
      'f_online_import',
      'f_accounts',
      'f_approve_accounts',
      'f_guests',
      'f_recording',
      'f_public_api',
    ],
    words:
      '線上房間 在线房间 online rooms オンラインルーム 派對 客廳 朋友 伺服器 派对 客厅 服务器 party friends server パーティー',
  },
  {
    id: 'audio',
    icon: AudioLines,
    items: [
      'engine',
      'output',
      'master',
      'exclusive',
      'buffer',
      'wiring',
      'wiring_fx',
      'mics',
      'fx',
      'monitor',
      'bleed',
      'guard',
      'latency',
      'sound_delay',
      'screen_delay',
      'video_offset',
    ],
    words:
      'WASAPI 耳機 喇叭 mic 嘯叫 回授 擴大機 混音器 包廂 AUX REC OUT HDMI 電視 耳机 啸叫 功放 混音器 電視 headphones earphones speaker mixer amplifier feedback howling イヤホン ヘッドホン スピーカー アンプ ミキサー ハウリング テレビ',
  },
  { id: 'scoring', icon: Gauge, items: ['f_scoring', 'difficulty'] },
  {
    id: 'models',
    icon: Boxes,
    items: [
      'hardware',
      'tier',
      'languages',
      'model_folder',
      'models',
      'wait_vram',
      'min_vram',
      'split_backing',
      'read_titles',
      'overrides',
      'mirror',
      'python',
    ],
    words:
      '語言 台語 粵語 下載 硬碟 路徑 GPU VRAM AI 硬盘 语言 闽南语 粤语 下载 显卡 language download disk drive path graphics card ディスク 言語 ダウンロード グラフィックボード',
  },
  {
    id: 'share',
    icon: Share2,
    items: [
      'library_at',
      'download_how',
      'keep_gb',
      'compute',
      'prefer',
      'offline',
      'share_on',
      'share_library',
      'share_process',
      'share_code',
      'share_clients',
      'share_lists',
      'share_keep',
    ],
    words:
      '分享運算 運算主機 歌曲庫 配對 遠端 GPU 筆電 離線 同步 配对 远程 笔记本 离线 remote pairing laptop server offline sync ペアリング サーバー オフライン 同期 ノートPC',
  },
  {
    id: 'import',
    icon: Download,
    items: [
      'simple_mode',
      'confirm',
      'height',
      'keep_original',
      'lyric_mode',
      'providers',
      'jobs',
      'music_servers',
      'cookies',
      'proxy',
      'ytdlp',
    ],
  },
  {
    id: 'personal',
    icon: UserRound,
    open: true,
    href: '/me?f=all',
    items: [],
    links: [
      own('confirm_first', 'profile.singer.confirm_first', 'profile.singer.confirm_first_hint'),
      own('stage_back', 'profile.singer.stage_back', 'profile.singer.stage_back_hint'),
      own('stage_leave', 'profile.singer.stage_leave', 'profile.singer.stage_leave_hint'),
      own('fill_in', 'profile.singer.fill_in', 'profile.singer.fill_in_hint'),
      own('guide', 'profile.singer.guide', 'profile.singer.guide_hint'),
      own('record', 'profile.singer.record', 'profile.singer.record_hint'),
      own('public', 'profile.singer.public', 'profile.singer.public_hint'),
      own('fx', 'profile.singer.fx', 'profile.singer.fx_hint'),
      own('pin', 'profile.singer.pin'),
    ],
  },
  {
    id: 'appearance',
    icon: Palette,
    open: true,
    items: [
      'language',
      'preset',
      'colors',
      'glass_opacity',
      'glass_blur',
      'radius',
      'density',
      'motion',
      'skin',
      'skin_volume',
      'song_row',
      'pitch_style',
      'pitch_height',
      'seconds_ahead',
      'tail',
      'start_line',
      'grid',
      'judge',
      'techniques',
      'technique_count',
      'technique_style',
      'technique_side',
      'lyric_layout',
      'lyric_scale',
      'lyric_font',
      'ruby',
      'chinese_reading',
      'roman',
      'translation',
      'outline',
      'idle_opacity',
      'backdrop',
      'subtitles',
      'dim',
      'clean_video',
      'stage_layout',
      'bg_on',
      'bg_when',
      'bg_seconds',
      'bg_shuffle',
      'bg_files',
      'theme_file',
      'ui_reset',
      'ui_default',
    ],
  },
  {
    id: 'network',
    icon: Wifi,
    items: ['lan', 'urls', 'room_code', 'https', 'public_url', 'ice', 'port', 'https_port'],
    words:
      'QR 憑證 Tailscale 通道 邀請 朋友 外面 邀请 invite friends 招待 友だち 通道 tunnel ICE STUN TURN 線上房間 通話 证书 二维码 局域网 certificate tunnel firewall internet 証明書 トンネル インターネット スマホ',
  },
  {
    id: 'party',
    icon: PartyPopper,
    items: [
      'fair_queue',
      'autoplay',
      'stage_tuning',
      'countdown',
      'max_queue',
      'max_per_person',
      'max_list_songs',
      'max_song_minutes',
      'keep_requests',
      'allow_duplicates',
      'show_result',
      'reactions',
      'can_skip',
      'can_insert',
      'can_reorder',
      'can_control',
      'can_sing',
      'can_clear',
      'can_lock',
      'can_once',
      'can_import',
    ],
  },
  {
    id: 'users',
    icon: Users,
    items: [
      'my_pin',
      'f_accounts',
      'f_approve_accounts',
      'f_guests',
      'users',
      'add_user',
      'def_guide',
      'def_fill',
    ],
    words: '密碼 密码 password account アカウント パスワード 暗証番号',
  },
  {
    id: 'library',
    icon: Library,
    items: ['path', 'rescan', 'usage', 'limit', 'backup', 'restore', 'backup_copies'],
    words:
      '備份 還原 backup restore 匯出 換電腦 备份 还原 导出 export migrate move disk バックアップ 復元 書き出し 引っ越し',
  },
  { id: 'api', icon: Code, member: true, items: ['f_public_api', 'tokens', 'token', 'docs'] },
  {
    id: 'about',
    icon: Info,
    open: true,
    items: [
      'version',
      ...('karaDesktop' in globalThis ? (['auto_update', 'desktop'] as const) : []),
      'licenses',
    ],
    words: 'update 更新 新版 升級 升级 アップデート',
  },
];
/** Search terms for individual items, such as former names. */
const WORDS: Partial<Record<ItemId, string>> = {
  skin: 'skin スキン 皮膚 皮肤 佈景 主題 kuskin css',
  skin_volume: 'skin 音效 效果音 sound effect volume 音量',
  language: 'language 語言 语言 言語 english 日本語 中文',
  lyric_mode:
    'ASR 辨識 聽寫 語音辨識 模型 自創曲 transcribe speech 听写 识别 聞き取り 音声認識 文字起こし',
  music_servers:
    'jellyfin navidrome subsonic opensubsonic plex nas 音樂伺服器 音乐服务器 專輯 专辑 album music server 音楽サーバー',
  reactions:
    '表情 emoji 特效 互動 愛心 鼓掌 表情符號 互动 爱心 effects applause リアクション 絵文字 拍手',
  fair_queue: '公平排隊 大家輪流 輪唱 round robin fair queue 公平 排队 輪番 順番',
  ...Object.fromEntries(
    (
      [
        'can_skip',
        'can_insert',
        'can_reorder',
        'can_control',
        'can_sing',
        'can_clear',
        'can_lock',
        'can_once',
        'can_import',
      ] as const
    ).map((k) => [
      k,
      '權限 訪客 成員 擁有者 管理員 权限 访客 所有者 permission guest owner admin 権限 ゲスト オーナー',
    ]),
  ),
};
export const label = (id: ItemId) => t(`settings.items.${id}.l` as Key);
export const hint = (id: ItemId) => t(`settings.items.${id}.h` as Key);

/** `member` is someone who has an account while the public API is enabled. */
export const canOpen = (s: Section, owner: boolean, member: boolean) =>
  owner || !!s.open || (!!s.member && member);

/** Owner-only items within categories that others can also see. */
const OWNER: ItemId[] = [
  'f_public_api',
  'auto_update',
  'ui_default',
  'bg_on',
  'bg_when',
  'bg_seconds',
  'bg_shuffle',
  'bg_files',
];
const norm = (s: string) => s.normalize('NFKC').toLowerCase();
export type Found = {
  section: SectionId;
  /** URL when the content is on another page */
  href?: string;
  id: string;
  label: string;
  hint: string;
};
/** Every word must appear in the name, description or category; name matches rank first. */
export function find(q: string, owner: boolean, member = false): Found[] {
  const words = norm(q).split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const out: (Found & { rank: number })[] = [];
  for (const s of SECTIONS) {
    if (!canOpen(s, owner, member)) continue;
    for (const x of s.links ?? []) {
      const l = norm(t(x.l)),
        h = x.h ? t(x.h) : '';
      if (words.every((w) => `${l} ${norm(h)} ${norm(t(`settings.section.${s.id}`))}`.includes(w)))
        out.push({
          section: s.id,
          href: `/me?f=${x.id}`,
          id: x.id,
          label: t(x.l),
          hint: h,
          rank: words.every((w) => l.includes(w)) ? 0 : 1,
        });
    }
    for (const id of s.items) {
      if (!owner && OWNER.includes(id)) continue;
      const l = norm(label(id)),
        all = `${l} ${norm(hint(id))} ${norm(t(`settings.section.${s.id}`))} ${norm(s.words ?? '')} ${norm(WORDS[id] ?? '')} ${id}`;
      if (words.every((w) => all.includes(w)))
        out.push({
          section: s.id,
          id,
          label: label(id),
          hint: hint(id),
          rank: words.every((w) => l.includes(w)) ? 0 : 1,
        });
    }
  }
  return out.sort((a, b) => a.rank - b.rank);
}
