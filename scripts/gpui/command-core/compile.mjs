// Offline only. Use Node with sharp available locally. A fresh directory
// contains the three camera densities. Photometric channels stay lossless.
import { createRequire } from "node:module";
import {copyFile, mkdir} from "node:fs/promises";
import {join,resolve} from "node:path";
import assert from "node:assert/strict";

const [input,output,phase="lighting",...rest]=process.argv.slice(2);
assert(input && output && rest.length===0 && ["lighting","stills"].includes(phase));
const from=resolve(input), dest=resolve(output);
const sharp=createRequire(import.meta.url)("sharp");
await mkdir(dest);

async function webp(source,name,edge,quality){
  await sharp(join(from,source+".png")).resize(edge,edge)
    .webp({quality,smartSubsample:true,effort:6,alphaQuality:100})
    .toFile(join(dest,name+".webp"));
}

if(phase==="lighting"){
  for(const [edge,suffix,q] of [[432,"-icon",96],[1296,"",95],[2592,"-detail",94]]) {
    await webp("clay","core-clay"+suffix,edge,q);
  }
  for (const name of ["phosphors","phosphors-icon"]) {
    await copyFile(join(from,name+".png"),join(dest,"core-"+name+".png"));
  }
}else{
  await webp("rest-768","command-core",636,96);
  await webp("rest-132","core-mini",132,96);
}
