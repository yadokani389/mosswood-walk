const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const { mkdtempSync } = require("node:fs");

(async () => {
  const out = mkdtempSync("/tmp/mosswood-browser-");
  console.log(out);
  const browser = await chromium.launch({
    headless: process.env.MOSS_BROWSER_HEADFUL !== "1",
    executablePath: process.env.CHROMIUM,
    args: process.argv.slice(2),
  });
  try {
    const page = await browser.newPage({ viewport: { width: 800, height: 450 } });
    page.setDefaultTimeout(90000);
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    page.on("console", msg => {
      if (msg.type() === "error" || msg.text().includes("%cERROR")) errors.push(msg.text());
    });
    page.on("console", msg => console.log(msg.type(), msg.text().slice(0, 1200)));
    page.on("requestfailed", req => console.error(req.url(), req.failure()));
    page.on("response", r => console.log(r.status(), r.url(), r.headers()["content-type"]));
    const shot = async name => {
      const png = await page.screenshot({ path: out + "/" + name + ".png", timeout: 120000 });
      const visible = await page.evaluate(async encoded => {
        const bytes = Uint8Array.from(atob(encoded), c => c.charCodeAt(0));
        const image = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
        const context = new OffscreenCanvas(32, 18).getContext("2d");
        context.drawImage(image, 0, 0, 32, 18);
        const pixels = context.getImageData(0, 0, 32, 18).data;
        return new Set(new Uint32Array(pixels.buffer)).size > 1;
      }, png.toString("base64"));
      if (!visible) errors.push(name + " screenshot is blank");
    };
    await page.goto("http://127.0.0.1:18743/");
    await page.waitForSelector("html.ready, aside.error", { state: "attached", timeout: 240000 });
    console.log("Ready", await page.evaluate(() => document.documentElement.className));
    console.log("Adapter", await page.evaluate(async()=>{ const a=await navigator.gpu.requestAdapter(); if(!a)return null; const i=a.info; return {vendor:i.vendor,architecture:i.architecture,device:i.device,description:i.description,isFallbackAdapter:i.isFallbackAdapter}; }));
    const frame = () => page.evaluate(() => new Promise(resolve => requestAnimationFrame(resolve)));
    await frame();
    await frame();
    await shot("start");
    assert(await page.locator("html.ready").count(), await page.locator("#status").textContent());
    await page.mouse.click(400, 225);
    await page.waitForFunction(() => document.pointerLockElement === document.querySelector("canvas"));
    await page.mouse.move(490, 193);
    await page.keyboard.down("F4");
    await frame();
    await page.keyboard.up("F4");
    await page.keyboard.down("Space");
    await frame();
    await page.waitForTimeout(900);
    await page.keyboard.up("Space");
    await shot("flight");
    await page.keyboard.down("F4"); await frame(); await page.keyboard.up("F4"); await frame(); await shot("return");
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => document.pointerLockElement === null);
    const before = await page.evaluate(() => { const c = document.querySelector("canvas"); return [c.width,c.height]; });
    await page.setViewportSize({ width: 780, height: 480 });
    await page.waitForFunction(([w,h]) => { const c=document.querySelector("canvas"), r=c.getBoundingClientRect(); return Math.abs(r.width-innerWidth)<2 && Math.abs(r.height-innerHeight)<2 && c.width!==w && c.height!==h && Math.abs(c.width/c.height-r.width/r.height)<0.02; }, before);
    console.log("viewport", await page.evaluate(()=>{const c=document.querySelector("canvas"); const rect=c.getBoundingClientRect(); return {innerWidth,innerHeight,dpr:devicePixelRatio,canvas:[c.width,c.height],css:[rect.width,rect.height],pointerLock:!!document.pointerLockElement};}));
    await shot("pause");
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
