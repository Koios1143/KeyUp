import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiFail, useMock, type Chart, type ImportJob, type LyricConflict, type MockIo } from '@/lib/api';
import { fingerprint } from './draft';
import * as L from './lyrics';
import { lineText } from './model';
import { Editor } from './store.svelte';

/** 與伺服器相同的規則：帶了版本而版本不同時回 409，不寫入。 */
class Server {
  chart: Chart | null = { song_id: 's', version: 1, offset_ms: 0, beats_ms: [], downbeats_ms: [], notes: [], lines: ['燈還亮著', '等下一班'].map((x, i) => line(`l${i}`, x, 1000 + i * 3000)) };
  conflicts: LyricConflict[] = [{ id: 'c0', line_id: 'l0', start_ms: 1600, end_ms: 1900, source_text: '亮', heard_text: '量', use_heard: false, confidence: 0.5, resolved: false }];
  log: string[] = []; jobs = 0;
  /** 在下一個要求到達前執行，模擬別人剛好存檔。 */
  before: ((what: string) => void) | null = null;
  tag = () => (this.chart ? `"${fingerprint(this.chart)}"` : '""');
  someoneElse(text: string) { this.chart = { ...(this.chart ?? { song_id: 's', version: 1, offset_ms: 0, beats_ms: [], downbeats_ms: [], notes: [], lines: [] }), lines: [...(this.chart?.lines ?? []), line(`x${text}`, text, 20000)] }; }
  handle = async (method: string, path: string, body: unknown, io: MockIo): Promise<unknown> => {
    const p = path.replace('/songs/s', ''), what = `${method} ${p}`; this.before?.(what);
    if (method !== 'GET' && io.tag !== null && io.tag !== this.tag()) { this.log.push(`409 ${p}`); throw fail('conflict', 409); }
    if (method !== 'GET') this.log.push(what);
    if (p === '') return { id: 's', title: 't', artist: 'a', duration_ms: 60000, mode: 'full', stems: {}, readiness: {}, quality: {} };
    if (p === '/chart') { if (method === 'PUT') this.chart = structuredClone(body as Chart); if (!this.chart) throw fail('not_found', 404); io.tag = this.tag(); return structuredClone(this.chart); }
    if (p === '/conflicts') return structuredClone(this.conflicts);
    if (p.startsWith('/conflicts/')) { const heard = (body as { use_heard: boolean }).use_heard; this.conflicts = this.conflicts.map((c) => ({ ...c, use_heard: heard, resolved: true })); this.chart!.lines[0].tokens[2].text = heard ? '量' : '亮'; io.tag = this.tag(); return this.conflicts; }
    if (p === '/lyrics/apply') { this.jobs++; return { id: 'j', song_id: 's', state: 'running', progress: 0 } as ImportJob; }
    if (path === '/imports') return [];
    throw fail('not_found', 404);
  };
}
const fail = (code: 'conflict' | 'not_found', status: number) => new ApiFail({ code, message: '', retryable: false }, status);
const line = (id: string, text: string, at: number): Chart['lines'][number] => ({ id, start_ms: at, end_ms: at + 1200, part: 'a', background: false, origin: 'lrclib', confidence: 1, translations: {}, tokens: [...text].map((c, i) => ({ text: c, start_ms: at + i * 300, end_ms: at + (i + 1) * 300, confidence: 1 })) });
const texts = (s: Server) => s.chart!.lines.map((l) => l.tokens.map((x) => x.text).join(''));

vi.stubGlobal('requestAnimationFrame', () => 0); vi.stubGlobal('cancelAnimationFrame', () => {});
let s: Server, ed: Editor;
beforeEach(async () => { vi.useFakeTimers(); s = new Server(); useMock(s.handle); ed = new Editor('s'); await ed.load(); expect(ed.phase).toBe('ready'); });
afterEach(() => { ed.dispose(); vi.useRealTimers(); });
const rename = (text: string) => ed.run('x', L.setText(ed.doc, 'l1', text));

describe('two people editing one song', () => {
  it('sends the version it read, and the new one after every change', async () => {
    ed.run('x', L.resolveConflict(ed.doc, 'c0', true, 'lrclib')); expect(await ed.save()).toBe(true);
    rename('等最後一班'); expect(await ed.save()).toBe(true);
    expect(s.log).toEqual(['POST /conflicts/c0', 'PUT /chart', 'PUT /chart']); expect(texts(s)).toEqual(['燈還量著', '等最後一班']);
  });
  it('asks when the chart changes just before a conflict is resolved', async () => {
    ed.run('x', L.resolveConflict(ed.doc, 'c0', true, 'lrclib')); s.before = (w) => { if (w.startsWith('POST')) { s.before = null; s.someoneElse('別人'); } };
    expect(await ed.save()).toBe(false); expect(ed.clash?.lines).toBe(2); expect(s.log).toEqual(['409 /conflicts/c0']); expect(texts(s)).toContain('別人');
    await ed.takeMine(); expect(ed.clash).toBeNull(); expect(ed.dirty).toBe(false); expect(texts(s)).toEqual(['燈還量著', '等下一班']);
  });
  it('asks when the chart changes between resolving and saving', async () => {
    ed.run('x', L.resolveConflict(ed.doc, 'c0', true, 'lrclib')); let n = 0; s.before = (w) => { if (w === 'GET /chart' && ++n === 2) s.someoneElse('別人'); };
    expect(await ed.save()).toBe(false); expect(ed.clash).not.toBeNull(); expect(s.log).toEqual(['POST /conflicts/c0']); expect(texts(s)).toContain('別人');
  });
  it('overwrites only the version that was shown', async () => {
    rename('我的'); s.someoneElse('甲'); expect(await ed.save()).toBe(false); s.someoneElse('乙');
    await ed.takeMine(); expect(ed.clash).not.toBeNull(); expect(texts(s)).toEqual(['燈還亮著', '等下一班', '甲', '乙']);
    await ed.takeMine(); expect(ed.clash).toBeNull(); expect(texts(s)).toEqual(['燈還亮著', '我的']);
  });
  it('asks before replacing lyrics that someone changed, and can go on', async () => {
    s.someoneElse('別人'); expect(await ed.applyLyrics({ text: '新歌詞' })).toBe('clash'); expect(s.jobs).toBe(0); expect(ed.clash?.lines).toBe(1);
    await ed.takeMine(); expect(s.jobs).toBe(1); expect(ed.clash).toBeNull(); expect(ed.job?.id).toBe('j');
  });
  it('keeps their version when chosen, without starting a job', async () => {
    s.someoneElse('別人'); await ed.applyLyrics({ text: '新歌詞' }); await ed.takeTheirs();
    expect(s.jobs).toBe(0); expect(ed.dirty).toBe(false); expect(ed.doc.lines.map(lineText)).toContain('別人');
    expect(await ed.applyLyrics({ text: '新歌詞' })).toBe(true); expect(s.jobs).toBe(1);
  });
  it('notices lyrics added while there were none', async () => {
    ed.dispose(); s.chart = null; ed = new Editor('s'); await ed.load(); expect(ed.phase).toBe('missing');
    s.someoneElse('別人'); expect(await ed.applyLyrics({ text: '新歌詞' })).toBe('clash'); expect(s.jobs).toBe(0);
    await ed.takeTheirs(); expect(ed.phase).toBe('ready'); expect(ed.doc.lines.map(lineText)).toEqual(['別人']);
  });
});
