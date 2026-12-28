/** Turn a score into wording that is understandable at a glance. */
export type Trust = 'high' | 'mid' | 'low';
export const trust = (v: number): Trust => (v >= 0.9 ? 'high' : v >= 0.8 ? 'mid' : 'low');
export type Format = 'plain' | 'lrc' | 'elrc' | 'ttml' | 'ass' | 'srt' | 'yrc' | 'ultrastar';
/**
 * Detect the format of pasted lyrics, only to tell the user; actual parsing happens on the server.
 */
export function sniff(text: string): Format {
  if (/<tt[\s>]/i.test(text)) return 'ttml';
  if (/^\s*\[Script Info\]|^Dialogue:/im.test(text)) return 'ass';
  if (/\d{1,2}:\d{2}:\d{2}[,.]\d{3}\s*-->/.test(text)) return 'srt';
  if (/^#(TITLE|BPM|GAP):/im.test(text)) return 'ultrastar';
  if (/^\[\d+,\d+\].*\(\d+,\d+/m.test(text)) return 'yrc';
  if (/\[\d{1,3}:\d{2}([.:]\d{1,3})?\]/.test(text))
    return /<\d{1,3}:\d{2}[.:]\d{1,3}>/.test(text) ? 'elrc' : 'lrc';
  return 'plain';
}
