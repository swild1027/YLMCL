// YLMCL — an original fired-clay, quartz and light study.
// Dimensions are in texels: a block is 16 units across. The camera only
// visits the positive octant. No sampled textures or shader pack data.
cbuffer Pose : register(b0) {
    float size, yaw, pitch, quality;
    float4 lamps[5];
};

float4 vs_main(uint i : SV_VertexID) : SV_Position {
    return float4(float2((i << 1) & 2, i & 2) * float2(2,-2) + float2(-1,1), 0, 1);
}

float hash(float2 ij) {
    uint2 m = asuint(int2(ij)) * uint2(0x5bd1e995,0x85ebca6b);
    uint x = m.x ^ m.y;
    x = (x ^ (x >> 16)) * 0x7feb352d;
    x = (x ^ (x >> 15)) * 0x846ca68b;
    return (x ^ (x >> 16)) * (1.0 / 4294967296.0);
}

float noise(float2 p) {
    float2 a=floor(p), f=frac(p);
    f=f*f*(3-2*f);
    return lerp(lerp(hash(a),hash(a+float2(1,0)),f.x),
                lerp(hash(a+float2(0,1)),hash(a+1),f.x),f.y);
}

float sq(float x) { return x*x; }
float max2(float2 p) { return max(p.x,p.y); }
float2 axis(float2 p) { return abs(p.x)>abs(p.y) ? float2(sign(p.x),0) : float2(0,sign(p.y)); }

struct Finish {
    float3 base;
    float rough;
    float f0;
};

float3 lobe(Finish m, float3 n, float3 v, float3 l, float3 li) {
    float3 h=normalize(v+l);
    float nh=saturate(dot(n,h)), nl=saturate(dot(n,l)), nv=max(dot(n,v),0.02);
    float a=m.rough*m.rough;
    float ggx=sq(a)/sq(1+sq(nh)*(sq(a)-1));
    float k=sq(m.rough+1)*0.125;
    float smith=rcp(4*(nv*(1-k)+k)*(nl*(1-k)+k));
    float f=m.f0+(1-m.f0)*pow(1-saturate(dot(h,v)),5);
    return ((1-f)*m.base + f*ggx*smith) * li * nl;
}

