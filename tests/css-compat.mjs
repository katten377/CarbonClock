// Tests the fallback by emulating absent color-mix support in headless Edge.
// This does not claim to execute the old WKWebView itself.
import {chromium} from 'playwright-core';
import {readFileSync} from 'node:fs';
import assert from 'node:assert/strict';
const css=readFileSync(new URL('../src/style.css',import.meta.url),'utf8');
const marker='/* Ventura 13.0';
const index=css.indexOf(marker);assert(index>0);
const original=css.slice(0,index);
const fallback=css.slice(index).replace('@supports not (color: color-mix(in srgb, black, white))','@supports (color: red)');
const unsupported=original.replace(/(?:background|border(?:-color)?):[^;{}]*color-mix\([^;{}]*\);/g,'')+fallback;
assert(!unsupported.includes('color-mix(in srgb'),'no color-mix declaration can mask missing fallback');
const exe=process.env.CARBONCLOCK_TEST_BROWSER;
const browser=await chromium.launch({...(exe?{executablePath:exe}:{channel:'msedge'}),headless:true});
try {
 const page=await browser.newPage({viewport:{width:1050,height:200},deviceScaleFactor:1,reducedMotion:'reduce'});
 const swatches=[
  ...Array.from({length:5},(_,i)=>`<i class="swatch" data-level="${i}"></i>`),
  '<div class="swatch active"></div>',
  '<nav><button class="swatch chosen"></button></nav>',
  '<div class="swatch subject selected"></div>',
  ...[0,25,90,100].flatMap(opacity=>[`<div class="swatch floating" style="--opacity:${opacity}%"></div>`,`<button class="swatch mini-key" style="--opacity:${opacity}%"></button>`]),
  '<div class="swatch confirm-symbol"></div>', '<button class="swatch danger-confirm"></button>',
  '<div class="swatch notice-inline"></div>', '<div class="swatch notice-inline notice-error"></div>',
  '<input class="swatch" />',
 ].join('');
 const styles='<style>body{margin:0;background:#ffffff}.test{display:flex;flex-wrap:wrap;gap:4px;padding:8px}.swatch{width:40px!important;height:40px!important;min-width:40px!important;min-height:40px!important;flex:none!important;margin:0!important;padding:0!important;}</style>';
 const render=async(c,theme,accent)=>{
  await page.setContent(`<html data-theme="${theme}" data-accent="${accent}"><head><style>${c}</style>${styles}</head><body><main class="test">${swatches}</main></body></html>`);
  const rects=await page.locator('.swatch').evaluateAll(nodes=>nodes.map(el=>{const r=el.getBoundingClientRect();return {x:Math.floor(r.x+r.width/2),y:Math.floor(r.y+r.height/2)};}));
  const computed=await page.locator('.swatch').evaluateAll(nodes=>nodes.map(el=>{const s=getComputedStyle(el);return [s.backgroundColor,s.backgroundImage,s.borderTopColor,s.borderTopWidth];}));
  const screenshot=(await page.screenshot()).toString('base64');
  const pixels=await page.evaluate(async({rects,screenshot})=>{const img=new Image();img.src='data:image/png;base64,'+screenshot;await img.decode();const cn=document.createElement('canvas');cn.width=img.width;cn.height=img.height;const ctx=cn.getContext('2d');ctx.drawImage(img,0,0);return rects.map(({x,y})=>Array.from(ctx.getImageData(x,y,1,1).data));},{rects,screenshot});
  return {computed,pixels};
 };
 let n=0,maxDelta=0;
 for(const theme of ['dark','light'])for(const accent of ['amber','mist','steel','brick','mint']){
  const old=await render(original,theme,accent),modern=await render(css,theme,accent),legacy=await render(unsupported,theme,accent);
  assert.deepEqual(modern.computed,old.computed,'modern computed CSS changed');
  assert.deepEqual(modern.pixels,old.pixels,'modern rendered colors changed');
  for(let i=0;i<old.pixels.length;i++)for(let k=0;k<4;k++){
   const delta=Math.abs(old.pixels[i][k]-legacy.pixels[i][k]);maxDelta=Math.max(maxDelta,delta);
   assert(delta<=2,`fallback color drift ${theme}/${accent} swatch ${i}: ${old.pixels[i]} vs ${legacy.pixels[i]}`);n++;
  }
  assert.equal(legacy.computed[8][0],'rgba(21, 22, 25, 0)'.replace('21, 22, 25',theme==='dark'?'21, 22, 25':'242, 243, 240'));
 }
 console.log('PASS 10 palettes, all modern computed styles unchanged, fallback pixel channels',n,'max delta',maxDelta);
}finally{await browser.close()}
