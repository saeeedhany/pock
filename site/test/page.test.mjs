import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { chromium } from "playwright-core";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const port = 8000 + Math.floor(Math.random() * 1000);
const url = `http://127.0.0.1:${port}/`;
let server;
let browser;

before(async () => {
  server = spawn("python3", ["-m", "http.server", String(port), "--bind", "127.0.0.1"], { cwd: site, stdio: "ignore" });
  for (let i = 0; i < 100; i++) {
    try {
      await fetch(url);
      break;
    } catch {
      await new Promise((r) => setTimeout(r, 50));
    }
  }
  browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--autoplay-policy=no-user-gesture-required"] });
});

after(async () => {
  await browser?.close();
  server?.kill();
});

async function open(options = {}) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, ...options });
  const page = await context.newPage();
  const hosts = new Set();
  page.on("request", (r) => hosts.add(new URL(r.url()).host));
  await page.goto(url, { waitUntil: "load" });
  return { context, page, hosts };
}

const playing = (page, id) => page.$eval(`#${id} video`, (v) => !v.paused && v.currentTime > 0);

test("no horizontal scroll on desktop and phone", async () => {
  for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
    const { context, page } = await open({ viewport });
    const [scroll, inner] = await page.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
    assert.ok(scroll <= inner, `${viewport.width}: scrollWidth ${scroll} > ${inner}`);
    await context.close();
  }
});

test("every section is there", async () => {
  const { context, page } = await open();
  const ids = await page.$$eval("main > section", (s) => s.map((e) => e.id));
  assert.deepEqual(ids, ["top", "translate", "select", "follow", "ocr", "keys", "archive", "anki", "cli", "themes", "install"]);
  await context.close();
});

const show = async (page, id) => {
  await page.$eval(`#${id} video`, (v) => v.scrollIntoView({ block: "center" }));
  await page.waitForTimeout(1500);
};

test("clips play only while on screen", async () => {
  const { context, page } = await open();
  await page.waitForTimeout(1500);
  assert.equal(await playing(page, "history"), false, "history should wait");
  await show(page, "translate");
  assert.equal(await playing(page, "translate"), true, "translate should play once visible");
  await show(page, "history");
  assert.equal(await playing(page, "history"), true, "history should play once visible");
  assert.equal(await playing(page, "translate"), false, "translate should pause off screen");
  await context.close();
});

test("reduced motion shows posters and play buttons", async () => {
  const { context, page } = await open({ reducedMotion: "reduce" });
  await page.waitForTimeout(1200);
  const states = await page.$$eval("video", (vs) => vs.map((v) => !v.paused));
  assert.ok(states.every((p) => !p), "no clip may autoplay");
  const labels = await page.$$eval("figure button.toggle", (bs) => bs.filter((b) => b.offsetParent !== null).map((b) => b.textContent.trim()));
  assert.deepEqual(labels, states.map(() => "play"));
  await page.click("#translate figure button.toggle");
  await page.waitForTimeout(800);
  assert.equal(await playing(page, "translate"), true, "play button starts the clip");
  assert.equal(await page.textContent("#translate figure button.toggle"), "pause");
  await context.close();
});

test("every clip can be paused from the keyboard", async () => {
  const { context, page } = await open();
  await show(page, "translate");
  const names = await page.$$eval("figure button.toggle", (bs) => bs.map((b) => b.getAttribute("aria-label")));
  assert.equal(new Set(names).size, 10, `labels must be distinct: ${names}`);
  assert.equal(await playing(page, "translate"), true);
  await page.focus("#translate figure button.toggle");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  assert.equal(await playing(page, "translate"), false, "enter pauses the clip");
  assert.match(await page.getAttribute("#translate figure button.toggle", "aria-label"), /^play /);
  await page.keyboard.press("Space");
  await page.waitForTimeout(500);
  assert.equal(await playing(page, "translate"), true, "space plays it again");
  await context.close();
});

