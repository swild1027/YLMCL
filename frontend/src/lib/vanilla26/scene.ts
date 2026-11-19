import {
  imageAsset,
  vanillaFont,
  labelVertices,
  type VanillaFont,
} from "./font";
import { shaderProgram, texture } from "./gl";
import { multiply, perspective, orbit } from "./math";
import { playerVertices } from "./geometry";
import { VANILLA_26_2 as V } from "./profile";
import { inventoryPose, inventoryProjection } from "./inventory";

export interface View {
  name: string;
  source: string;
  slim: boolean;
  layers: boolean;
  yaw: number;
  pitch: number;
  bodyYaw: number;
  headYaw: number;
  headPitch: number;
  distance: number;
  inventory?: boolean;
}
/** Demand-driven renderer. No animation clock and no background frame loop. */
export class VanillaScene {
  private gl: WebGL2RenderingContext;
  private program: WebGLProgram;
  private buffer: WebGLBuffer;
  private skin?: WebGLTexture;
  private fontTexture?: WebGLTexture;
  private font?: VanillaFont;
  private pointer: { x: number; y: number } | null = null;
  private frame = 0;
  private revision = 0;
  private disposed = false;
  private loadedSource = "";
  private uniforms: Record<string, WebGLUniformLocation | null>;
  private view: View;
  private observe: ResizeObserver;
  constructor(
    private canvas: HTMLCanvasElement,
    view: View,
    private onError: (message: string) => void,
  ) {
    const gl = canvas.getContext("webgl2", {
      alpha: true,
      antialias: false,
      premultipliedAlpha: false,
      preserveDrawingBuffer: false,
      powerPreference: "low-power",
    });
    if (!gl) throw new Error("此设备无法创建 WebGL 2 原版人物预览。");
    this.gl = gl;
    this.view = view;
    this.program = shaderProgram(gl);
    this.buffer = gl.createBuffer()!;
    gl.useProgram(this.program);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer);
    for (const [name, size, offset] of [
      ["aPosition", 3, 0],
      ["aUv", 2, 12],
      ["aNormal", 3, 20],
    ] as const) {
      const location = gl.getAttribLocation(this.program, name);
      gl.enableVertexAttribArray(location);
      gl.vertexAttribPointer(location, size, gl.FLOAT, false, 32, offset);
    }
    this.uniforms = Object.fromEntries(
      [
        "uViewProjection",
        "uLit",
        "uTexture",
        "uColor",
        "uSolid",
        "uPitch",
        "uInventory",
      ].map((name) => [name, gl.getUniformLocation(this.program, name)]),
    );
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    gl.enable(gl.BLEND);
    gl.blendFuncSeparate(
      gl.SRC_ALPHA,
      gl.ONE_MINUS_SRC_ALPHA,
      gl.ONE,
      gl.ONE_MINUS_SRC_ALPHA,
    );
    gl.disable(gl.CULL_FACE);
    this.observe = new ResizeObserver(() => this.schedule());
    this.observe.observe(canvas);
    if (!view.inventory)
      void vanillaFont()
        .then((font) => {
          if (this.disposed) return;
          this.font = font;
          this.fontTexture = texture(gl, font.image);
          this.schedule();
        })
        .catch((error) => {
          if (!this.disposed) onError(String(error));
        });
    this.update(view);
  }
  update(view: View) {
    this.view = view;
    if (view.source !== this.loadedSource) {
      this.loadedSource = view.source;
      const revision = ++this.revision;
      void imageAsset(view.source)
        .then((image) => {
          if (this.disposed || revision !== this.revision) return;
          if (this.skin) this.gl.deleteTexture(this.skin);
          this.skin = texture(this.gl, image);
          this.onError("");
          this.schedule();
        })
        .catch(() => {
          if (!this.disposed && revision === this.revision)
            this.onError("账号皮肤未能读取，请重新导入 PNG。");
        });
    }
    this.schedule();
  }
  inventoryPointer(pointer: { x: number; y: number } | null) {
    if (this.pointer?.x === pointer?.x && this.pointer?.y === pointer?.y)
      return;
    this.pointer = pointer;
    this.schedule();
  }
  schedule() {
    if (!this.frame && !this.disposed)
      this.frame = requestAnimationFrame(() => {
        this.frame = 0;
        this.draw();
      });
  }
  private draw() {
    if (this.disposed || !this.skin) return;
    const gl = this.gl,
      rect = this.canvas.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    const dpr = window.devicePixelRatio || 1,
      w = Math.max(1, Math.round(rect.width * dpr)),
      h = Math.max(1, Math.round(rect.height * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.useProgram(this.program);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer);
    const view = this.view;
    const pose =
      this.pointer && view.inventory
        ? inventoryPose(
            rect.width,
            rect.height,
            this.pointer.x - rect.left,
            this.pointer.y - rect.top,
          )
        : view;
    const camera = view.inventory
      ? null
      : orbit(view.yaw, view.pitch, view.distance);
    const matrix = camera
      ? multiply(perspective(V.fov, w / h), camera.view)
      : inventoryProjection(rect.width, rect.height, pose.pitch);
    gl.uniformMatrix4fv(this.uniforms.uViewProjection, false, matrix);
    gl.uniform1f(
      this.uniforms.uPitch,
      view.inventory ? (-pose.pitch * Math.PI) / 180 : 0,
    );
    gl.uniform1f(this.uniforms.uInventory, view.inventory ? 1 : 0);
    gl.uniform1i(this.uniforms.uTexture, 0);
    gl.activeTexture(gl.TEXTURE0);
    const mesh = (
      vertices: Float32Array,
      tex: WebGLTexture,
      color: readonly [number, number, number, number],
      lit = 0,
      solid = 0,
    ) => {
      gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.uniform4fv(this.uniforms.uColor, color);
      gl.uniform1f(this.uniforms.uLit, lit);
      gl.uniform1f(this.uniforms.uSolid, solid);
      gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.DYNAMIC_DRAW);
      gl.drawArrays(gl.TRIANGLES, 0, vertices.length / 8);
    };
    gl.enable(gl.DEPTH_TEST);
    gl.depthMask(true);
    mesh(
      playerVertices(
        view.slim,
        view.layers,
        pose.bodyYaw,
        pose.headYaw,
        pose.headPitch,
      ),
      this.skin,
      [1, 1, 1, 1],
      1,
    );
    // InventoryScreen suppresses the world name tag, shadow and perspective.
    if (!camera || !this.font || !this.fontTexture) return;
    const text = labelVertices(
        view.name,
        this.font,
        camera.right,
        camera.up,
        camera.back,
      ),
      background = labelVertices(
        view.name,
        this.font,
        camera.right,
        camera.up,
        camera.back,
        true,
      );
    // Standing/non-discrete label: the normal visible pass is opaque and has no shadow.
    gl.disable(gl.DEPTH_TEST);
    gl.depthMask(false);
    mesh(background, this.fontTexture, [0, 0, 0, V.backgroundAlpha], 0, 1);
    mesh(text, this.fontTexture, [1, 1, 1, 128 / 255]);
    gl.enable(gl.DEPTH_TEST);
    mesh(text, this.fontTexture, [1, 1, 1, 1]);
    gl.depthMask(true);
    this.canvas.dataset.vanillaVersion = V.version;
    this.canvas.dataset.nameAnchorY = String(
      V.standingHeight + V.nameAttachmentOffset,
    );
    this.canvas.dataset.namePixel = String(V.namePixel);
  }
  dispose() {
    this.disposed = true;
    ++this.revision;
    if (this.frame) cancelAnimationFrame(this.frame);
    this.observe.disconnect();
    if (this.skin) this.gl.deleteTexture(this.skin);
    if (this.fontTexture) this.gl.deleteTexture(this.fontTexture);
    this.gl.deleteBuffer(this.buffer);
    this.gl.deleteProgram(this.program);
  }
}
