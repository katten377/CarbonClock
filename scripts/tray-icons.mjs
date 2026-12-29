// CarbonClock tray-only icons. No main application icon files are generated.
import { deflateSync, crc32 } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve, join } from "node:path";
const output = resolve(process.argv[2] || "src-tauri/icons");
const review = process.argv.includes("--review");
const rgb = { graphite: [34, 37, 42], amber: [245, 228, 76], muted: [191, 196, 202] };
const circle = (x,y,r) => ({circle:[x,y,r]});
const line = (x,y,X,Y) => ({points:[[x,y],[X,Y]]});
const curve = (start,control,end) => Array.from({length:37},(_,i)=>{
  const t=i/36, q=1-t;
  return [q*q*start[0]+2*q*t*control[0]+t*t*end[0],q*q*start[1]+2*q*t*control[1]+t*t*end[1]];
});
const eyeOutline = {points:[...curve([3.8,16],[16,-1.7],[28.2,16]),...curve([28.2,16],[16,33.7],[3.8,16]).slice(1)]};
const eye = [eyeOutline, circle(16,16,3.8)];
const watch = [circle(16,17.4,10.2),line(16,3,16,7.2),line(12.4,3,19.6,3)];
const hands = [line(16,12.3,16,17.4),line(16,17.4,20.8,20.2)];
const pauses = [line(13.15,13,13.15,21.8),line(18.85,13,18.85,21.8)];
const offWatch = [...watch,...hands];
const shapes = {
  // Timers remain recognisable as a stopwatch; status is indicated by color and interior.
  "eye": {shapes:eye,color:rgb.amber},
  "pause": {shapes:[...watch,...pauses],color:rgb.amber},
  "off": {shapes:offWatch,color:rgb.muted},
  // Optional dedicated eye family, separate from the C-ring of the old tray badge.
  "active-stopwatch-preview": {shapes:[...watch,...hands],color:rgb.amber},
  "eye-protection-paused": {shapes:[eyeOutline,line(13,12.7,13,19.3),line(19,12.7,19,19.3)],color:rgb.amber},
  "eye-protection-off": {shapes:eye,color:rgb.muted},
};
const U=n=>{const b=Buffer.alloc(4);b.writeUInt32BE(n);return b};
function chunk(key,data){const v=Buffer.concat([Buffer.from(key),data]);return Buffer.concat([U(data.length),v,U(crc32(v))]);}
function distanceToLine(x,y,a,b){const dx=b[0]-a[0],dy=b[1]-a[1];const t=Math.max(0,Math.min(1,((x-a[0])*dx+(y-a[1])*dy)/(dx*dx+dy*dy||1)));return Math.hypot(x-a[0]-t*dx,y-a[1]-t*dy);}
function distance(x,y,s){if(s.circle){const[cx,cy,r]=s.circle;return Math.abs(Math.hypot(x-cx,y-cy)-r);}let d=Infinity;for(let i=1;i<s.points.length;i++)d=Math.min(d,distanceToLine(x,y,s.points[i-1],s.points[i]));return d;}
const OUTER=5, INNER=2.9;
// Supersample coverage, average premultiplied samples, then unpremultiply for RGBA.
// This keeps the background completely transparent and avoids black square/halo artifacts.
function png(size,design){const rows=Buffer.alloc(size*(size*4+1));const S=8;for(let y=0;y<size;y++)for(let x=0;x<size;x++){
  let covered=0,ink=0;
  for(let j=0;j<S;j++)for(let i=0;i<S;i++){
    const px=(x+(i+.5)/S)*32/size,py=(y+(j+.5)/S)*32/size;
    const d=Math.min(...design.shapes.map(s=>distance(px,py,s)));
    if(d<=OUTER/2)covered++;
    if(d<=INNER/2)ink++;
  }
  const pos=y*(size*4+1)+1+x*4;
  if(covered)for(let k=0;k<3;k++)rows[pos+k]=Math.round((ink*design.color[k]+(covered-ink)*rgb.graphite[k])/covered);
  rows[pos+3]=Math.round(covered*255/(S*S));
}return Buffer.concat([Buffer.from("89504e470d0a1a0a","hex"),chunk("IHDR",Buffer.concat([U(size),U(size),Buffer.from([8,6,0,0,0])])),chunk("IDAT",deflateSync(rows)),chunk("IEND",Buffer.alloc(0))]);}
function svg(design){const shape=(s)=>s.circle?`<circle cx="${s.circle[0]}" cy="${s.circle[1]}" r="${s.circle[2]}"/>`:`<polyline points="${s.points.map(p=>p.map(x=>+x.toFixed(3)).join(",")).join(" ")}"/>`;
 const elements=design.shapes.map(shape).join("\n");const layer=(width,color)=>`<g stroke="rgb(${color.join(",")})" stroke-width="${width}">${elements}</g>`;
 return `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 32 32" fill="none" stroke-linecap="round" stroke-linejoin="round">${layer(OUTER,rgb.graphite)}${layer(INNER,design.color)}</svg>\n`;
}
mkdirSync(output,{recursive:true});
for(const [name,design] of Object.entries(shapes)){
  if(!review && !["eye","pause","off"].includes(name))continue;
  writeFileSync(join(output,name+".png"),png(64,design));
  if(review){writeFileSync(join(output,name+".svg"),svg(design));for(const n of [16,20,24,28,32])writeFileSync(join(output,`${name}-${n}.png`),png(n,design));}
}