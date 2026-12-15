// YLMCL. A procedural stepped solid in 16 terrain units per face.
// The volume and reflected radiance are measured in nine Cycles views.
// Nothing in these textures represents server state.
cbuffer Pose : register(b0) {
    float size, yaw, pitch, quality;
    float4 lamps[5];
};

float4 vs_main(uint i : SV_VertexID) : SV_Position {
    return float4(float2((i << 1) & 2, i & 2) * float2(2,-2) + float2(-1,1), 0, 1);
}


Texture2D<float4> studio:register(t0);
Texture2D<float4> contributions:register(t1);
SamplerState bilinear:register(s0);

float max2(float2 p) {return max(p.x,p.y);}
float min3(float3 p) {return min(p.x,min(p.y,p.z));}
float peak(float3 p) {return max(p.x,max(p.y,p.z));}
// The registration point is the centre of a texel. The two vertical
// faces point up. The cross on the crown is seen end-on.
static const uint TERRA=0, IVORY=1, INLAY=2, RIM=3, QUARTZ=4, LED=5;
static const float PANEL=-.63, GLASS=-.48, LIP=.147;
static const float3 Z_AXIS=float3(0,0,1);
float2 centre(uint face) { return float2(.5,face==2?.5:-.5); }

uint surfaceAt(float2 cell, bool top) {
    float x=abs(cell.x), y=top?abs(cell.y):cell.y;
    float2 q=abs(abs(cell)-4);
    uint type=q.x+q.y<=3 ? IVORY : q.x+q.y==4 ? INLAY : TERRA;
    if ((x<=5 && y>=-4 && y<=(top?5:6) && x+y<=6) || (!top && y==-5 && x<=4))
        type=RIM;
    if(x<=4 && y>=-4 && y<=(top?4:5) && x+y<=5) {
        type=QUARTZ;
        if(x==0 && cell.y==2) type=LED+0;
        if(x==0 && cell.y==0) type=LED+1;
        if(x==0 && cell.y==-2) type=LED+2;
        if(x==2 && cell.y==0) type=cell.x<0 ? LED+3 : LED+4;
        if(!top && x==2 && cell.y==-2) type=cell.x<0 ? LED+5 : LED+6;
    }
    return type;
}

float heightAt(uint material) {
    return material==QUARTZ ? PANEL : material==RIM ? LIP : material>=LED ? GLASS
        : material==IVORY ? .036 : material==INLAY ? -.105 : 0;
}

struct Contact {
    float2 cell;
    float2 p;
    float z;
    float3 normal;
    uint material;
};

Contact castFace(float2 p, float2 slope, bool top) {
    // Exact intersections with a small stepped height field, including
    // vertical sides. Compute visibility before looking up illumination.
    Contact h=(Contact)0;
    h.normal=Z_AXIS;
    float2 dir=sign(slope);
    float2 inv=rcp(max(abs(slope),.00001));
    float z=LIP;
    h.cell=floor(p+slope*z+.5);
    [loop] for(int i=0;i<9;i++) {
        h.material=surfaceAt(h.cell,top);
        float level=max2(abs(h.cell+float2(.5,top?.5:-.5)))>=7.5 ? 0 : heightAt(h.material);
        if(z<level) break;
        h.normal=Z_AXIS;
        float2 crossing=(-.5-dir*(p-h.cell))*inv;
        float next=max2(crossing);
        if(next<=level) {
            z=level;
            break;
        }
        float2 stepDir=crossing.x>crossing.y ? float2(dir.x,0) : float2(0,dir.y);
        h.normal=float3(stepDir,0);
        h.cell-=stepDir;
        z=next;
    }
    h.p=p+slope*z;
    h.z=z;
    return h;
}

float2 lampPosition(uint index) {
    if(index<3) return float2(0,2-2*(float)index);
    return float2((index&1)?-2:2,index<5?0:-2);
}


float3 tint(uint index) {
    if(index==3) return float3(1.,.31399,.00750);
    if(index==5 || index==12 || index==18) return float3(1.,.00750,.02956);
    if(index==6 || index==13 || index==17) return float3(.00335,1.,.67244);
    if(index==0 || index==4 || index==7 || index==11 || index==14) return float3(.00152,.34191,1.);
    return float3(.00152,.723055,1.);
}

