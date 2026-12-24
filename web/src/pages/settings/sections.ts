import { AudioLines, Boxes, Code, Download, Gauge, Info, Library, MonitorSpeaker, Palette, PartyPopper, Share2, UserRound, Users, Wifi } from '@lucide/svelte';
import { t, type Key } from '@/lib/i18n';
import type zh from '@/lib/i18n/zh-Hant';

export type ItemId = keyof (typeof zh)['settings']['items'];
export type SectionId = keyof (typeof zh)['settings']['section'];
type Section = { id: SectionId; icon: typeof Info; /** 所有人都能看 */ open?: boolean; /** 有帳號的人也能看 */ member?: boolean; items: ItemId[]; /** 額外搜尋詞 */ words?: string; /** 內容在別的頁面：左側清單直接連過去 */ href?: string; /** 那個頁面上的項目 */ links?: { id: string; l: Key; h?: Key }[] };
const own = (id: string, l: Key, h?: Key) => ({ id, l, h });

/** 左側清單與搜尋索引。新增設定時同時加到這裡，搜尋才找得到。 */
export const SECTIONS: Section[] = [
  { id: 'scenario', icon: MonitorSpeaker, items: ['scenario', 'host_name', 'f_microphone', 'f_scoring', 'f_video', 'f_phone_remote', 'f_online_rooms', 'f_online_import', 'f_accounts', 'f_approve_accounts', 'f_guests', 'f_recording', 'f_public_api'] },
  { id: 'audio', icon: AudioLines, items: ['engine', 'output', 'master', 'exclusive', 'buffer', 'wiring', 'wiring_fx', 'mics', 'fx', 'monitor', 'bleed', 'guard', 'latency', 'sound_delay', 'screen_delay', 'video_offset'], words: 'WASAPI 耳機 喇叭 mic 嘯叫 回授 擴大機 混音器 包廂 AUX REC OUT HDMI 電視' },
  { id: 'scoring', icon: Gauge, items: ['f_scoring', 'difficulty'] },
  { id: 'models', icon: Boxes, items: ['hardware', 'tier', 'languages', 'models', 'wait_vram', 'min_vram', 'split_backing', 'read_titles', 'overrides', 'mirror', 'python'], words: '語言 台語 粵語 下載 GPU VRAM AI' },
  { id: 'share', icon: Share2, items: ['library_at', 'download_how', 'compute', 'prefer', 'offline', 'share_on', 'share_library', 'share_process', 'share_code', 'share_clients', 'share_lists', 'share_keep'], words: '分享運算 運算主機 歌曲庫 配對 遠端 GPU 筆電 離線 同步' },
  { id: 'import', icon: Download, items: ['confirm', 'height', 'keep_original', 'lyric_mode', 'providers', 'jobs', 'cookies', 'proxy', 'ytdlp'] },
  { id: 'personal', icon: UserRound, open: true, href: '/me?f=all', items: [], links: [own('auto_key', 'profile.singer.auto_key', 'profile.singer.auto_key_hint'), own('confirm_add', 'profile.singer.confirm_add', 'profile.singer.confirm_add_hint'), own('fill_in', 'profile.singer.fill_in', 'profile.singer.fill_in_hint'), own('guide', 'profile.singer.guide', 'profile.singer.guide_hint'), own('record', 'profile.singer.record', 'profile.singer.record_hint'), own('public', 'profile.singer.public', 'profile.singer.public_hint'), own('fx', 'profile.singer.fx', 'profile.singer.fx_hint'), own('pin', 'profile.singer.pin')] },
  { id: 'appearance', icon: Palette, open: true, items: ['preset', 'colors', 'glass_opacity', 'glass_blur', 'radius', 'density', 'motion', 'pitch_style', 'pitch_height', 'seconds_ahead', 'tail', 'grid', 'judge', 'lyric_layout', 'lyric_scale', 'lyric_font', 'ruby', 'chinese_reading', 'roman', 'translation', 'outline', 'idle_opacity', 'backdrop', 'subtitles', 'dim', 'clean_video', 'stage_layout', 'bg_on', 'bg_when', 'bg_seconds', 'bg_shuffle', 'bg_files', 'theme_file', 'ui_reset', 'ui_default'] },
  { id: 'network', icon: Wifi, items: ['lan', 'urls', 'room_code', 'https', 'public_url', 'ice', 'port', 'https_port'], words: 'QR 憑證 Tailscale 通道 tunnel ICE STUN TURN 線上房間 通話' },
  { id: 'party', icon: PartyPopper, items: ['fair_queue', 'autoplay', 'countdown', 'max_per_person', 'allow_duplicates', 'show_result', 'can_skip', 'can_insert', 'can_reorder', 'can_control', 'can_clear', 'can_lock', 'can_import'] },
  { id: 'users', icon: Users, items: ['my_pin', 'f_accounts', 'f_approve_accounts', 'f_guests', 'users', 'add_user', 'def_guide', 'def_fill', 'def_key'], words: '密碼' },
  { id: 'library', icon: Library, items: ['path', 'rescan', 'usage', 'limit', 'backup', 'restore', 'backup_copies'], words: '備份 還原 backup restore 匯出 換電腦' },
  { id: 'api', icon: Code, member: true, items: ['f_public_api', 'tokens', 'token', 'docs'] },
  { id: 'about', icon: Info, open: true, items: ['version', ...('karaDesktop' in globalThis ? (['desktop'] as const) : []), 'licenses'] },
];
/** 個別項目的搜尋詞，例如以前的名稱。 */
const WORDS: Partial<Record<ItemId, string>> = { lyric_mode: 'ASR 辨識 聽寫 語音辨識 模型 自創曲 transcribe speech', fair_queue: '公平排隊 大家輪流 輪唱 round robin fair queue', ...Object.fromEntries((['can_skip', 'can_insert', 'can_reorder', 'can_control', 'can_clear', 'can_lock', 'can_import'] as const).map((k) => [k, '權限 訪客 成員 擁有者 管理員'])) };
export const label = (id: ItemId) => t(`settings.items.${id}.l` as Key);
export const hint = (id: ItemId) => t(`settings.items.${id}.h` as Key);

