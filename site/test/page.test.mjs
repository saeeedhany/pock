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
  assert.deepEqual(ids, ["top", "translate", "follow", "ocr", "keys", "cli", "history", "themes", "install"]);
  await context.close();
});

test("clips play only while on screen", async () => {
  const { context, page } = await open();
  await page.waitForTimeout(1500);
  assert.equal(await playing(page, "top"), true, "hero should play");
  assert.equal(await playing(page, "history"), false, "history should wait");
  await page.$eval("#history video", (v) => v.scrollIntoView({ block: "center" }));
  await page.waitForTimeout(1500);
  assert.equal(await playing(page, "history"), true, "history should play once visible");
  assert.equal(await playing(page, "top"), false, "hero should pause off screen");
  await context.close();
});

test("reduced motion shows posters and play buttons", async () => {
  const { context, page } = await open({ reducedMotion: "reduce" });
  await page.waitForTimeout(1200);
  const states = await page.$$eval("video", (vs) => vs.map((v) => !v.paused));
  assert.ok(states.every((p) => !p), "no clip may autoplay");
  const buttons = await page.$$eval("figure button.play", (bs) => bs.filter((b) => b.offsetParent !== null).length);
  assert.equal(buttons, states.length);
  await page.click("#top figure button.play");
  await page.waitForTimeout(800);
  assert.equal(await playing(page, "top"), true, "play button starts the clip");
  await context.close();
});

test("copy button copies the install command", async () => {
  const { context, page } = await open();
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: url });
  await page.click("#top button.copy");
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), "cargo install --git https://github.com/saeeedhany/pock");
  await context.close();
});

test("no third party requests and every clip is described", async () => {
  const { context, page, hosts } = await open();
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await page.waitForTimeout(800);
  const allowed = new Set([`127.0.0.1:${port}`, "fonts.googleapis.com", "fonts.gstatic.com"]);
  for (const h of hosts) assert.ok(allowed.has(h), `unexpected request to ${h}`);
  const labels = await page.$$eval("video", (vs) => vs.map((v) => (v.getAttribute("aria-label") || "").length));
  assert.ok(labels.length === 8 && labels.every((n) => n > 20), `labels: ${labels}`);
  await context.close();
});
