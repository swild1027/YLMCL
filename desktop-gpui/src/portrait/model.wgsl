struct Varying {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) tint: vec4f,
}
@vertex fn vs(@location(0) clip:vec4f,@location(1) uv:vec2f,@location(2) tint:vec4f)->Varying{
    return Varying(clip,uv,tint);
}
@group(0) @binding(0) var skin:texture_2d<f32>;
@fragment fn fs(v:Varying)->@location(0) vec4f{
    if(v.uv.x<0.0){return v.tint;}
    let size=vec2i(textureDimensions(skin));
    let coord=clamp(vec2i(floor(v.uv*vec2f(size))),vec2i(0),size-vec2i(1));
    let color=textureLoad(skin,coord,0)*v.tint;
    if(color.a<0.1){discard;}
    return color;
}
