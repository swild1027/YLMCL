"""Offline authoring for the GPUI operator's command block. No input textures.
Uses Blender Cycles through the official bpy 5.3.1 Python module (3.13).
All modelling units in the relief functions below are texels (16 per face).
"""
import argparse
import json
from math import cos, sin, radians
from pathlib import Path
import random
import time

import bpy
from mathutils import Vector as V

cli = argparse.ArgumentParser(description=__doc__)
cli.add_argument("output", type=Path)
cli.add_argument("--size", type=int, default=640)
cli.add_argument("--samples", type=int, default=96)
cli.add_argument("--basis",action="store_true",help="Equal input radiance for the transfer atlas")
profile=cli.add_mutually_exclusive_group()
profile.add_argument("--master",action="store_true")
profile.add_argument("--studio",action="store_true",help="Production light-group preset for the launcher")
cli.add_argument("--passes",action="store_true")
cli.add_argument("--raw",action="store_true")
cli.add_argument("--nofilter",action="store_true")
cli.add_argument("--cpu", action="store_true")
cli.add_argument("--blend", action="store_true")
cli.add_argument("--yaw", type=float, default=35)
cli.add_argument("--pitch", type=float, default=27)
cli.add_argument("--distance", type=float, default=63)
cli.add_argument("--frame", type=float, default=34)
cli.add_argument("--time", type=float, default=0)
cli.add_argument("--single", type=int)
cli.add_argument("--fog", type=float, default=.031)
cli.add_argument("--beam", type=float, default=8.7)
cli.add_argument("--diffuser",type=float,default=.475)
cli.add_argument("--glow",type=float,default=.62)
cli.add_argument("--rig",action="store_true")
cli.add_argument("--angle", type=float, default=11.4)
cli.add_argument("--diode", type=float, default=2.53)
cli.add_argument("--exposure", type=float, default=-.51)
cli.add_argument("--view", default="Khronos PBR Neutral")
cli.add_argument("--look", default="AgX - Medium High Contrast")
args = cli.parse_args()
out = args.output.resolve()
out.mkdir(parents=True, exist_ok=False)
start = time.monotonic()
bpy.ops.wm.read_factory_settings(use_empty=True)
s = bpy.context.scene
render = s.render
render.engine = "CYCLES"
render.threads_mode = "FIXED"
render.threads = 12
render.use_persistent_data = True
render.resolution_x = render.resolution_y = args.size
render.resolution_percentage = 100
render.image_settings.file_format = "PNG"
render.image_settings.color_mode = "RGB"
render.image_settings.compression = 15
s.view_settings.view_transform = args.view
s.view_settings.look = args.look if args.view == "AgX" else "None"
s.view_settings.exposure = args.exposure
cycles = s.cycles
cycles.samples = args.samples
cycles.seed = 48091
cycles.use_animated_seed = False
cycles.max_bounces = 32 if args.master else 18
cycles.diffuse_bounces = 12 if args.master else 7
cycles.glossy_bounces = 16 if args.master else 9
cycles.transmission_bounces = 24 if args.master else 12
cycles.volume_bounces = 10 if args.master else 4
cycles.min_light_bounces = 5 if args.master else 3
if args.studio:
    cycles.max_bounces = 24
    cycles.diffuse_bounces = 9
    cycles.glossy_bounces = 12
    cycles.transmission_bounces = 16
    cycles.volume_bounces = 6
    cycles.min_light_bounces = 4
cycles.transparent_max_bounces = 24
cycles.caustics_reflective = True
cycles.caustics_refractive = True
cycles.blur_glossy = 0.0
cycles.volume_biased = False
cycles.filter_width = 1.18
cycles.tile_size = 1024
cycles.use_denoising = not args.nofilter
cycles.denoiser = "OPENIMAGEDENOISE"
cycles.use_adaptive_sampling = False
cycles.light_sampling_threshold = 0.
cycles.sample_clamp_indirect = 0.0 if args.master else 64.
print("Cycles", bpy.app.version_string, "paths", args.samples, "bounce limit", cycles.max_bounces, flush=True)
if not args.cpu:
    prefs = bpy.context.preferences.addons["cycles"].preferences
    prefs.compute_device_type = "OPTIX"
    prefs.refresh_devices()
    for device in prefs.devices:
        device.use = device.type == "OPTIX"
    selected = [d.name for d in prefs.devices if d.use]
    if not selected:
        raise RuntimeError("No OptiX device. Pass --cpu to render on the CPU.")
    print("OptiX", selected, flush=True)
    cycles.device = "GPU"
    cycles.denoising_use_gpu = True