test("copy button copies the install command that is shown", async () => {
  const { context, page } = await open();
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: url });
  await page.click("#top button.copy");
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), "yay -S pock-bin");
  await page.click('#top [role="tab"]:text("cargo")');
  assert.equal(await page.textContent("#top .cmd code"), "cargo install --git https://github.com/saeeedhany/pock");
  await page.click("#top button.copy");
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), "cargo install --git https://github.com/saeeedhany/pock");
  await page.focus('#top [role="tab"]:text("cargo")');
  await page.keyboard.press("ArrowLeft");
  assert.equal(await page.textContent("#top .cmd code"), "yay -S pock-bin");
  assert.equal(await page.evaluate(() => document.activeElement.textContent), "arch");
  await context.close();
});

test("install names the aur, cargo and the releases page", async () => {
  const { context, page } = await open();
  const text = await page.textContent("#install");
  for (const want of ["yay -S pock-bin", "yay -S pock", "cargo install --git", "releases page"]) assert.ok(text.includes(want), want);
  await context.close();
});

test("no third party requests and every clip is described", async () => {
  const { context, page, hosts } = await open();
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await page.waitForTimeout(800);
  const allowed = new Set([`127.0.0.1:${port}`, "fonts.googleapis.com", "fonts.gstatic.com"]);
  for (const h of hosts) assert.ok(allowed.has(h), `unexpected request to ${h}`);
  const labels = await page.$$eval("video", (vs) => vs.map((v) => (v.getAttribute("aria-label") || "").length));
  assert.ok(labels.length === 10 && labels.every((n) => n > 20), `labels: ${labels}`);
  await context.close();
});

test("install shows both dwm bindings", async () => {
  const { context, page } = await open();
  const text = await page.textContent("#install");
  assert.ok(text.includes('SHCMD("pock popup")') && text.includes('SHCMD("pock ocr")'), "both bindings");
  await context.close();
});

test("without javascript every clip has its own controls and no dead buttons", async () => {
  const { context, page } = await open({ javaScriptEnabled: false });
  const controls = await page.$$eval("video", (vs) => vs.map((v) => v.hasAttribute("controls")));
  assert.ok(controls.length === 10 && controls.every(Boolean), `controls: ${controls}`);
  const shown = await page.$$eval("figure button", (bs) => bs.filter((b) => b.offsetParent !== null).length);
  assert.equal(shown, 0, "buttons that need javascript are hidden");
  await context.close();
});

test("with javascript the clips use the page's own buttons", async () => {
  const { context, page } = await open();
  const controls = await page.$$eval("video", (vs) => vs.filter((v) => v.hasAttribute("controls")).length);
  assert.equal(controls, 0);
  await context.close();
});

test("the bar holds only pock and github", async () => {
  for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
    const { context, page } = await open({ viewport });
    const links = await page.$$eval(".bar a", (as) => as.map((a) => [a.textContent.trim(), a.offsetParent !== null]));
    assert.deepEqual(links, [["pock", true], ["github", true]], `${viewport.width}`);
    await context.close();
  }
});

test("every clip can be opened full screen", async () => {
  const { context, page } = await open({ viewport: { width: 390, height: 844 } });
  const names = await page.$$eval("figure button.full", (bs) => bs.map((b) => b.getAttribute("aria-label")));
  assert.equal(names.length, 10, `full screen buttons: ${names}`);
  assert.equal(new Set(names).size, 10, `labels must be distinct: ${names}`);
  await page.click("#history button.full");
  await page.waitForTimeout(500);
  assert.equal(await page.evaluate(() => document.fullscreenElement?.closest("figure")?.id), "history");
  await context.close();
});

const box = (page, sel) => page.$eval(sel, (e) => { const r = e.getBoundingClientRect(); return { l: r.left, r: r.right, t: r.top + scrollY, b: r.bottom + scrollY, w: r.width }; });

