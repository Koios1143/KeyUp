export type OpusOptions = {
  /** bit/s，Opus 上限 510000 */ maxBitrate?: number;
  ptime?: 10 | 20;
  stereo?: boolean;
};
/**
 * 為歌聲調整 Opus。編碼器依「對方的描述」決定參數，所以套用在收到的 SDP 上，不改本機 SDP。
 * 關閉 DTX（避免弱音被切掉）、開 FEC、單聲道、10 ms 封包。
 */
export function tuneOpus(
  sdp: string,
  { maxBitrate = 510_000, ptime = 10, stereo = false }: OpusOptions = {},
): string {
  const eol = sdp.includes('\r\n') ? '\r\n' : '\n',
    lines = sdp.split(/\r?\n/),
    out: string[] = [];
  const pts = new Set(
    lines.map((l) => /^a=rtpmap:(\d+) opus\/48000/i.exec(l)?.[1]).filter((x) => x !== undefined),
  );
  if (!pts.size) return sdp;
  const has = new Set(
    lines.map((l) => /^a=fmtp:(\d+) /.exec(l)?.[1]).filter((x) => x !== undefined),
  );
  const want: Record<string, string> = {
    minptime: '10',
    useinbandfec: '1',
    usedtx: '0',
    stereo: stereo ? '1' : '0',
    'sprop-stereo': stereo ? '1' : '0',
    maxaveragebitrate: String(maxBitrate),
    maxplaybackrate: '48000',
  };
  const merge = (old: string) =>
    Object.entries({
      ...Object.fromEntries(
        old
          .split(';')
          .map((p) => p.trim().split('='))
          .filter((p) => p[0]),
      ),
      ...want,
    })
      .map(([k, v]) => `${k}=${v}`)
      .join(';');
  let audio = false;
  for (const l of lines) {
    if (l.startsWith('m=')) audio = l.startsWith('m=audio');
    if (audio && /^a=(max)?ptime:/.test(l)) continue;
    const f = /^a=fmtp:(\d+) (.*)$/.exec(l),
      r = /^a=rtpmap:(\d+) opus/i.exec(l);
    if (audio && f && pts.has(f[1])) out.push(`a=fmtp:${f[1]} ${merge(f[2])}`);
    else out.push(l);
    if (audio && r) {
      out.push(`a=ptime:${ptime}`);
      if (!has.has(r[1])) out.push(`a=fmtp:${r[1]} ${merge('')}`);
    }
  }
  return out.join(eol);
}