else:
    print("CPU", flush=True)
    cycles.device = "CPU"

unit = .125
X, Y, Z = (V(x) for x in [(1,0,0),(0,1,0),(0,0,1)])
faces = [(X,Z,-Y),(Y,Z,X),(X,Y,Z),(-X,Z,Y),(-Y,Z,-X),(X,-Y,-Z)]
rng = random.Random(760)
world = s.world = bpy.data.worlds.new("Midnight")
bg = world.node_tree.nodes.get("Background")
bg.inputs[0].default_value = (.25,.32,.49,1.)
bg.inputs[1].default_value = .03

def rgb(h):
    def linear(x):
        x /= 255.
        return x/12.92 if x<=.04045 else ((x+.055)/1.055)**2.4
    return tuple(linear(int(h[i:i+2],16)) for i in [0,2,4])

def material(name, h, rough, relief, metal=0., coat=.05, scale=1.):
    mat = bpy.data.materials.new(name)
    tree = mat.node_tree
    bsdf = tree.nodes.get("Principled BSDF")
    bsdf.inputs["Roughness"].default_value = rough
    bsdf.inputs["Metallic"].default_value = metal
    bsdf.inputs["Coat Weight"].default_value = coat
    bsdf.inputs["Coat Roughness"].default_value = rough*.55
    bsdf.inputs["Base Color"].default_value = (*rgb(h),1)
    if relief <= 0:
        return mat
    pos = tree.nodes.new("ShaderNodeNewGeometry").outputs["Position"]
    def texture(freq, detail):
        node = tree.nodes.new("ShaderNodeTexNoise")
        tree.links.new(pos,node.inputs["Vector"])
        node.inputs["Scale"].default_value = freq*scale
        node.inputs["Detail"].default_value = detail
        node.inputs["Roughness"].default_value = .68
        return node.outputs["Fac"]
    coarse = texture(12.,4)
    grit = texture(92.,4)
    color = tree.nodes.new("ShaderNodeValToRGB")
    for index,k in enumerate([.56,1.32]):
        stop = color.color_ramp.elements[index]
        stop.position = .18+.64*index
        stop.color = (*[v*(1+(k-1)*min(1,relief*4)) for v in rgb(h)],1)
    tree.links.new(coarse,color.inputs["Fac"])
    tree.links.new(color.outputs["Color"],bsdf.inputs["Base Color"])
    spread = tree.nodes.new("ShaderNodeMapRange")
    spread.inputs[3].default_value = rough*.56
    spread.inputs[4].default_value = rough*1.43
    tree.links.new(grit,spread.inputs[0])
    tree.links.new(spread.outputs[0],bsdf.inputs["Roughness"])
    micro = tree.nodes.new("ShaderNodeBump")
    micro.inputs["Strength"].default_value = relief
    micro.inputs["Distance"].default_value = .0053/scale
    tree.links.new(grit,micro.inputs["Height"])
    bump = tree.nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = relief*.68
    bump.inputs["Distance"].default_value = .014/scale
    tree.links.new(micro.outputs[0],bump.inputs["Normal"])
    tree.links.new(coarse,bump.inputs["Height"])
    tree.links.new(bump.outputs[0],bsdf.inputs["Normal"])
    return mat

def palette(name,tints,roughness,bump,metal,coat):
    return [material(name+" "+v,v,roughness,bump,metal,coat) for v in tints.split()]