test("rows sit side by side on a desktop and stack on a phone", async () => {
  for (const id of ["top", "translate", "select", "follow", "keys", "archive", "anki"]) {
    const wide = await open();
    const t = await box(wide.page, `#${id} .side`);
    const f = await box(wide.page, `#${id} figure`);
    assert.ok(t.r <= f.l || f.r <= t.l, `${id}: text ${t.l}..${t.r} and clip ${f.l}..${f.r} overlap sideways`);
    assert.ok(t.t < f.b && f.t < t.b, `${id}: text and clip do not share a line`);
    await wide.context.close();
    const narrow = await open({ viewport: { width: 390, height: 844 } });
    const nt = await box(narrow.page, `#${id} .side`);
    const nf = await box(narrow.page, `#${id} figure`);
    assert.ok(nf.t >= nt.b - 1, `${id}: on a phone the clip comes after the text`);
    await narrow.context.close();
  }
});

test("clips swap sides from one row to the next", async () => {
  const { context, page } = await open();
  for (const id of ["translate", "follow", "archive"]) assert.ok((await box(page, `#${id} figure`)).l < (await box(page, `#${id} .side`)).l, `${id} clip first`);
  for (const id of ["top", "select", "keys", "anki"]) assert.ok((await box(page, `#${id} .side`)).l < (await box(page, `#${id} figure`)).l, `${id} text first`);
  await context.close();
});

test("wide sections show the clip at full width", async () => {
  const { context, page } = await open();
  for (const id of ["ocr", "themes"]) {
    const s = await box(page, `#${id}`);
    const f = await box(page, `#${id} figure`);
    assert.ok(f.w >= s.w * 0.95, `${id}: clip ${f.w} of ${s.w}`);
  }
  await context.close();
});

test("the terminal shows two clips side by side", async () => {
  const { context, page } = await open();
  const figs = await page.$$eval("#cli figure", (fs) => fs.map((f) => { const r = f.getBoundingClientRect(); return [r.left, r.right, Math.round(r.top)]; }));
  assert.equal(figs.length, 2);
  assert.ok(figs[0][1] <= figs[1][0], `${figs}`);
  assert.ok(Math.abs(figs[0][2] - figs[1][2]) < 4, `${figs}`);
  assert.equal(await page.$eval("#cli figure:nth-of-type(2)", (f) => f.id), "history");
  await context.close();
});

test("the keys are keycaps", async () => {
  const { context, page } = await open();
  const caps = await page.$$eval("#keys .cap kbd", (ks) => ks.map((k) => k.textContent.trim()));
  assert.equal(caps.length, 12, `${caps}`);
  assert.ok(caps.includes("f") && caps.includes("e"), `${caps}`);
  await context.close();
});

test("install puts steps beside the config", async () => {
  const { context, page } = await open();
  const steps = await box(page, "#install .steps");
  const config = await box(page, "#install .config");
  assert.ok(steps.r <= config.l, `${steps.r} ${config.l}`);
  await context.close();
});

test("the footer credits saeed", async () => {
  const { context, page } = await open();
  assert.match(await page.textContent("footer"), /built by saeed/);
  assert.equal(await page.$eval("footer a[href='https://saeed.cool']", (a) => a.textContent.trim()), "saeed");
  await context.close();
});

const span = (page, key) => page.$eval(`[data-k="${key}"]`, (e) => { const r = e.getBoundingClientRect(); return { l: r.left, r: r.right, y: r.top + r.height / 2 }; });
const popupBox = (page) => page.$eval("#popup", (p) => (p.hidden ? null : p.getBoundingClientRect().toJSON()));

test("the hero popup stays hidden until text is selected", async () => {
  const { context, page } = await open();
  assert.equal(await popupBox(page), null);
  assert.equal(await page.$$eval("#top video", (v) => v.length), 0, "the hero is the live demo, not a clip");
  await context.close();
});

