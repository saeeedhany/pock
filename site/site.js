const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
document.documentElement.classList.toggle("motion", !reduced);

const play = (v) => v.play().catch(() => {});

for (const figure of document.querySelectorAll("figure")) {
  const video = figure.querySelector("video");
  const button = figure.querySelector("button.play");
  if (!video) continue;
  video.addEventListener("click", () => (video.paused ? play(video) : video.pause()));
  if (reduced && button) {
    button.hidden = false;
    button.addEventListener("click", () => play(video));
    video.addEventListener("play", () => (button.hidden = true));
    video.addEventListener("pause", () => (button.hidden = false));
  }
}

if (!reduced) {
  const watcher = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (e.isIntersecting) play(e.target);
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
