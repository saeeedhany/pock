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
