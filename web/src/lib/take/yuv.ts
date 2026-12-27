/**
 * Convert the canvas to standard BT.709 limited range (black 16, white 235).
 * When the canvas is handed straight to the browser to encode, graphics card encoders use full
 * range (black 0, white 255). The tagging is correct, but many players ignore it, so colors come
 * out too dark or too washed out.
 */
const COLOR: VideoColorSpaceInit = {
  primaries: 'bt709',
  transfer: 'bt709',
  matrix: 'bt709',
  fullRange: false,
};
const VERT =
  '#version 300 es\nvoid main(){gl_Position=vec4(vec2(gl_VertexID%2,gl_VertexID/2)*4.-1.,0,1);}';
/**
 * Four bytes per pixel: the first h rows are luma and the last h/2 rows are interleaved chroma.
 * Chroma siting matches the H.264 default, at the left pixel of every two.
 */
const FRAG = `#version 300 es
precision highp float;precision highp int;uniform sampler2D t;uniform ivec2 s;out vec4 o;const vec3 K=vec3(.2126,.7152,.0722);
float Y(int x,int y){return (dot(texelFetch(t,ivec2(x,y),0).rgb,K)*219.+16.)/255.;}
vec2 C(vec2 p){vec2 z=vec2(s);vec3 c=(texture(t,p/z).rgb+texture(t,(p+vec2(1,0))/z).rgb)*.5;float y=dot(c,K);return (vec2((c.b-y)/1.8556,(c.r-y)/1.5748)*224.+128.)/255.;}
void main(){ivec2 p=ivec2(gl_FragCoord.xy);int x=p.x*4;if(p.y<s.y)o=vec4(Y(x,p.y),Y(x+1,p.y),Y(x+2,p.y),Y(x+3,p.y));else{float v=float(p.y-s.y)*2.+1.;o=vec4(C(vec2(x,v)),C(vec2(x+2,v)));}}`;

/** The same computation as FRAG, for devices without WebGL2. `w` and `h` are even. */
export function toNv12(rgba: Uint8ClampedArray, w: number, h: number, out: Uint8Array) {
  for (let i = 0, p = 0; i < w * h; i++, p += 4)
    out[i] = 16.5 + (0.2126 * rgba[p] + 0.7152 * rgba[p + 1] + 0.0722 * rgba[p + 2]) * (219 / 255);
  for (let y = 0, q = w * h; y < h; y += 2)
    for (let x = 0; x < w; x += 2, q += 2) {
      const m = (y * w + x) * 4,
        l = x ? m - 4 : m,
        n = m + 4,
        d = w * 4,
        at = (c: number) =>
          (rgba[l + c] +
            rgba[l + d + c] +
            2 * (rgba[m + c] + rgba[m + d + c]) +
            rgba[n + c] +
            rgba[n + d + c]) /
          8,
        r = at(0),
        b = at(2),
        Y = 0.2126 * r + 0.7152 * at(1) + 0.0722 * b;
      out[q] = 128.5 + ((b - Y) / 1.8556) * (224 / 255);
      out[q + 1] = 128.5 + ((r - Y) / 1.5748) * (224 / 255);
    }
}
/** One NV12 frame; time and duration are in seconds. */
export const frameFrom = (
  data: Uint8Array<ArrayBuffer>,
  w: number,
  h: number,
  at: number,
  length: number,
) =>
  new VideoFrame(data, {
    format: 'NV12',
    codedWidth: w,
    codedHeight: h,
    timestamp: Math.round(at * 1e6),
    duration: Math.round(length * 1e6),
    colorSpace: COLOR,
  });

/**
 * One per export. Converts on the graphics card first; when that is unavailable (no WebGL2,
 * graphics card restarted), switches to the processor, with the same colors, only slower.
 */
export class Yuv {
  private data: Uint8Array<ArrayBuffer>;
  private gl: WebGL2RenderingContext | null;
  constructor(
    private w: number,
    private h: number,
  ) {
    this.data = new Uint8Array((w * h * 3) / 2);
    try {
      this.gl = this.open();
    } catch (e) {
      console.warn('export: webgl', e);
      this.gl = null;
    }
  }
  private open(): WebGL2RenderingContext | null {
    const { w, h } = this,
      gl =
        w % 4
          ? null
          : document
              .createElement('canvas')
              .getContext('webgl2', { antialias: false, depth: false });
    if (!gl || gl.getParameter(gl.MAX_TEXTURE_SIZE) < Math.max(w, h * 1.5)) return null;
    const p = gl.createProgram();
    for (const [kind, text] of [
      [gl.VERTEX_SHADER, VERT],
      [gl.FRAGMENT_SHADER, FRAG],
    ] as const) {
      const s = gl.createShader(kind)!;
      gl.shaderSource(s, text);
      gl.compileShader(s);
      gl.attachShader(p, s);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? '');
    gl.useProgram(p);
    gl.bindVertexArray(gl.createVertexArray());
    const to = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, to);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, w / 4, h * 1.5);
    gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, to, 0);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T])
      gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE);
    for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER])
      gl.texParameteri(gl.TEXTURE_2D, k, gl.LINEAR);
    gl.uniform2i(gl.getUniformLocation(p, 's'), w, h);
    gl.viewport(0, 0, w / 4, h * 1.5);
    return gl;
  }
  /** What `canvas` currently shows. */
  frame(canvas: HTMLCanvasElement, at: number, length: number): VideoFrame {
    const { w, h, data, gl } = this;
    let ok = false;
    if (gl) {
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, canvas);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      gl.readPixels(0, 0, w / 4, h * 1.5, gl.RGBA, gl.UNSIGNED_BYTE, data);
      ok = !gl.getError() && !gl.isContextLost();
      if (!ok) this.dispose();
    }
    if (!ok) toNv12(canvas.getContext('2d')!.getImageData(0, 0, w, h).data, w, h, data);
    return frameFrom(data, w, h, at, length);
  }
  dispose() {
    this.gl?.getExtension('WEBGL_lose_context')?.loseContext();
    this.gl = null;
  }
}