struct Camera {
    float3 forward;
    float3 right;
    float3 up;
};
Camera lens(float2 rotation){
    float2 s,c;
    sincos(rotation,s,c);
    Camera cam;
    cam.forward=float3(s.x*c.y,c.x*c.y,s.y);
    cam.right=float3(c.x,-s.x,0);
    cam.up=float3(-s.x*s.y,-c.x*s.y,c.y);
    return cam;
}
static const float DISTANCE=63.;
static const float WIDTH=34.;
static const float SHIFT=1.04;
float2 project(Camera cam,float3 pt){
    float k=DISTANCE/(DISTANCE-dot(pt,cam.forward));
    return float2(.5,.5-SHIFT/WIDTH)+float2(dot(pt,cam.right),-dot(pt,cam.up))*(k/WIDTH);
}
float2 tiled(float2 tile,float2 uv,float edge){
    float inset=.5/edge;
    return (tile+clamp(uv,inset,1-inset))/3.;
}

float3 display(float3 rgb) {
    // Preserve hue at the shoulder and allow only a small, bright centre
    // to go pale. The reference output is a display-referred sRGB image.
    float3 x=rgb*.702;
    float foot=min(.08,min3(x));
    x=max(0,x-foot*(1-6.25*foot));
    float hot=peak(x);
    if(hot>.76){
        float y=1-.0576/(hot-.52);
        x=lerp(y.xxx,x*y/hot,rcp(1+.126*(hot-y)));
    }
    float3 srgb=1.055*pow(max(0,x),1./2.4)-.055;
    return saturate(lerp(x*12.92,srgb,step(.0031308,x)));
}

float4 probeGroup(uint group,float2 at){
    float4 e=contributions.SampleLevel(bilinear,float2((group+at.x)*.2,at.y*(quality<0.?1.:(648./684.))),0);
    return (exp2(e*6.)-1.)*.1;
}