test("selecting a sentence opens its translation under the pointer, and it follows", async () => {
  const { context, page } = await open();
  const s = await span(page, "s3");
  await page.mouse.move(s.l + 1, s.y);
  await page.mouse.down();
  await page.mouse.move(s.r - 1, s.y, { steps: 10 });
  await page.mouse.up();
  await page.waitForTimeout(100);
  const b = await popupBox(page);
  assert.ok(b, "popup opens");
  assert.equal(await page.textContent("#popup .pdir"), "English → Arabic");
  assert.match(await page.textContent("#popup .ptext"), /لا أحد هنا/);
  assert.ok(Math.abs(b.top - (s.y + 12)) < 2, `top ${b.top} under pointer ${s.y}`);
  await page.mouse.move(300, 200, { steps: 4 });
  await page.waitForTimeout(100);
  const moved = await popupBox(page);
  assert.ok(Math.abs(moved.left - 312) < 2 && Math.abs(moved.top - 212) < 2, `followed to ${moved.left},${moved.top}`);
  await page.keyboard.press("Space");
  await page.mouse.move(600, 500, { steps: 4 });
  await page.waitForTimeout(100);
  const pinned = await popupBox(page);
  assert.ok(Math.abs(pinned.left - 312) < 2, "pinned popup stays put");
  assert.equal(await page.isVisible("#popup .ppin"), true, "pinned shows the dot");
  await page.keyboard.press("s");
  assert.equal(await page.textContent("#popup .pdir"), "Arabic → English");
  await page.keyboard.press("Escape");
  assert.equal(await popupBox(page), null, "escape closes it");
  await context.close();
});

test("a single word shows its dictionary, and a shows more", async () => {
  const { context, page } = await open();
  const at = await page.evaluate(() => {
    const t = document.querySelector('[data-k="s6"]').firstChild;
    const i = t.data.indexOf("run");
    const r = document.createRange();
    r.setStart(t, i);
    r.setEnd(t, i + 3);
    const b = r.getBoundingClientRect();
    return [b.left + b.width / 2, b.top + b.height / 2];
  });
  await page.mouse.dblclick(at[0], at[1]);
  await page.waitForTimeout(100);
  assert.equal(await page.textContent("#popup .ptext"), "يجري");
  assert.equal(await page.textContent("#popup .pread"), "yajri");
  const short = await page.$$eval("#popup .pdict .pos", (p) => p.map((e) => e.textContent));
  assert.deepEqual(short, ["verb", "noun"]);
  await page.keyboard.press("a");
  assert.ok((await page.textContent("#popup .pdict")).includes("fill, run, hold"), "the full dictionary");
  await context.close();
});

test("the arabic line translates to english", async () => {
  const { context, page } = await open();
  const s = await span(page, "s4");
  await page.mouse.click((s.l + s.r) / 2, s.y, { clickCount: 3 });
  await page.waitForTimeout(100);
  assert.equal(await page.textContent("#popup .pdir"), "Arabic → English");
  assert.equal(await page.textContent("#popup .ptext"), "How are you today?");
  await context.close();
});

test("a sentence opens from the keyboard and escape gives focus back", async () => {
  const { context, page } = await open();
  await page.focus('[data-k="s1"]');
  await page.keyboard.press("Enter");
  assert.match(await page.textContent("#popup .ptext"), /يستيقظ السوق/);
  await page.focus("#popup .pkeys button");
  await page.keyboard.press("Escape");
  assert.equal(await popupBox(page), null);
  assert.equal(await page.evaluate(() => document.activeElement.dataset.k), "s1");
  await context.close();
});

test("on a phone a tap opens the popup below the sentence, inside the screen", async () => {
  const { context, page } = await open({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  await page.$eval('[data-k="s5"]', (e) => e.scrollIntoView({ block: "center" }));
  await page.tap('[data-k="s5"]');
  await page.waitForTimeout(100);
  const b = await popupBox(page);
  assert.ok(b && b.left >= 0 && b.right <= 390, `popup ${b && b.left}..${b && b.right}`);
  assert.equal(await page.textContent("#popup .ptext"), "بحلول الظهر تمتلئ الشوارع.");
  await context.close();
});
