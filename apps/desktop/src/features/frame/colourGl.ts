/**
 * The colour of the preview: the 65³ table computed in Rust, applied in
 * WebGL2 (docs/adr/0020-decisoes-da-sprint-9.md, item 19).
 *
 * The interpolation is done by hand with `texelFetch` on a 32-bit float
 * texture, in the formula of FFmpeg's `lut3d=interp=trilinear`: the input
 * is clipped to the table, then interpolated along red, green and blue in
 * that order. The hardware's linear filter is not used, since some GPUs
 * weigh it with 8 bits.
 */

const VERTEX = `#version 300 es
in vec2 corner;
void main() {
  gl_Position = vec4(corner, 0.0, 1.0);
}
`;

const FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler3D;
uniform sampler2D picture;
uniform sampler3D table;
uniform int size;
uniform int height;
// 0: trilinear, as lut3d. 1: nearest point, a control of the measurement.
uniform int mode;
out vec4 colour;

vec3 at(ivec3 point) {
  return texelFetch(table, point, 0).rgb;
}

void main() {
  // Row 0 of the picture is its top line; row 0 of the canvas, its bottom.
  ivec2 pixel = ivec2(gl_FragCoord.xy);
  pixel.y = height - 1 - pixel.y;
  vec3 rgb = texelFetch(picture, pixel, 0).rgb;
  float last = float(size - 1);
  vec3 scaled = clamp(rgb * last, 0.0, last);
  if (mode == 1) {
    colour = vec4(at(ivec3(floor(scaled + 0.5))), 1.0);
    return;
  }
  ivec3 low = ivec3(scaled);
  ivec3 high = min(low + 1, ivec3(size - 1));
  vec3 d = scaled - vec3(low);
  vec3 c000 = at(low);
  vec3 c100 = at(ivec3(high.x, low.y, low.z));
  vec3 c010 = at(ivec3(low.x, high.y, low.z));
  vec3 c110 = at(ivec3(high.x, high.y, low.z));
  vec3 c001 = at(ivec3(low.x, low.y, high.z));
  vec3 c101 = at(ivec3(high.x, low.y, high.z));
  vec3 c011 = at(ivec3(low.x, high.y, high.z));
  vec3 c111 = at(ivec3(high.x, high.y, high.z));
  vec3 c00 = mix(c000, c100, d.r);
  vec3 c10 = mix(c010, c110, d.r);
  vec3 c01 = mix(c001, c101, d.r);
  vec3 c11 = mix(c011, c111, d.r);
  vec3 c0 = mix(c00, c10, d.g);
  vec3 c1 = mix(c01, c11, d.g);
  colour = vec4(mix(c0, c1, d.b), 1.0);
}
`;

export type Interpolation = "trilinear" | "nearest";

function compile(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader {
  const shader = gl.createShader(type);
  if (shader === null) throw new Error("WebGL2: no shader");
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (gl.getShaderParameter(shader, gl.COMPILE_STATUS) !== true) {
    throw new Error(`WebGL2: ${gl.getShaderInfoLog(shader) ?? "the shader does not compile"}`);
  }
  return shader;
}

/** Draws pictures through a colour table on one canvas. */
export class ColourRenderer {
  private readonly gl: WebGL2RenderingContext;
  private readonly program: WebGLProgram;
  private readonly picture: WebGLTexture;
  private readonly table: WebGLTexture;
  private size = 0;
  private mode: Interpolation = "trilinear";

  /** Fails with a message when the canvas has no WebGL2: the caller says so. */
  constructor(private readonly canvas: HTMLCanvasElement | OffscreenCanvas) {
    const gl = canvas.getContext("webgl2", {
      antialias: false,
      premultipliedAlpha: false,
      preserveDrawingBuffer: true,
    }) as WebGL2RenderingContext | null;
    if (gl === null) throw new Error("WebGL2 is not available");
    this.gl = gl;
    const program = gl.createProgram();
    gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, VERTEX));
    gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, FRAGMENT));
    gl.linkProgram(program);
    if (gl.getProgramParameter(program, gl.LINK_STATUS) !== true) {
      throw new Error(`WebGL2: ${gl.getProgramInfoLog(program) ?? "the program does not link"}`);
    }
    this.program = program;
    gl.useProgram(program);
    // Two triangles over the whole canvas.
    const corners = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, corners);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    const corner = gl.getAttribLocation(program, "corner");
    gl.enableVertexAttribArray(corner);
    gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
    this.picture = this.texture(gl.TEXTURE_2D, 0);
    this.table = this.texture(gl.TEXTURE_3D, 1);
    gl.uniform1i(gl.getUniformLocation(program, "picture"), 0);
    gl.uniform1i(gl.getUniformLocation(program, "table"), 1);
  }

  private texture(target: number, unit: number): WebGLTexture {
    const gl = this.gl;
    const texture = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(target, texture);
    // `texelFetch` never filters; NEAREST keeps a float texture complete.
    gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(target, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(target, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return texture;
  }

  /**
   * The table: `size`³ points of three floats, red fastest, as Rust
   * writes it (`ae_frame::colour::grid_binary_file`).
   */
  setTable(data: Float32Array, size: number): void {
    if (data.length !== size * size * size * 3) {
      throw new Error(`a colour table of ${size}³ points has ${data.length / 3}`);
    }
    const gl = this.gl;
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_3D, this.table);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGB32F, size, size, size, 0, gl.RGB, gl.FLOAT, data);
    this.size = size;
  }

  setInterpolation(mode: Interpolation): void {
    this.mode = mode;
  }

  get hasTable(): boolean {
    return this.size > 0;
  }

  /** Draws `source` (a video frame or a picture) through the table. */
  draw(source: TexImageSource, width: number, height: number): void {
    const gl = this.gl;
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.picture);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, source);
    this.run(width, height);
  }

  /** Draws `rgb` (`width`×`height` pixels, three bytes each, top line first). */
  drawRgb(rgb: Uint8Array, width: number, height: number): void {
    const gl = this.gl;
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.picture);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB8, width, height, 0, gl.RGB, gl.UNSIGNED_BYTE, rgb);
    this.run(width, height);
  }

  private run(width: number, height: number): void {
    const gl = this.gl;
    if (this.canvas.width !== width) this.canvas.width = width;
    if (this.canvas.height !== height) this.canvas.height = height;
    gl.viewport(0, 0, width, height);
    gl.useProgram(this.program);
    gl.uniform1i(gl.getUniformLocation(this.program, "size"), this.size);
    gl.uniform1i(gl.getUniformLocation(this.program, "height"), height);
    gl.uniform1i(gl.getUniformLocation(this.program, "mode"), this.mode === "nearest" ? 1 : 0);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  /** The canvas as RGB bytes, top line first: what the measurement reads. */
  readRgb(): Uint8Array {
    const gl = this.gl;
    const { width, height } = this.canvas;
    const rgba = new Uint8Array(width * height * 4);
    gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
    const rgb = new Uint8Array(width * height * 3);
    for (let y = 0; y < height; y += 1) {
      // readPixels gives the bottom line first.
      const from = (height - 1 - y) * width * 4;
      const to = y * width * 3;
      for (let x = 0; x < width; x += 1) {
        rgb[to + x * 3] = rgba[from + x * 4] ?? 0;
        rgb[to + x * 3 + 1] = rgba[from + x * 4 + 1] ?? 0;
        rgb[to + x * 3 + 2] = rgba[from + x * 4 + 2] ?? 0;
      }
    }
    return rgb;
  }
}

/** Reads the table Rust serves: little-endian 32-bit floats. */
export async function fetchTable(url: string, size: number): Promise<Float32Array> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`colour table: HTTP ${response.status}`);
  const buffer = await response.arrayBuffer();
  const data = new Float32Array(buffer);
  if (data.length !== size * size * size * 3) {
    throw new Error(`colour table: ${buffer.byteLength} bytes for ${size}³ points`);
  }
  return data;
}
