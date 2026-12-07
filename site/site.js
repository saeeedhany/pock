const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
document.documentElement.classList.toggle("motion", !reduced);
document.documentElement.classList.add("js");

const play = (v) => v.play().catch(() => {});

const label = (video, button) => {
  const verb = video.paused ? "play" : "pause";
  button.textContent = verb;
  button.setAttribute("aria-label", `${verb} the ${button.dataset.clip} clip`);
};

for (const figure of document.querySelectorAll("figure")) {
  const video = figure.querySelector("video");
  const button = figure.querySelector("button.toggle");
  if (!video || !button) continue;
  video.removeAttribute("controls");
  const full = figure.querySelector("button.full");
  if (full) {
    const enter = video.requestFullscreen || video.webkitRequestFullscreen || video.webkitEnterFullscreen;
    full.setAttribute("aria-label", `show the ${full.dataset.clip} clip full screen`);
    if (enter) {
      full.addEventListener("click", () => {
        delete video.dataset.held;
        play(video);
        Promise.resolve(enter.call(video)).catch(() => {});
      });
    } else {
      full.hidden = true;
    }
  }
  const toggle = () => {
    if (video.paused) {
      delete video.dataset.held;
      play(video);
    } else {
      video.dataset.held = "1";
      video.pause();
    }
  };
  button.addEventListener("click", toggle);
  video.addEventListener("click", toggle);
  video.addEventListener("play", () => label(video, button));
  video.addEventListener("pause", () => label(video, button));
  label(video, button);
}

if (!reduced) {
  const watcher = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (e.isIntersecting && !e.target.dataset.held) play(e.target);
        else e.target.pause();
      }
    },
    { threshold: 0.25 }
  );
  document.querySelectorAll("video").forEach((v) => watcher.observe(v));
}

for (const button of document.querySelectorAll("button.copy")) {
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(button.dataset.copy);
      button.textContent = "copied";
    } catch {
      button.textContent = "select it";
    }
    setTimeout(() => (button.textContent = "copy"), 1600);
  });
}

const install = document.querySelector(".install");
if (install) {
  const code = install.querySelector(".cmd code");
  const copy = install.querySelector(".copy");
  const tabs = [...install.querySelectorAll('[role="tab"]')];
  const choose = (tab) => {
    for (const t of tabs) t.setAttribute("aria-selected", String(t === tab));
    for (const t of tabs) t.tabIndex = t === tab ? 0 : -1;
    code.textContent = tab.dataset.cmd;
    copy.dataset.copy = tab.dataset.cmd;
  };
  tabs.forEach((tab, i) => {
    tab.addEventListener("click", () => choose(tab));
    tab.addEventListener("keydown", (e) => {
      const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (!step) return;
      const next = tabs[(i + step + tabs.length) % tabs.length];
      choose(next);
      next.focus();
    });
  });
  choose(tabs.find((t) => t.getAttribute("aria-selected") === "true") || tabs[0]);
}

const EN = "English";
const AR = "Arabic";

const SENTENCES = {
  title: { from: EN, to: AR, text: "صباح بطيء في المدينة القديمة", back: "A slow morning in the old city" },
  s1: { from: EN, to: AR, text: "يستيقظ السوق قبل أن تشرق الشمس.", back: "The market wakes up before the sun rises." },
  s2: { from: EN, to: AR, text: "يرصّ الخبازون الخبز الدافئ على ألواح خشبية بينما يُسكب أول شاي في اليوم.", back: "Bakers stack warm bread on wooden boards while the first tea of the day is poured." },
  s3: { from: EN, to: AR, text: "لا أحد هنا في عجلة من أمره، ومع ذلك يُنجز كل شيء في وقته بطريقة ما.", back: "No one here is in a hurry, yet somehow everything gets done on time." },
  s4: { from: AR, to: EN, text: "How are you today?", back: "كيف حالك اليوم؟" },
  s5: { from: EN, to: AR, text: "بحلول الظهر تمتلئ الشوارع.", back: "By noon the streets are full." },
  s6: { from: EN, to: AR, text: "رجل يبيع البرتقال من عربة، والأطفال يركضون بين الأكشاك، وراديو قديم يذيع أغاني يبدو أن الجميع يحفظونها عن ظهر قلب.", back: "A man sells oranges from a cart, children run between the stalls, and an old radio plays songs that everyone seems to know by heart." },
};