clay = palette("Fired clay","df804b ee9458 e78a57 d87c42 f2985a e98c53",.429,.41,.071,.138)
ivory = palette("Ivory slip","ffdbb9 f9cb9a f6cda7 ffcda1 ffdbb1",.374,.188,.039,.147)
seam = palette("Iron oxide","8c4928 945133 b1633c a05629",.54,.28,.06,.04)
lip = palette("Burnished edge","6f5b50 78685e 867368 716159 635149",.305,.202,.400,.111)
panel = palette("White quartz","bcbfca c9c8cd c9c8c8 c2c4cb d2cfd4",.372,.108,.067,.127)
bed = material("Optical baffle","192029",.53,.06,.24)
ground = material("Dark slate","0b101a",.32,.18,.058,.036,.73)
patterns = [(0,2),(0,0),(0,-2),(-2,0),(2,0),(-2,-2),(2,-2)]
def tint(face,i):
    if i==5 or (i==4 and face==2): return "ff1530"
    if i==3 and face==0: return "ff9815"
    if i==6 or (i==3 and face==2): return "0bffd6"
    if i in (1,2,3): return "05ddff"
    return "059eff"

def tile(x,y,top):
    a,b = abs(x), abs(y) if top else y
    if a<=4 and -4<=b<=(4 if top else 5) and a+b<=5:
        return -.63, rng.choice(panel)
    if (a<=5 and -4<=b<=(5 if top else 6) and a+b<=6) or (not top and y==-5 and a<=4):
        return .147,rng.choice(lip)
    corner = abs(a-4)+abs(abs(y)-4)
    if corner<=3: return .036,rng.choice(ivory)
    if corner==4: return -.105,rng.choice(seam)
    return 0,rng.choice(clay)

def link(data,name,at=(0,0,0)):
    ob=bpy.data.objects.new(name,data)
    s.collection.objects.link(ob)
    ob.location=at
    return ob

def bevel(ob, width):
    mod=ob.modifiers.new("Edge reflections","BEVEL")
    mod.width=width*unit
    mod.segments=3
    mod.harden_normals=True
    mod.use_clamp_overlap=True
    weight=ob.modifiers.new("Flat facets","WEIGHTED_NORMAL")
    weight.keep_sharp=True

def block():
    vertices={}
    polygons=[]
    finishes=[]
    def quad(points,mat):
        indices=[]
        for p in points:
            key=tuple(round(v,5) for v in p)
            indices.append(vertices.setdefault(key,len(vertices)))
        polygons.append(tuple(indices))
        finishes.append(mat)
    for face,(u,v,n) in enumerate(faces):
        top=face in [2,5]
        field={}
        for j in range(16):
            for i in range(16):
                h,m=tile(i-8,j-(8 if top else 7),top)
                field[i,j]=(0. if i in [0,15] or j in [0,15] else h,m)
        for (i,j),(h,m) in field.items():
            plane=u*(i-8)+v*(j-8)+n*(8+h)
            points=[plane,plane+u,plane+u+v,plane+v]
            quad(points,m)
            for a,(dx,dy) in enumerate([(0,-1),(1,0),(0,1),(-1,0)]):
                lower=field.get((i+dx,j+dy),(0,None))[0]
                if lower>=h: continue
                p,q=points[a],points[(a+1)%4]
                shift=n*(lower-h)
                quad([q,p,p+shift,q+shift],m)
    mesh=bpy.data.meshes.new("Relief")
    mesh.from_pydata([V(p)*unit for p in vertices],[],polygons)
    slots={mat:i for i,mat in enumerate(dict.fromkeys(finishes))}
    for mat in slots: mesh.materials.append(mat)
    for poly,mat in zip(mesh.polygons,finishes): poly.material_index=slots[mat]
    mesh.validate()
    mesh.update()
    shell=link(mesh,"Command block")
    bevel(shell,.019)

def cube(name,center,lengths,mat,r=0.,basis=(X,Y,Z)):
    a,b,c=[v*(size*.5) for v,size in zip(basis,lengths)]
    corners=[a*i+b*j+c*k for i,j,k in [(-1,-1,-1),(1,-1,-1),(1,1,-1),(-1,1,-1),
                                         (-1,-1,1),(1,-1,1),(1,1,1),(-1,1,1)]]
    mesh=bpy.data.meshes.new(name)
    mesh.from_pydata(corners,[],[(3,2,1,0),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)])
    mesh.materials.append(mat)
    ob=link(mesh,name,center)
    if r: bevel(ob,r)
    return ob