float3 sky(float3 r, float roughness) {
    float3 col=lerp(float3(.031,.024,.020),float3(.25,.38,.59),saturate(r.z*1.5+.5));
    float w=roughness*roughness;
    r.z+=.12*r.x-.09*r.y;
    // A high, diffuse sky and two slivers of horizon.
    col+=float3(.51,.64,.86)*smoothstep(.40-w,.68+w,r.z);
    col+=float3(1.4,1.9,2.65)*exp2(-sq((r.z-.10)/(.11+w)))*saturate(-r.y*4);
    col+=float3(.94,.89,.75)*exp2(-sq((r.z+.28)/(.16+w)))*saturate(-r.x*3);
    return col;
}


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
    // vertical sides. No displaced image sampling and no view atlas.
    Contact h=(Contact)0;
    h.normal=Z_AXIS;
    float2 dir=sign(slope);
    float2 inv=rcp(max(abs(slope),.00001));
    float z=LIP;
    h.cell=floor(p+slope*z+.5);
    [loop] for(int i=0;i<9;i++) {
        h.material=surfaceAt(h.cell,top);
        float level=heightAt(h.material);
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

float3 tint(uint index, uint face) {
    // Wavelength cues remain visible at peak output. There is no
    // white-hot overlay at the centre of an emitter.
    if(index==5 || (index==4 && face==2)) return float3(1,.021,.049);
    if(index==3 && face==0) return float3(1,.31,.006);
    if(index==6 || (index==3 && face==2)) return float3(.004,1,.737);
    if(index==1 || index==2 || index==3) return float3(.006,.715,1);
    return float3(.004,.408,1);
}
float power(uint index) { return lamps[index/4][index%4]; }
uint lampBase(uint face) { return face*7; }

// Copper-coloured fired clay, unpigmented slip, dark glazed edges,
// translucent quartz and optically polished wells each age differently.
float3 finishAt(Contact h, float3 v, float3 u, float3 b, float3 n, float3 hit,
                uint face, out float3 localNormal) {
    bool top=face==2;
    uint id=h.material;
    float2 p=h.p;
    float2 cell=h.cell;
    float2 off=p-cell;
    float2 signTo=sign(off);
    float2 toWall=.5-abs(off);
    float height=heightAt(id);
    float2 neighbour=float2(heightAt(surfaceAt(cell+float2(signTo.x,0),top)),
                            heightAt(surfaceAt(cell+float2(0,signTo.y),top)));
    float2 stepHeight=(height-neighbour);
    float2 m=p+float2(face*31,face*17);
    float seed=hash(cell+face*23);
    float crystal=noise(m*3.2)*.62+noise(m*9.1)*.38-.5;
    float scale=saturate((size-96)*.0023);
    float2 grain=scale*(float2(hash(floor(m*37)),hash(floor(m*43)+91))-.5);
    float2 bumps=float2(noise(m*5+15),noise(m*7-15))-.5;
    float pore=smoothstep(.76,.98,noise(m*17.5))*scale;
    float3 normal=h.normal;
    float ao=1;
    if(normal.z>.5) {
        float2 bevel=1-smoothstep(.0,.077,toWall);
        normal.xy+=saturate(stepHeight*8)*signTo*bevel*.76;
        ao-=dot(saturate(-stepHeight*3),float2(.34,.34)*(1-smoothstep(.0,.33,toWall)));
    } else {
        normal.z+=.76*(1-smoothstep(0,.065,height-h.z));
        ao=.93-.61*saturate((height-h.z)*1.1);
    }
    Finish mat;
    if(id==QUARTZ) {
        mat.base=float3(.706,.733,.81)*(.81+.18*seed+.123*crystal+.049*grain.x);
        mat.rough=.345+.17*crystal+.042*grain.y;
        mat.f0=.044;
        normal.xy+=grain*.035+bumps*.052;
        ao*=.66+.28*smoothstep(0,1.5,4.5-max2(abs(p)));
    } else if(id>=LED) {
        mat.base=tint(id-LED,face)*.033;
        mat.rough=.18;
        mat.f0=.063;
    } else {
        float3 base=id==IVORY ? float3(.85,.594,.391) :
                    id==RIM ? float3(.119,.085,.070) :
                    id==INLAY ? float3(.322,.118,.041) : float3(.743,.251,.089);
        mat.base=base*((id==IVORY?.86:.66)+seed*(id==IVORY?.11:.41)
                      +.29*crystal+.128*grain.x-.23*pore);
        mat.rough=(id==IVORY?.35:id==RIM?.30:.422)+.17*crystal+.06*grain.y;
        mat.f0=id==RIM?.08:.043;
        normal.xy+=grain*(.068+.126*pore)+bumps*.131;
        float2 edge=p+centre(face);
        normal.xy+=axis(edge)*smoothstep(7.906,8.,max2(abs(edge)))*.91;
    }
    localNormal=normalize(normal);
    float3 N=normalize(u*normal.x+b*normal.y+n*normal.z);
    float3 r=reflect(-v,N);
    float3 key=normalize(float3(-.57,.62,.81));
    float3 rim=normalize(float3(.39,-.79,.63));
    float3 edgeLight=normalize(float3(.68,.08,.79));
    float visibility=1;
    if(dot(n,key)>0 && h.z<LIP) {
        float2 toSource=float2(dot(key,u),dot(key,b))/max(.08,dot(n,key));
        float2 pointAtLip=p+toSource*(LIP-h.z);
        float2 corner=floor(pointAtLip);
        float2 weight=smoothstep(.18,.82,frac(pointAtLip));
        float minimum=max(0,h.z+.01);
        float a=heightAt(surfaceAt(corner,top))>=minimum;
        float b0=heightAt(surfaceAt(corner+float2(1,0),top))>=minimum;
        float c=heightAt(surfaceAt(corner+float2(0,1),top))>=minimum;
        float d=heightAt(surfaceAt(corner+1,top))>=minimum;
        float occluded=lerp(lerp(a,b0,weight.x),lerp(c,d,weight.x),weight.y);
        visibility=1-.72*occluded;
        if(id==QUARTZ) {
            float2 atGlass=p+toSource*(GLASS-h.z);
            float2 tile=floor(atGlass+.5);
            if(surfaceAt(tile,top)>=LED) {
                visibility*=.44+.54*smoothstep(.25,.55,max2(abs(atGlass-tile)));
            }
        }

    }
    float envF=mat.f0+(1-mat.f0)*pow(1-saturate(dot(N,v)),5);
    float3 ambient=lerp(float3(.038,.029,.022),float3(.099,.14,.203),saturate(.51+.56*N.z));
    float3 reflected=sky(r,mat.rough)*envF*.68;
    float3 source=normalize(float3(-.6,-.66,.47));
    float gleam=pow(saturate(dot(r,source)),17+8*mat.rough);
    reflected+=float3(1.55,1.83,1.96)*gleam*envF;
    float along=saturate(.51-hit.x*.062+hit.y*.039);
    reflected*=.51+.75*along;
    float3 direct=lobe(mat,N,v,key,float3(.79,.71,.646))*visibility;
    direct*=.56+.52*along;
    direct+=lobe(mat,N,v,rim,float3(.235,.36,.593))*(id>=QUARTZ?.28:1);
    float falloff=saturate(.47+hit.z*.049+hit.y*.020-hit.x*.019);
    float3 col=(ambient*mat.base+reflected+direct)*max(.025,ao)*(.132+.85*falloff);
    float edge=smoothstep(7.86,8.,max2(abs(p+centre(face))));
    float rimPower=saturate((hit.z+hit.x*.30-hit.y*.19-1.4)*.14);
    col+=float3(.41,.59,.97)*sq(edge)*rimPower*(.28+.72*seed);
    col+=lobe(mat,N,v,edgeLight,float3(.46,.68,.96))*rimPower*(.07+edge*.54);
    if(id>=LED) col*=.24;
    return col;
}

float3 radiance(Contact h, float2 slope, float3 normal, float3 up, uint face, bool solid) {
    float3 c=0;
    float vv=dot(slope,slope);
    float current=solid?h.z-GLASS:0;
    float near=max(0,current);
    float phase=.71+.55*rsqrt(1+vv);
    uint count=face==2?5:7;
    [loop] for(uint i=0; i<count; i++) {
        float3 hue=tint(i,face);
        float cold=step(.5,hue.z);
        float flux=power(lampBase(face)+i)*(.47+.53*cold);
        float3 source=flux*hue;
        float2 r=h.p-lampPosition(i);
        if(solid) {
            float3 toLight=float3(-r,.09-current);
            float d2=dot(toLight,toLight);
            float cosInc=saturate(dot(normal,toLight)*rsqrt(d2+.026));
            float wrap=(.052+.65*cosInc)/(d2+.31);
            if(h.material<QUARTZ && h.normal.z>0) wrap*=.088;
            if(h.material<LED) c+=source*wrap;
            if (h.material==LED+i) {
                float margin=.5-max2(abs(r));
                float core=smoothstep(.0,.37,margin);
                float bevel=exp2(-sq((margin-.062)*32));
                float caustic=exp2(-sq((r.x+r.y+.15)*3.1));
                float lens=.17+.83*core+.41*bevel+.14*caustic;
                float transmission=h.normal.z==0?.075:1;
                c+=hue*(.007+2.93*flux*lens)*transmission;
            }
        }

        // Solve the camera ray's closest approach to the luminous column,
        // then integrate a narrow central shaft and its soft penumbra.
        float2 start=r-slope*current;
        float centreHeight=-dot(start,slope)/vv;
        float height=clamp(centreHeight,near,10.);
        float2 delta=start+slope*height;
        float d=dot(delta,delta);
        if (d<2.1 && centreHeight<13.) {
            float radius=.182+.056*height;
            float breadth=radius*rsqrt(vv);
            float energy=0;
            [unroll] for(int j=0;j<5;j++) {
                float z=max(near,centreHeight+(j-2)*breadth*.73);
                float2 q=start+z*slope;
                float ray=dot(q,q)/sq(.182+.056*z);
                float haze=exp2(-ray*1.17)+.18*exp2(-ray*.27);
                energy+=haze*exp2(-.59*z);
            }
            float spread=dot(float2(slope.y,-slope.x),delta)*rsqrt(vv)/radius;
            float ripple=noise(float2(spread*6.2+i,height*.37));
            float dust=noise(float2(height*2.6,spread*1.15));
            float hazeBreak=.64+sq(ripple)*.88+sq(dust)*.33;
            float2 shift=delta+float2(.023,-.011)*height;
            float filaments=exp2(-dot(shift,shift)/sq(.066+.020*height)-height*.98);
            c+=source*(energy*.162*hazeBreak+filaments*.66)*phase*(.117+.883*cold)*(1-smoothstep(1.3,2.1,d))*(1-smoothstep(4.5,9.6,centreHeight));
        }
        float focus=max(.0,dot(start,start)-sq(dot(start,slope))/(1+vv));
        float glare=exp2(-focus*3.42)+.089*exp2(-focus*.81);
        float glint=exp2(-sq(dot(up,float3(r,current)))*262-focus*.41);
        c+=source*(glare*.24+glint*smoothstep(.18,.84,flux)*.22);
    }
    return c;
}

// Low, rough slate. Use the specular image of each source to position
// the reflected colour, stretched by the grazing angle in the floor.
float3 stageLight(float2 film,float3 v,float2 ground) {
    float3 black=float3(.0012,.0019,.0037);
    float2 outside=max(0,abs(ground)-8);
    float distance=length(outside);
    float pool=exp2(-dot(ground,ground)*.0043);
    float ao=.058+.942*(1-exp2(-distance*1.18));
    float grain=hash(floor(ground*49));
    float stone=.72+.13*grain+.28*noise(ground*4.3)+.18*noise(ground*.86);
    float lit=smoothstep(7.4,9.35,ground.y+.28*(grain-.5));
    float3 skyLight=lerp(float3(.011,.017,.032),float3(.029,.036,.051),lit);
    float3 bounce=float3(.018,.0091,.0037)*exp2(-distance*1.27);

    float2 travel=(ground-8)/v.xy;
    bool right=travel.x>travel.y;
    float d=max2(travel);
    float2 impact=ground-d*v.xy;
    float across=right?-impact.y:impact.x;
    float z=d*v.z;
    float falloff=smoothstep(.0,.14,z)*(1-smoothstep(7,9+max(0,z)*.42,abs(across)));
    float3 reflection=float3(.016,.0052,.0018)*exp2(-max(0,z)*.87);
    if(z>0 && z<15 && abs(across)<14) {
        [loop] for(uint i=0;i<7;i++) {
            float2 delta=float2(across-.5,z-7.5)-lampPosition(i);
            float blur=exp2(-sq((delta.x+.43*(grain-.5))/1.73)-sq(delta.y*.23));
            reflection+=tint(i,right)*power(lampBase(right)+i)*blur*.015;
        }
    }
    float3 environment=(skyLight+bounce)*ao*pool+reflection*falloff*ao;
    float fog=exp2(-.017*dot(film,film+float2(3,-5)));
    return black+float3(.003,.006,.011)*fog+environment*stone;
}

float3 display(float3 rgb, float3 emit) {
    float3 x=max(0,rgb)*.83;
    float3 base=(x*(2.51*x+.03))/(x*(2.43*x+.59)+.14);
    float peak=max(emit.x,max(emit.y,emit.z));
    float a=1-exp2(-peak*1.57);
    float3 light=emit/max(peak,.0001);
    float3 crystal=light+(1-light)*.114*smoothstep(1.68,4.5,peak);
    float3 glow=crystal*a;
    return pow(saturate(base*(1-.99*a)+glow),1.0/2.2);
}

float4 trace(float2 film) {
    float sy,cy,sp,cp;
    sincos(yaw,sy,cy); sincos(pitch,sp,cp);
    float3 aim=float3(cp*sy,cp*cy,sp);
    float3 pos=float3(cy,-sy,0)*film.x+float3(-sp*sy,-sp*cy,cp)*film.y;
    float3 v=normalize(aim*63-pos);
    float3 t=(8-pos)/v;
    float3 hit=pos+min(t.x,min(t.y,t.z))*v;
    bool solid=min(hit.x,min(hit.y,hit.z))>=-8;
    uint face=(t.z<=t.x && t.z<=t.y)?2:(t.x<=t.y?1:0);
    float3 n=face==2?float3(0,0,1):face==1?float3(1,0,0):float3(0,1,0);
    float3 u=face==1?float3(0,-1,0):float3(1,0,0);
    float3 b=face==2?float3(0,-1,0):float3(0,0,1);
    float2 p=float2(dot(hit,u),dot(hit,b))-centre(face);
    float2 slope=float2(dot(v,u),dot(v,b))/dot(v,n);
    Contact contact=(Contact)0;
    float3 normal=0;
    float3 color=0;
    if(solid) {
        contact=castFace(p,slope,face==2);
        color=finishAt(contact,v,u,b,n,hit,face,normal);
    } else {
        contact.p=p+slope*GLASS;
        float3 ground=pos+v*((-8-pos.z)/v.z);
        color=stageLight(film,v,ground.xy);
    }
    float3 up=normalize(Z_AXIS-v*v.z);
    float3 localUp=float3(dot(up,u),dot(up,b),dot(up,n));
    float3 light=radiance(contact,slope,normal,localUp,face,solid)*(1-smoothstep(13.,16.8,max2(abs(film))));
    float strength=max(light.x,max(light.y,light.z));
    float alpha=solid || quality>1 ? 1 : 1-exp2(-strength*11);
    if(!solid && quality<=1) {
        color=0;
        light/=max(alpha,.0001);
    }
    return float4(display(color,light)*alpha,alpha);
}

float4 ps_main(float4 pos : SV_Position) : SV_Target {
    float width=quality>1 ? 34.0 : 29.7;
    float2 uv=(pos.xy/size-.5)*float2(width,-width)-float2(0,1.04);
    float4 result=0;
    uint samples=4;
    static const float2 pattern[4] = {float2(-.125,-.375),float2(.375,-.125),
                                      float2(-.375,.125),float2(.125,.375)};
    [loop] for(uint i=0;i<samples;i++) {
        result+=trace(uv+pattern[i]*(width/size));
    }
    if(result.a==0) return 0;
    float3 color=result.rgb/result.a;
    // A light-absorbing border allows the operator rail to meet the slate
    // without a visible bitmap edge.
    if(quality>1) color=lerp(color,float3(6,8,13)/255.,smoothstep(.84,1.,max2(abs(pos.xy/size-.5))*2.));
    return float4(color,result.a/samples);
}