const WORDS = {
  market: ["سوق", "suq"], sun: ["شمس", "shams"], bakers: ["خبازون", "khabbazun"], bread: ["خبز", "khubz"],
  warm: ["دافئ", "dafi'"], wooden: ["خشبي", "khashabi"], boards: ["ألواح", "alwah"], tea: ["شاي", "shay"],
  day: ["يوم", "yawm"], first: ["أول", "awwal"], morning: ["صباح", "sabah"], city: ["مدينة", "madina"],
  old: ["قديم", "qadim"], slow: ["بطيء", "bati'"], hurry: ["عجلة", "'ajala"], time: ["وقت", "waqt"],
  noon: ["ظهر", "zuhr"], streets: ["شوارع", "shawari'"], full: ["ممتلئ", "mumtali'"], man: ["رجل", "rajul"],
  oranges: ["برتقال", "burtuqal"], cart: ["عربة", "'araba"], children: ["أطفال", "atfal"], stalls: ["أكشاك", "akshak"],
  radio: ["راديو", "radyu"], songs: ["أغاني", "aghani"], heart: ["قلب", "qalb"],
};

const ARABIC_WORDS = { "كيف": ["How", "kayf"], "اليوم": ["Today", "alyawm"] };

const RUN = {
  text: "يجري",
  read: "yajri",
  short: [["verb", "شغل، ركض، ترشح، جري، سحب، جرى"], ["noun", "جولة، ركض، ترشيح، مجرى، مسار، المدى البعيد"]],
  long: [
    ["verb", [["شغل", "fill, run, hold, work, turn on, engage"], ["ركض", "run, race, quicken, pace"], ["ترشح", "nominate, run, stand, filter, transpire"], ["جري", "run"], ["سحب", "pull, withdraw, drag, draw, tow, run"], ["جرى", "run, take place, execute, roll, occur"], ["أدار", "run, manage, administer, work, order"], ["هرول", "jog, scurry, run, rush, hurry, trot"]]],
    ["noun", [["جولة", "round, tour, run, ride, swing, circuit"], ["ركض", "running, run, race"], ["مجرى", "stream, run, current, trend, drift"], ["مسار", "path, course, track, route, trajectory"]]],
  ],
  example: "I'll run you a nice hot bath",
};

const passage = document.getElementById("passage");
const popup = document.getElementById("popup");