float4 trace(float2 film){
    Camera cam=lens(float2(yaw,pitch));
    float3 pos=cam.right*film.x+cam.up*film.y;
    float3 ray=cam.forward*DISTANCE-pos;
    float3 t=(8-pos)/ray;
    float3 entry=pos+min3(t)*ray;
    bool solid=min3(entry)>=-8.;
    if(quality<1 && !solid)return 0;
    uint face=t.z<=min(t.x,t.y)?2:(t.x<t.y?1:0);
    float3 normal=face==2?Z_AXIS:face==1?float3(1,0,0):float3(0,1,0);
    float3 u=face==1?float3(0,-1,0):float3(1,0,0);
    float3 b=face==2?float3(0,-1,0):Z_AXIS;
    float2 p=float2(dot(entry,u),dot(entry,b))-centre(face);
    float3 stepRay=ray/dot(normal,ray);
    float2 slope=float2(dot(stepRay,u),dot(stepRay,b));
    float height=0;
    if(solid) height=castFace(p,slope,face==2).z;
    float3 world=solid?entry+stepRay*height:pos+ray*((-8.008-pos.z)/ray.z);

    float2 location=clamp((degrees(float2(yaw,pitch))-float2(23,21))/float2(12,6),0.,2.);
    float2 root=min(floor(location),1.);
    float2 amount=location-root;
    float3 diffuse=0;
    float3 lights=0;
    float total=0;
    [loop] for(uint i=0;i<4;i++) {
        float2 offset=float2(i&1,i>>1);
        float2 cell=root+offset;
        float2 w=lerp(1-amount,amount,offset);
        float weight=w.x*w.y;
        if(weight<.0001) continue;
        Camera other=lens(radians(float2(23,21)+cell*float2(12,6)));
        float2 uv=project(other,world);
        float visibility=1.;
        if(!solid) {
            // A floor point can be behind the block in another view.
            float3 incoming=other.forward*DISTANCE-world;
            float travel=min3((8.-world)/incoming);
            // The texture footprint must be entirely outside the old
            // silhouette, even where this eye has revealed the floor.
            float outside=-8.-min3(world+incoming*travel);
            visibility=travel<=0.?1.:smoothstep(.22,.65,outside);
        }
        float3 sampleSky=studio.SampleLevel(bilinear,tiled(cell,uv,quality<0.?144.:quality>2.5?864.:432.),0).rgb;
        if(visibility>0.) {
            diffuse+=(exp2(sampleSky*6.)-1.)*(weight*visibility/12.);
            total+=weight*visibility;
        }
        float2 anchor=tiled(cell,uv,quality<0.?72.:216.);
        // The ground is a receiver only on the camera-facing side. Fog
        // beyond a top or side edge lives on the beam, not on the floor.
        float ground=solid ? 1. : smoothstep(7.9,8.4,max2(world.xy))*(1.-smoothstep(13.,22.,length(world.xy)));
        float4 energy[5];
        [unroll]for(uint group=0;group<5;group++){
            energy[group]=visibility*ground>0.? probeGroup(group,anchor)*(visibility*ground):0.;
        }
        float3 light=0;
        [loop]for(uint k=0;k<19;k++){
            float level=energy[k/4][k%4];
            if(k/7==face){
                if(quality>1. && solid && length(p+slope*height-lampPosition(k-face*7))<1.72){
                    // The crystal is drawn at full resolution in the strip
                    // below the lower frequency response planes.
                    float2 xy=lampPosition(k-face*7)+centre(face);
                    float3 crystal=u*xy.x+b*xy.y+normal*(8.-.461);
                    float2 shift=uv*864.-floor(project(other,crystal)*864.);
                    float weightLens=1-smoothstep(12.5,17.,max2(abs(shift)));
                    float slot=(cell.y*3.+cell.x)*5.+(k/4);
                    float2 addr=(float2(slot*36.,648.)+shift+18.)/float2(3240.,684.);
                    float detail=contributions.SampleLevel(bilinear,addr,0)[k%4];
                    level=lerp(level,.1*(exp2(detail*6.)-1.),weightLens);
                }
                // Shift the measured volume along the camera ray to its
                // closest approach to this lamp's axis. The surface blocks
                // any segment behind the selected face or its recess.
                float2 delta=p-lampPosition(k-face*7);
                float z=-dot(delta,slope)/max(.00001,dot(slope,slope));
                float2 side=delta+z*slope;
                float lateral=dot(side,side);
                float front=solid?height:GLASS;
                float volume=(1-smoothstep(.93,4.77,lateral))*smoothstep(.06,.94,z-front);
                if(volume>.001 && z<15){
                    volume*=1-smoothstep(11.,15.,z);
                    float3 column=entry+stepRay*z;
                    float2 sensor=tiled(cell,project(other,column),quality<0.?72.:216.);
                    float scatter=probeGroup(k/4,sensor)[k%4];
                    level=lerp(level,scatter,volume);
                }
            }
            light+=tint(k)*(level*lamps[k/4][k%4]);
        }
        lights+=weight*light;
    }
    float3 color=display(diffuse/max(total,.001)+lights*1.069);
    if(!solid){
        // Do not magnify the faint block compression in an unlit patch
        // of slate into coloured flecks on the near-black console.
        float dark=smoothstep(.025,.19,peak(color));
        float field=saturate(1.06-dot(film,film)*.00225);
        color=lerp(float3(6,8,13)/255.,color,dark*field);
    }
    return float4(color,1);
}

float4 ps_main(float4 pos : SV_Position) : SV_Target {
    float extent=quality<1?29.7:WIDTH;
    float2 uv=(pos.xy/size-.5)*float2(extent,-extent)-float2(0,SHIFT);
    float4 result=0;
    uint samples=size<451.?4:2;
    static const float2 pattern[4]={float2(-.125,-.375),float2(.375,-.125),float2(-.375,.125),float2(.125,.375)};
    [loop] for(uint i=0;i<samples;i++) {
        result+=trace(uv+(samples==2?float2(.24,.24)*(i==0?-1:1):pattern[i])*(extent/size));
    }
    if(result.a==0)return 0;
    float3 color=result.rgb/result.a;
    if(quality>1)color=lerp(color,float3(6,8,13)/255.,smoothstep(.82,1.,max2(abs(pos.xy/size-.5))*2.));
    return float4(color,result.a/samples);
}
