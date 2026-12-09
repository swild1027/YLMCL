struct Input {
  float4 clip : POSITION;
  float2 uv : TEXCOORD0;
  float4 tint : COLOR0;
};
struct Varying {
  float4 clip : SV_Position;
  float2 uv : TEXCOORD0;
  float4 tint : COLOR0;
};
Varying vertex_main(Input v) { Varying o; o.clip=v.clip; o.uv=v.uv; o.tint=v.tint; return o; }
Texture2D<float4> skin : register(t0);
float4 pixel_main(Varying v) : SV_Target {
  if (v.uv.x < 0) return v.tint;
  uint w,h;
  skin.GetDimensions(w,h);
  int2 coord = clamp(int2(floor(v.uv * float2(w,h))), int2(0,0), int2(w,h)-1);
  float4 color = skin.Load(int3(coord,0)) * v.tint;
  if (color.a < 0.1) discard;
  return color;
}