block()
cube("Slate",(0,0,-1.031),(140,140,.06),ground)

def area(name,point,aim,w,h,energy,tint,spread=180,volume=True):
    data=bpy.data.lights.new(name,type="AREA")
    data.color=rgb(tint)
    data.energy=energy
    data.shape="RECTANGLE"
    data.size=w
    data.size_y=h
    data.spread=radians(spread)
    ob=link(data,name,point)
    ob.rotation_euler=(V(aim)-V(point)).to_track_quat("-Z","Y").to_euler()
    ob.visible_volume_scatter=volume
    return ob

area("Dusk",(-3.8,-4.5,4.32),(0,0,.34),3.7,2.5,423,"fff3e4",volume=False)
area("High north",(3.65,3.16,4.37),(0,0,.22),3.35,1.4,353,"baedff",volume=False)
area("Ridge",(4.4,1.7,2.1),(0,0,.3),.96,2.57,115,"79aaff",volume=False)
area("Edge light",(1.35,-1.6,3.6),(0,0,.57),.57,1.2,33,"8cc5ff",volume=False)
area("Shoulder",(-3.1,-1.18,.24),(-.38,-.75,-.07),.54,2.65,46,"ffdfbe",volume=False)
area("Lake glint",(-1.67,3.,2.74),(0,0,.65),.245,2.17,48,"accfff",volume=False)
area("Reflection",(-2.1,.4,1.8),(0,0,0),1.24,.31,25,"fff0cd",volume=False)

if args.fog>0:
    air=bpy.data.materials.new("Suspended particles")
    nodes=air.node_tree.nodes
    nodes.remove(nodes.get("Principled BSDF"))
    mist=nodes.new("ShaderNodeVolumeScatter")
    mist.inputs["Color"].default_value=(.96,.98,1.,1.)
    mist.inputs["Density"].default_value=args.fog
    mist.inputs["Anisotropy"].default_value=.23
    air.node_tree.links.new(mist.outputs["Volume"],nodes.get("Material Output").inputs["Volume"])
    pos=nodes.new("ShaderNodeNewGeometry").outputs["Position"]
    def attach(value,socket):
        if isinstance(value,(float,int)): socket.default_value=value
        else: air.node_tree.links.new(value,socket)
    def math(operation,a,b):
        node=nodes.new("ShaderNodeMath")
        node.operation=operation
        attach(a,node.inputs[0])
        attach(b,node.inputs[1])
        return node.outputs[0]
    shape=nodes.new("ShaderNodeVectorMath")
    shape.operation="ABSOLUTE"
    attach(pos,shape.inputs[0])
    split=nodes.new("ShaderNodeSeparateXYZ")
    attach(shape.outputs[0],split.inputs[0])
    edge=math("MAXIMUM",math("MAXIMUM",split.outputs["X"],split.outputs["Y"]),split.outputs["Z"])
    gentle=nodes.new("ShaderNodeMapRange")
    gentle.interpolation_type="SMOOTHERSTEP"
    attach(edge,gentle.inputs[0])
    gentle.inputs[1].default_value=1.12
    gentle.inputs[2].default_value=2.38
    gentle.inputs[3].default_value=args.fog
    gentle.inputs[4].default_value=0.
    dust=nodes.new("ShaderNodeTexNoise")
    attach(pos,dust.inputs[0])
    dust.inputs["Scale"].default_value=3.4
    dust.inputs["Detail"].default_value=4.7
    wake=math("ADD",.22,math("MULTIPLY",math("POWER",dust.outputs[0],2.3),3.82))
    attach(math("MULTIPLY",wake,gentle.outputs[0]),mist.inputs["Density"])
    cube("Air",(0,0,.64),(4.82,4.82,3.58),air)