if (passage && popup) {
  const el = (sel) => popup.querySelector(sel);
  const state = { open: false, pinned: false, entry: null, back: false, more: false, starred: false, from: null, pointer: { x: 0, y: 0 } };
  let noteTimer = 0;

  const node = (tag, cls, text, rtl) => {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text !== undefined) n.textContent = text;
    if (rtl) {
      n.dir = "rtl";
      n.lang = "ar";
    }
    return n;
  };

  const note = (text) => {
    const n = el(".pnote");
    n.textContent = text;
    n.hidden = false;
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => (n.hidden = true), 1800);
  };

  const view = () => {
    const e = state.entry;
    const from = state.back ? e.to : e.from;
    const to = state.back ? e.from : e.to;
    const source = state.back ? e.text : e.source;
    const result = state.back ? e.back : e.text;
    el(".pdir").textContent = `${from} → ${to}`;
    el(".pstar").hidden = !state.starred;
    el(".ppin").hidden = !state.pinned;
    const src = el(".psrc");
    src.textContent = source;
    src.dir = from === AR ? "rtl" : "ltr";
    const body = el(".pbody");
    body.replaceChildren(node("div", "ptext", result, to === AR));
    if (e.read && !state.back) body.append(node("div", "pread", e.read, to === AR));
    if (e.dict && !state.back) {
      const dict = node("div", "pdict");
      if (state.more) {
        for (const [pos, rows] of e.dict.long) {
          const head = node("div", "", undefined, true);
          head.append(node("span", "pos", pos));
          dict.append(head);
          const grid = node("div", "more");
          for (const [ar, en] of rows) {
            grid.append(node("span", "", en));
            grid.append(node("b", "", ar, true));
          }
          dict.append(grid);
        }
        dict.append(node("div", "pex", `"${e.dict.example}"`));
      } else {
        for (const [pos, terms] of e.dict.short) {
          const row = node("div", "", undefined, true);
          row.append(node("span", "pos", pos), node("span", "", terms));
          dict.append(row);
        }
      }
      body.append(dict);
    }
    const keys = el(".pkeys");
    keys.replaceChildren();
    const actions = [["Copy", "y"], ["Swap", "s"]];
    if ("speechSynthesis" in window) actions.push(["Speak", "p"]);
    if (e.dict && !state.back) actions.push(["More", "a"]);
    for (const [label, key] of actions) {
      const b = node("button", "", `${label} ${key}`);
      b.type = "button";
      b.addEventListener("click", () => act(key));
      keys.append(b);
    }
  };

  const place = (x, y) => {
    const w = popup.offsetWidth;
    const h = popup.offsetHeight;
    let left = x + 12;
    let top = y + 12;
    if (left + w > innerWidth - 8) left = Math.max(8, innerWidth - w - 8);
    if (top + h > innerHeight - 8) top = Math.max(8, y - h - 12);
    popup.style.transform = `translate(${Math.round(left)}px, ${Math.round(top)}px)`;
  };

  const anchor = () => {
    if (state.from) {
      const r = state.from.getBoundingClientRect();
      place(Math.min(r.left, innerWidth - 20), r.bottom);
    } else {
      place(state.pointer.x, state.pointer.y);
    }
  };

  const mark = (spans) => {
    passage.querySelectorAll(".s.on").forEach((s) => s.classList.remove("on"));
    spans.forEach((s) => s.classList.add("on"));
  };

  const close = () => {
    if (!state.open) return;
    state.open = false;
    popup.hidden = true;
    mark([]);
    if (state.from && document.activeElement && popup.contains(document.activeElement)) state.from.focus();
  };

  const show = (entry, opts) => {
    Object.assign(state, { open: true, entry, back: false, more: false, starred: false, pinned: opts.pinned, from: opts.from || null });
    el(".pnote").hidden = true;
    view();
    popup.hidden = false;
    anchor();
  };

  const speak = () => {
    const e = state.entry;
    const text = state.back ? e.back : e.text;
    const lang = (state.back ? e.from : e.to) === AR ? "ar" : "en";
    const voices = speechSynthesis.getVoices();
    if (voices.length && !voices.some((v) => v.lang.toLowerCase().startsWith(lang))) {
      note(`this browser has no ${lang === "ar" ? "arabic" : "english"} voice`);
      return;
    }
    const u = new SpeechSynthesisUtterance(text);
    u.lang = lang;
    speechSynthesis.cancel();
    speechSynthesis.speak(u);
  };

  const act = (key) => {
    const e = state.entry;
    if (key === "y" || key === "Y") {
      const text = key === "y" ? (state.back ? e.back : e.text) : (state.back ? e.text : e.source);
      navigator.clipboard?.writeText(text).then(() => note("Copied"), () => note("Copy is blocked here"));
    } else if (key === "s") {
      state.back = !state.back;
      state.more = false;
      view();
      anchor();
    } else if (key === "a" && e.dict && !state.back) {
      state.more = !state.more;
      view();
      anchor();
    } else if (key === "p" && "speechSynthesis" in window) {
      speak();
    } else if (key === "f") {
      state.starred = !state.starred;
      view();
      note(state.starred ? "Starred" : "Unstarred");
    } else if (key === " ") {
      state.pinned = !state.pinned;
      view();
      if (!state.pinned && !state.from) anchor();
    }
  };

  const sentence = (spans) => {
    const parts = spans.map((s) => SENTENCES[s.dataset.k]);
    return {
      from: parts[0].from,
      to: parts[0].to,
      source: spans.map((s) => s.textContent).join(" "),
      text: parts.map((p) => p.text).join(" "),
      back: parts.map((p) => p.back).join(" "),
    };
  };

  const lookup = (text, spans) => {
    const word = text.replace(/[.,،؟?!“”"']/g, "").trim();
    const lower = word.toLowerCase();
    if (!/\s/.test(word)) {
      if (lower === "run") return { from: EN, to: AR, source: word, text: RUN.text, read: RUN.read, dict: RUN, back: "run" };
      if (WORDS[lower]) return { from: EN, to: AR, source: word, text: WORDS[lower][0], read: WORDS[lower][1], back: lower };
      if (ARABIC_WORDS[word]) return { from: AR, to: EN, source: word, text: ARABIC_WORDS[word][0], read: "", back: word };
    }
    return spans.length ? sentence(spans) : null;
  };

  const fromSelection = () => {
    const sel = getSelection();
    if (!sel || sel.isCollapsed || !sel.rangeCount) return null;
    const range = sel.getRangeAt(0);
    if (!passage.contains(range.commonAncestorContainer)) return null;
    const text = sel.toString().trim();
    if (!text) return null;
    const spans = [...passage.querySelectorAll(".s")].filter((s) => range.intersectsNode(s));
    return lookup(text, spans);
  };

  const coarse = matchMedia("(pointer: coarse)");

  passage.addEventListener("mouseup", (e) => {
    state.pointer = { x: e.clientX, y: e.clientY };
    if (document.activeElement?.classList.contains("s")) document.activeElement.blur();
    setTimeout(() => {
      const entry = fromSelection();
      if (entry) show(entry, { pinned: false });
      else if (!state.from) close();
    }, 0);
  });

  passage.addEventListener("click", (e) => {
    if (!coarse.matches) return;
    const s = e.target.closest(".s");
    if (!s) return;
    mark([s]);
    show(sentence([s]), { pinned: true, from: s });
  });

  for (const s of passage.querySelectorAll(".s")) {
    s.tabIndex = 0;
    s.setAttribute("role", "button");
    s.setAttribute("aria-label", `translate: ${s.textContent}`);
    s.addEventListener("keydown", (e) => {
      if (e.key !== "Enter") return;
      e.preventDefault();
      mark([s]);
      show(sentence([s]), { pinned: true, from: s });
    });
  }

  let frame = 0;
  document.addEventListener("mousemove", (e) => {
    state.pointer = { x: e.clientX, y: e.clientY };
    if (!state.open || state.pinned || state.from) return;
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => place(state.pointer.x, state.pointer.y));
  });

  document.addEventListener("mousedown", (e) => {
    if (!state.open || popup.contains(e.target)) return;
    if (passage.contains(e.target) && !state.from) return;
    close();
  });

  addEventListener("resize", () => state.open && anchor());
  addEventListener("scroll", () => state.open && state.from && anchor(), { passive: true });

  document.addEventListener("keydown", (e) => {
    if (!state.open || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "Escape") {
      e.preventDefault();
      close();
      return;
    }
    if (document.activeElement && document.activeElement.closest("button") && (e.key === " " || e.key === "Enter")) return;
    if (["y", "Y", "s", "a", "p", "f", " "].includes(e.key)) {
      e.preventDefault();
      act(e.key);
    }
  });
}
