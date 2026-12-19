// Run with Playwright installed. Always isolate the server's vault and downloads.
const { chromium } = require("playwright");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const assert = require("node:assert/strict");
const home = fs.mkdtempSync(require("node:os").tmpdir() + "/toolbench-");
const server = spawn(
  process.argv[2] || "target/debug/toolbench",
  ["--no-open"],
  {
    env: { ...process.env, HOME: home, XDG_CONFIG_HOME: home, AppData: home },
    stdio: ["ignore", "pipe", "inherit"],
  },
);
(async () => {
  const base = String((await once(server.stdout, "data"))[0]).trim();
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH,
  });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on("console", (m) => {
      if (["error", "warning"].includes(m.type())) errors.push(m.text());
    });
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("response", (r) => {
      if (r.status() >= 400) errors.push([r.url(), r.status()]);
    });
    await page.addInitScript(() =>
      document.addEventListener("securitypolicyviolation", (e) =>
        console.error(e.violatedDirective),
      ),
    );
    const click = (s) => page.locator(s).first().click();
    const {PNG}=require('pngjs'),jsQR=require('jsqr');
    const exec=require('node:child_process').execFileSync;
    const image=new PNG({width:96,height:64});
    for(let i=0;i<image.data.length;i+=4) image.data.set([255,i%128?0:255,0,i%8?255:128],i);
    const src=home+'/src.png';fs.writeFileSync(src,PNG.sync.write(image));
    const go=async id=>{
      console.log(id);
      await page.goto(base+'/#/studio/'+id);
      await page.waitForFunction(id=>location.hash.endsWith('/'+id),id);
    };
    const files=async input=>page.setInputFiles('#view input[type=file]',input);
    const submit='#view form button.primary';
    const download=async name=>{
      const [d]=await Promise.all([page.waitForEvent('download'),click(submit)]);
      const path=home+'/'+name;await d.saveAs(path);return path;
    };
    await go('image');await files(src);
    for(const [k,v] of Object.entries({crop_x:1,crop_y:2,crop_w:80,crop_h:54,watermark_text:'Wave 3'}))await page.fill('[name='+k+']',String(v));
    const cropped=PNG.sync.read(fs.readFileSync(await download('crop.png')));
    assert.equal(cropped.width,80);assert.equal(cropped.height,54);
    assert(cropped.data.some((n,i)=>i%4===2&&n>0));
    await go('gif');await files([src,home+'/crop.png']);const gif=await download('out.gif');
    assert.equal(fs.readFileSync(gif).subarray(0,6).toString(),'GIF89a');
    await go('pdf');await files([src,home+'/crop.png']);const pdf=await download('images.pdf');
    await go('text-pdf');await page.fill('textarea[name=input]','# Wave Three\n- Item\n```\nsample\n```');
    const doc=await download('text.pdf');
    for(const path of [pdf,doc]){
      const info=exec('pdfinfo',[path]).toString();assert.match(info,/PDF version:\s+1\.4/);
      assert.match(info,path===pdf?/Pages:\s+2/:/Pages:\s+1/);
      const txt=exec('pdftotext',[path,'-']).toString();
      if(path===doc){assert.match(txt,/Wave Three/);assert.match(txt,/Page 1 \/ 1/)}
    }
    await go('pdf-inspect');await files(pdf);await click(submit);
    await page.locator('#result').getByText(/1\.4/).first().waitFor();
    await go('palette');await files(src);await click(submit);await page.locator('svg[aria-label="#FF0000"] rect').waitFor();
    await go('favicon');await files(src);const zip=await download('favicon.zip');
    console.log(exec('unzip',['-t',zip]).toString());
    const ico=exec('unzip',['-p',zip,'favicon.ico']);assert.equal(ico.readUInt16LE(4),2);
    await go('pin');await files(src);await page.locator('.preview canvas').waitFor();
    assert(await page.locator('#pip').isVisible());
    console.log('share');
    await page.goto(base+'/#/share/lan');
    await files(src);await page.locator('#manifest').getByText('src.png').waitFor();
    await page.selectOption('#iface','127.0.0.1');
    await page.check('#allow');await page.fill('#dir',home+'/inbox');await click('#start');
    const qr=await page.locator('#connection img').getAttribute('src');
    const png=PNG.sync.read(Buffer.from(qr.split(',')[1],'base64'));
    const url=jsQR(new Uint8ClampedArray(png.data),png.width,png.height).data;
    assert.equal(url,await page.locator('#connection a').textContent());
    const pin=await page.textContent('#pin');assert.match(pin,/^\d{6}$/);
    const guest=await browser.newPage();guest.setDefaultTimeout(10000);
    guest.on('console',m=>{if(['error','warning'].includes(m.type()))errors.push(m.text())});
    guest.on('pageerror',e=>errors.push(e.message));
    await guest.addInitScript(()=>document.addEventListener('securitypolicyviolation',e=>console.error(e.violatedDirective)));
    await guest.goto(url);await guest.fill('#pair input',pin);await guest.click('#pair button');
    const id=await guest.locator('#files a').getAttribute('href');
    const range=await guest.evaluate(async path=>{const r=await fetch(path,{headers:{Range:'bytes=1-3'}});return [r.status,...new Uint8Array(await r.arrayBuffer())]},id);
    assert.deepEqual(range,[206,80,78,71]);
    await guest.setInputFiles('#send input',src);await guest.click('#send button');await guest.getByText('Upload complete').waitFor();
    await page.locator('#log').getByText('receive',{exact:true}).waitFor();
    assert.equal(await page.locator('#log').getByText('complete',{exact:true}).count(),2);
    const inbox=await page.textContent('#inbox p');const [stored]=fs.readdirSync(inbox);assert.notEqual(stored,'src.png');
    assert.deepEqual(fs.readFileSync(inbox+'/'+stored),fs.readFileSync(src));
    await click('#stop');await page.locator('#setup').waitFor();
    await assert.rejects(fetch(url),e=>e.cause?.code==='ECONNREFUSED');
    assert.deepEqual(errors,[]);console.log('Studio and Share passed with no console or CSP errors.');
  } finally {
    await browser.close();
  }
})()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(async () => {
    server.kill();
    if (server.exitCode === null && server.signalCode === null)
      await once(server, "exit");
    fs.rmSync(home, { recursive: true, force: true });
  });