lights=[]
for face,(u,v,n) in enumerate(faces[:3]):
    for i,(x,y) in enumerate(patterns[:5 if face==2 else 7]):
        name="L%02d"%(len(lights))
        hue=tint(face,i)
        def at(depth):
            return ((x+.5)*u + (y+(.5 if face==2 else -.5))*v + (8+depth)*n)*unit
        light=material(name+" crystal",hue,.206,.018,.16,.25)
        bsdf=light.node_tree.nodes.get("Principled BSDF")
        bsdf.inputs["Emission Color"].default_value=(*rgb(hue),1.)
        bsdf.inputs["Base Color"].default_value=(*(v*.09 for v in rgb(hue)),1.)
        tree=light.node_tree
        noise=tree.nodes.new("ShaderNodeTexNoise")
        noise.inputs["Scale"].default_value=6.
        noise.inputs["Detail"].default_value=2.7
        noise.inputs["Roughness"].default_value=.66
        variance=tree.nodes.new("ShaderNodeValToRGB")
        for stop,amount in zip(variance.color_ramp.elements,[.33,1.48]):
            stop.color=(*(value*amount for value in rgb(hue)),1.)
        tree.links.new(noise.outputs["Fac"],variance.inputs["Fac"])
        tree.links.new(variance.outputs["Color"],bsdf.inputs["Emission Color"])
        crystal=cube(name+" emitter",at(-.601),(.106,.106,.006),light,.012,(u,v,n))
        lens=material(name+" lens","f9fcff",.098,.056,0,.241)
        bs=lens.node_tree.nodes.get("Principled BSDF")
        bs.inputs["Transmission Weight"].default_value=1.
        bs.inputs["IOR"].default_value=1.468
        bs.inputs["Transmission Dispersion Scale"].default_value=.58
        bs.inputs["Transmission Dispersion Abbe Number"].default_value=58.
        cube(name+" lens",at(-.533),(.116,.116,.0165),lens,.048,(u,v,n))
        cube(name+" bed",at(-.621),(.126,.126,.0042),bed,.015,(u,v,n))
        beam=area(name+" collimator",at(-.461),at(2.),.058,.058,1.,hue,spread=args.angle)
        beam.rotation_euler=n.to_track_quat("-Z","Y").to_euler()
        scatter=bpy.data.lights.new(name+" side scatter",type="POINT")
        scatter.color=rgb(hue)
        scatter.shadow_soft_size=.046
        flare=link(scatter,name+" internal diffuser",at(-.375))
        lights.append((crystal,bsdf.inputs["Emission Strength"],beam,flare))

def level(i,t):
    phase=2.39*i+(3.82+t)*(1.19+.31*cos(2.4*i))+.54*(sin(t*.38+i)-sin(i))
    p=.49+.31*cos(phase)+.2*sin(phase*2.1+i*.21)
    return .04+p**4*1.75

data=bpy.data.cameras.new("Lens")
camera=link(data,"Lens")
s.camera=camera

def pose(yaw,pitch):
    a,b=radians(yaw),radians(pitch)
    camera.location=V((cos(b)*sin(a),-cos(b)*cos(a),sin(b)))*args.distance*unit
    camera.rotation_euler=(-camera.location).to_track_quat("-Z","Y").to_euler()
    data.lens=data.sensor_width*args.distance/args.frame
    data.shift_y=-1.04/args.frame
    bpy.context.view_layer.update()

def expose(levels):
    for i,(_,strength,beam,flare) in enumerate(lights):
        face=i//7
        color=tint(face,i%7)
        strength.default_value=levels[i]*args.diode*(.48 if color.startswith("ff") else 1.)
        beam.data.energy=levels[i]*args.beam*(.051 if color.startswith("ff") else 1.)
        flare.data.energy=levels[i]*args.diffuser*(.33 if color.startswith("ff") else 1.)
        beam.hide_render=levels[i]<=0
        flare.hide_render=levels[i]<=0

def draw(name):
    render.filepath=str(out/(name+".png"))
    bpy.ops.render.render(write_still=True)
    if args.raw:
        render.image_settings.media_type="MULTI_LAYER_IMAGE"
        render.image_settings.file_format="OPEN_EXR_MULTILAYER"
        render.image_settings.color_depth="32"
        render.image_settings.exr_codec="ZIP"
        bpy.data.images["Render Result"].save_render(str(out/(name+".exr")),scene=s)
        render.image_settings.media_type="IMAGE"
        render.image_settings.file_format="PNG"
        render.image_settings.color_depth="8"
    print(name,round(time.monotonic()-start,2),flush=True)

