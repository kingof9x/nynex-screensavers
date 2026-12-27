// Read reference numbers and frames out of the demo page with a headless browser,
// so the Rust tests can check they make the same choices and pictures.
//
//   node tools/capture_demo_reference.js <folder containing demo.html>
//
// Writes <folder>/ref/reference.json and demo_t*.png. Copy reference.json to
// crates/camo-core/tests/demo_reference.json. Needs Playwright (npm i playwright).
const { chromium } = require('playwright');
const fs=require('fs');
(async()=>{
  const S=process.argv[2];
  const b=await chromium.launch(); const p=await b.newPage({viewport:{width:1400,height:900}});
  await p.goto('file://'+S+'/demo.html?still=0');
  await p.waitForFunction(()=>document.title.includes('ready'),null,{timeout:120000});
  const data=await p.evaluate(()=>{
    const r=rngOf(12345);const rng=[r(),r(),r(),r()];
    const out={rng,pcand:PCAND.length,pgcand:PGCAND.length,plants:{},leaves:{},pagodas:{},flips:{},models:{}};
    for(let n=-3;n<=12;n++){const q=plantOf(n);out.plants[n]=q&&{k:q.k,bx:q.bx,by:q.by,H:q.H,a:q.a,flip:q.flip,host:q.host.i,ph:q.ph};
      const l=leafOf(n);out.leaves[n]=l&&{k:l.k,c:l.c,r:l.r,cx:l.cx,cy:l.cy,a:l.a,flip:l.flip};
      const g=pagodaOf(n);out.pagodas[n]=g&&{mi:g.mi,x:g.x,y:g.y,H:g.H,a:g.a,host:g.host.i};
      out.flips[n]=dragonFlip(n);out.models[n]=pagModel(n);}
    out.pcand_first=PCAND.slice(0,5).map(q=>({k:q.k,bx:q.bx,by:q.by,H:q.H,a:q.a,host:q.host.i}));
    out.pgcand_first=PGCAND.slice(0,5).map(g=>({mi:g.mi,x:g.x,y:g.y,H:g.H,a:g.a,host:g.host.i}));
    out.sp_order=SP.map(s=>s.i);
    return out});
  fs.writeFileSync(S+'/ref/reference.json',JSON.stringify(data,null,1));
  for(const tt of [0,100,400]){
    const url=await p.evaluate(tt=>{t=tt;cv.width=1280;cv.height=720;render();return cv.toDataURL('image/png')},tt);
    fs.writeFileSync(S+'/ref/demo_t'+tt+'.png',Buffer.from(url.split(',')[1],'base64'));
  }
  await b.close();
})();
