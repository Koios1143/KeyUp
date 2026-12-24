// AudioWorkletGlobalScope has no TextEncoder/TextDecoder in most browsers, and the generated glue
// needs both while it loads. Installed only where missing. Lone surrogates become U+FFFD.
if (typeof globalThis.TextEncoder === 'undefined') {
  globalThis.TextEncoder = class TextEncoder {
    get encoding() { return 'utf-8'; }
    encode(text = '') {
      const out = [];
      for (const ch of String(text)) {
        let c = ch.codePointAt(0);
        if (c >= 0xd800 && c <= 0xdfff) c = 0xfffd;
        if (c < 0x80) out.push(c);
        else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
        else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
        else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
      }
      return Uint8Array.from(out);
    }
    encodeInto(text, target) {
      let read = 0, written = 0;
      for (const ch of String(text)) {
        const bytes = this.encode(ch);
        if (written + bytes.length > target.length) break;
        target.set(bytes, written);
        written += bytes.length;
        read += ch.length;
      }
      return { read, written };
    }
  };
}
if (typeof globalThis.TextDecoder === 'undefined') {
  globalThis.TextDecoder = class TextDecoder {
    get encoding() { return 'utf-8'; }
    decode(input) {
      if (!input) return '';
      const b = input instanceof Uint8Array ? input : new Uint8Array(input.buffer ?? input, input.byteOffset ?? 0, input.byteLength);
      let out = '';
      for (let i = 0; i < b.length;) {
        const c = b[i];
        const n = c < 0x80 ? 0 : c >= 0xc2 && c < 0xe0 ? 1 : c >= 0xe0 && c < 0xf0 ? 2 : c >= 0xf0 && c < 0xf5 ? 3 : -1;
        let p = n === 0 ? c : n < 0 ? -1 : c & (0x3f >> n);
        for (let k = 1; k <= n && p >= 0; k++) p = (b[i + k] & 0xc0) === 0x80 ? (p << 6) | (b[i + k] & 63) : -1;
        if (p < 0) { out += '\ufffd'; i += 1; continue; }
        out += String.fromCodePoint(p);
        i += n + 1;
      }
      return out;
    }
  };
}