pose(args.yaw,args.pitch)
beauty=[.38,1.38,.18,.58,.21,.37,.99,1.17,.33,.73,.086,.25,.92,.47,.38,.17,1.07,.69,.38]
if args.basis:
    levels=[1.] * len(lights)
elif args.rig:
    levels=beauty
elif args.single is not None:
    levels=[float(i==args.single) for i in range(len(lights))]
else:
    levels=[level(i,args.time) for i in range(len(lights))]
expose(levels)
if args.raw:
    s.view_layers[0].cycles.denoising_store_passes=True
    render.image_settings.color_depth="16"
from bpy_extras.object_utils import world_to_camera_view
def sensor(position):
    p=world_to_camera_view(s,camera,position)
    return [p.x,1.-p.y,p.z]
spec={
    "blender":bpy.app.version_string,"build":bpy.app.build_hash.decode("ascii"),
    "device":"CPU" if args.cpu else selected, "settings":vars(args).copy(),
    "lamps":[{"rgb":rgb(tint(i//7,i%7)),"energy":f,"location":list(beams[2].location),
              "image":sensor(beams[2].location)} for i,(beams,f) in enumerate(zip(lights,levels))],
    "corner":sensor(V((1,-1,1))),"bounces":cycles.max_bounces,
    "volume":cycles.volume_bounces,"transmission":cycles.transmission_bounces,
    "adaptive":cycles.use_adaptive_sampling,"seed":cycles.seed,
}
spec["settings"].pop("output")
def record():
    (out/"render.json").write_text(json.dumps(spec,indent=2),encoding="utf8")
record()
if args.glow>0:
    tree=bpy.data.node_groups.new("Lens diffusion","CompositorNodeTree")
    s.compositing_node_group=tree
    tree.interface.new_socket(name="Image",in_out="OUTPUT",socket_type="NodeSocketColor")
    final=tree.nodes.new("NodeGroupOutput")
    light=tree.nodes.new("CompositorNodeRLayers")
    glare=tree.nodes.new("CompositorNodeGlare")
    glare.inputs["Type"].default_value="Fog Glow"
    glare.inputs["Quality"].default_value="High"
    glare.inputs["Strength"].default_value=args.glow
    glare.inputs["Threshold"].default_value=.61
    glare.inputs["Smoothness"].default_value=.179
    glare.inputs["Size"].default_value=.454
    glare.inputs["Saturation"].default_value=1.28
    tree.links.new(light.outputs["Image"],glare.inputs["Image"])
    spread=tree.nodes.new("CompositorNodeGlare")
    spread.inputs["Type"].default_value="Bloom"
    spread.inputs["Quality"].default_value="High"
    spread.inputs["Strength"].default_value=args.glow*.61
    spread.inputs["Threshold"].default_value=.785
    spread.inputs["Size"].default_value=.352
    spread.inputs["Saturation"].default_value=1.18
    tree.links.new(glare.outputs["Image"],spread.inputs["Image"])
    tree.links.new(spread.outputs["Image"],final.inputs["Image"])
    s.render.compositor_precision="FULL"
if args.passes:
    layer=s.view_layers[0]
    layer.cycles.denoising_store_passes=True
    layer.cycles.use_pass_volume_direct=True
    layer.cycles.use_pass_volume_indirect=True
    layer.lightgroups.add(name="Sky")
    world.lightgroup="Sky"
    for ob in s.objects:
        if ob.type=="LIGHT": ob.lightgroup="Sky"
    for index,(crystal,_,beam,flare) in enumerate(lights):
        name="Emitter%02d"%index
        layer.lightgroups.add(name=name)
        crystal.lightgroup=name
        beam.lightgroup=name
        flare.lightgroup=name
if args.blend:
    bpy.ops.wm.save_as_mainfile(filepath=str(out/"CommandCore.blend"),compress=True)
draw("cycles")
spec["total_seconds"]=time.monotonic()-start
record()
