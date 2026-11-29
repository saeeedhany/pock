import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const require = createRequire(join(process.argv[2], "package.json"));
const { chromium } = require("playwright-core");
const out = process.argv[3];

const style = `
  * { margin: 0; box-sizing: border-box; }
  html, body { width: 1920px; height: 1080px; overflow: hidden; }
  body { background: #161717; color: #c8c5bf; font-family: "JetBrains Mono", monospace; }
  body.clear { background: transparent; }
  .center { position: absolute; inset: 0; display: flex; flex-direction: column; justify-content: center; padding: 0 200px; }
  .mark { color: #c2a46a; font: 700 40px/1 "JetBrains Mono"; margin-bottom: 44px; }
  h1 { font: 700 104px/1.22 "JetBrains Mono"; color: #d8d6d2; }
  .sel { background: #574d37; box-decoration-break: clone; -webkit-box-decoration-break: clone; padding: 0 0.08em; }
  .plain .sel { background: transparent; }
  .lead { margin-top: 44px; font: 400 36px/1.5 "Noto Sans"; color: #8f8c86; }
  .install { margin-top: 56px; display: inline-flex; align-self: flex-start; padding: 26px 34px; border: 2px solid #3b3e3e; border-radius: 14px; background: #1a1b1b; font: 500 38px/1 "JetBrains Mono"; color: #d8d6d2; }
  .install b { color: #c2a46a; font-weight: 500; margin-right: 22px; }
  .links { margin-top: 48px; display: flex; gap: 64px; font: 500 36px/1 "JetBrains Mono"; color: #c8c5bf; }
  .links span { color: #6f6c68; margin-right: 14px; }
  .cap { position: absolute; left: 160px; right: 160px; bottom: 58px; display: flex; align-items: baseline; gap: 28px; font: 500 40px/1.2 "JetBrains Mono"; color: #d8d6d2; }
  .cap .n { color: #c2a46a; font-size: 30px; }
  .cap .by { margin-left: auto; color: #6f6c68; font-size: 28px; }
  .hole { position: absolute; border-radius: 18px; box-shadow: 0 0 0 2000px #161717; outline: 2px solid #3b3e3e; outline-offset: 0; }
`;

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");

const pages = {
  title: (plain) => `<div class="center ${plain ? "plain" : ""}">
    <div class="mark">pock</div>
    <h1><span class="sel">translate anything</span><br><span class="sel">on your screen</span></h1>
    <p class="lead">a fast translator for x11 desktops like dwm, i3 and bspwm</p>
  </div>`,
  end: () => `<div class="center">
    <div class="mark">pock</div>
    <h1 style="font-size:84px"><span class="sel">translate anything</span><br><span class="sel">on your screen</span></h1>
    <div class="install"><b>$</b>cargo install --git https://github.com/saeeedhany/pock</div>
    <div class="links"><div><span>site</span>pock.saeed.cool</div><div><span>code</span>github.com/saeeedhany/pock</div></div>
  </div>`,
  front: (x, y, w, h, n, text) => `<div class="hole" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px"></div>
    <div class="cap"><span class="n">${n}</span><span>${esc(text)}</span><span class="by">pock</span></div>`,
};

const browser = await chromium.launch({ executablePath: "/usr/bin/chromium" });
const page = await browser.newPage({ viewport: { width: 1920, height: 1080 } });
for (const line of readFileSync(0, "utf8").split("\n").filter(Boolean)) {
  const [name, kind, ...args] = line.split("\t");
  let body;
  let clear = false;
  if (kind === "title") body = pages.title(args[0] === "plain");
  else if (kind === "end") body = pages.end();
  else if (kind === "front") {
    const [x, y, w, h, n, text] = args;
    body = pages.front(x, y, w, h, n, text);
    clear = true;
  } else throw new Error(`unknown card ${kind}`);
  await page.setContent(`<!doctype html><html><head><meta charset="utf-8"><style>${style}</style></head><body class="${clear ? "clear" : ""}">${body}</body></html>`);
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: join(out, `${name}.png`), omitBackground: clear });
}
await browser.close();
