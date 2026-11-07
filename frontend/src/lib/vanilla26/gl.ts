const vertex = `#version 300 es
precision highp float;
in vec3 aPosition;in vec2 aUv;in vec3 aNormal;
uniform mat4 uViewProjection;uniform float uLit;uniform float uPitch;uniform float uInventory;
out vec2 vUv;out float vLight;
void main(){gl_Position=uViewProjection*vec4(aPosition,1.0);vUv=aUv;
vec3 l0=normalize(mix(vec3(0.2,1.0,-0.7),vec3(0.2,1.0,-1.0),uInventory));
vec3 l1=normalize(mix(vec3(-0.2,1.0,0.7),vec3(-0.2,1.0,0.0),uInventory));
vec3 normal=vec3(aNormal.x,cos(uPitch)*aNormal.y-sin(uPitch)*aNormal.z,sin(uPitch)*aNormal.y+cos(uPitch)*aNormal.z);
float light=min(1.0,(max(0.0,dot(l0,normal))+max(0.0,dot(l1,normal)))*0.6+0.4);vLight=mix(1.0,light,uLit);}`;
const fragment = `#version 300 es
precision highp float;in vec2 vUv;in float vLight;
uniform sampler2D uTexture;uniform vec4 uColor;uniform float uSolid;
out vec4 outColor;
void main(){vec4 color=mix(texture(uTexture,vUv),vec4(1.0),uSolid)*uColor;if(color.a<0.1)discard;outColor=vec4(color.rgb*vLight,color.a);}`;
export function shaderProgram(gl: WebGL2RenderingContext) {
  const shaders: WebGLShader[] = [];
  for (const [type, source] of [
    [gl.VERTEX_SHADER, vertex],
    [gl.FRAGMENT_SHADER, fragment],
  ] as const) {
    const shader = gl.createShader(type)!;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      const reason = gl.getShaderInfoLog(shader);
      gl.deleteShader(shader);
      throw new Error("原版预览着色器未能编译：" + reason);
    }
    shaders.push(shader);
  }
  const program = gl.createProgram()!;
  shaders.forEach((s) => gl.attachShader(program, s));
  gl.linkProgram(program);
  shaders.forEach((s) => gl.deleteShader(s));
  if (!gl.getProgramParameter(program, gl.LINK_STATUS))
    throw new Error("原版预览着色器未能链接。");
  return program;
}
export function texture(gl: WebGL2RenderingContext, image: HTMLImageElement) {
  const tex = gl.createTexture()!;
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  return tex;
}
