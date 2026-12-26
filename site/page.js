const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const visitorSystem = (ua => /Windows/.test(ua) ? "Windows" : /Linux|X11/.test(ua) && !/Android/.test(ua) ? "Linux" : "Mac")(navigator.userAgent);
const whenSeen = (el, amount, then) => new IntersectionObserver((seen, watch) => {
  if (seen[0].isIntersecting) { watch.disconnect(); then(); }
}, { threshold: amount }).observe(el);

// Links to an answer open it.
const openAnswer = () => {
  const answer = location.hash && document.getElementById(location.hash.slice(1));
  const details = answer && answer.closest("details");
  if (details) { details.open = true; details.scrollIntoView(); }
};
addEventListener("hashchange", openAnswer);
openAnswer();

// The first button downloads for the visitor's own computer.
(() => {
  const get = document.getElementById("get");
  get.href = document.querySelector(`[data-os="${visitorSystem}"]`).href;
  get.textContent = "Download for " + visitorSystem;
})();

// The two opening times, at their real speed. The number gets wider as the wait gets longer.
(() => {
  const colours = ["#fdab3d", "#00c875", "#e2445c", "#579bfc", "#a25ddc"], priority = ["#e2445c", "#ffcb00", "#579bfc"];
  const html = Array.from({ length: 11 }, (_, i) => `<div style="--w:${48 + (i * 37) % 44}%"><i></i><i style="--c:${colours[(i * i + 3 * i) % 5]}"></i><i></i><i style="--c:${priority[(i * 5 + (i >> 1)) % 3]}"></i></div>`).join("");
  document.querySelectorAll(".pane").forEach(p => p.innerHTML = html);
  const [ours, theirs] = document.querySelectorAll(".lane"), count = document.getElementById("count"), replay = document.getElementById("replay");
  const total = 10.5;
  let frame;
  const play = () => {
    cancelAnimationFrame(frame);
    ours.classList.add("wait"); theirs.classList.add("wait");
    const number = theirs.querySelector("b"), start = performance.now();
    const tick = now => {
      const t = Math.min(Math.max(now - start, 0) / 1000, total);
      if (t >= .2) ours.classList.remove("wait");
      count.textContent = t.toFixed(1);
      if (!still) number.style.setProperty("--wide", 60 + 91 * t / total + "%");
      if (t < total) frame = requestAnimationFrame(tick); else theirs.classList.remove("wait");
    };
    frame = requestAnimationFrame(tick);
  };
  replay.hidden = false;
  replay.addEventListener("click", play);
  if (!still) whenSeen(document.querySelector(".race"), .6, play);
})();

// The icon's bars open out when they come into view.
if (!still) {
  const bars = document.getElementById("bars");
  bars.classList.add("shut");
  whenSeen(bars, .35, () => bars.classList.remove("shut"));
}