/** `member` 是有帳號、而且公開 API 已開啟的人。 */
export const canOpen = (s: Section, owner: boolean, member: boolean) => owner || !!s.open || (!!s.member && member);

/** 其他人也能看的分類裡，只給擁有者的項目。 */
const OWNER: ItemId[] = ['f_public_api', 'ui_default', 'bg_on', 'bg_when', 'bg_seconds', 'bg_shuffle', 'bg_files'];
const norm = (s: string) => s.normalize('NFKC').toLowerCase();
export type Found = { section: SectionId; /** 內容在別的頁面時的網址 */ href?: string; id: string; label: string; hint: string };
/** 每個詞都要出現在名稱、說明或分類中；名稱符合的排前面。 */
export function find(q: string, owner: boolean, member = false): Found[] {
  const words = norm(q).split(/\s+/).filter(Boolean); if (!words.length) return [];
  const out: (Found & { rank: number })[] = [];
  for (const s of SECTIONS) {
    if (!canOpen(s, owner, member)) continue;
    for (const x of s.links ?? []) {
      const l = norm(t(x.l)), h = x.h ? t(x.h) : '';
      if (words.every((w) => `${l} ${norm(h)} ${norm(t(`settings.section.${s.id}`))}`.includes(w))) out.push({ section: s.id, href: `/me?f=${x.id}`, id: x.id, label: t(x.l), hint: h, rank: words.every((w) => l.includes(w)) ? 0 : 1 });
    }
    for (const id of s.items) {
      if (!owner && OWNER.includes(id)) continue;
      const l = norm(label(id)), all = `${l} ${norm(hint(id))} ${norm(t(`settings.section.${s.id}`))} ${norm(s.words ?? '')} ${norm(WORDS[id] ?? '')} ${id}`;
      if (words.every((w) => all.includes(w))) out.push({ section: s.id, id, label: label(id), hint: hint(id), rank: words.every((w) => l.includes(w)) ? 0 : 1 });
    }
  }
  return out.sort((a, b) => a.rank - b.rank);
}
