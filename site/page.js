const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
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
  const ua = navigator.userAgent, os = /Windows/.test(ua) ? "Windows" : /Linux|X11/.test(ua) && !/Android/.test(ua) ? "Linux" : "Mac";
  const get = document.getElementById("get");
  get.href = document.querySelector(`[data-os="${os}"]`).href;
  get.textContent = "Download for " + os;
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

// Typed dates, read the way the app reads them (crates/columns/src/typed.rs), without times.
(() => {
  const input = document.getElementById("when"), out = document.getElementById("day"), tries = document.getElementById("tries");
  const DAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"], MONTHS = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
  const DAY_NAMES = [/^sun(day)?$/, /^mon(day)?$/, /^tue(s|sday)?$/, /^wed(nesday)?$/, /^thu(r|rs|rsday)?$/, /^fri(day)?$/, /^sat(urday)?$/];
  const read = text => {
    const s = text.toLowerCase().replace(/,/g, " ").trim().replace(/\s+/g, " "), now = new Date();
    const plus = n => new Date(now.getFullYear(), now.getMonth(), now.getDate() + n);
    if (/^(today|tod|now)$/.test(s)) return plus(0);
    if (/^(tomorrow|tom|tmr)$/.test(s)) return plus(1);
    if (s === "yesterday") return plus(-1);
    let m = s.match(/^([+-]?\d{1,3}) ?(d|days?|w|wk|weeks?|m|mo|months?)$/);
    if (m) return plus(+m[1] * ({ d: 1, w: 7, m: 30 })[m[2][0]]);
    const wd = DAY_NAMES.findIndex(d => d.test(s.replace(/^next /, "")));
    if (wd >= 0) return plus((wd - now.getDay() + 6) % 7 + 1);
    const make = (y, mo, d) => { const x = new Date(y, mo, d); return x.getMonth() === mo && x.getDate() === d ? x : null; };
    if ((m = s.match(/^(\d{4})[-/](\d{1,2})[-/](\d{1,2})$/))) return make(+m[1], m[2] - 1, +m[3]);
    m = s.match(/^(\d{1,2}) ([a-z]{3,9})(?: (\d{4}))?$/);
    if (!m && (m = s.match(/^([a-z]{3,9}) (\d{1,2})(?: (\d{4}))?$/))) m = [m[0], m[2], m[1], m[3]];
    if (!m) return null;
    const mo = MONTHS.indexOf(m[2].slice(0, 3));
    if (mo < 0) return null;
    if (m[3]) return make(+m[3], mo, +m[1]);
    const x = make(now.getFullYear(), mo, +m[1]);
    return x && plus(0) - x > 60 * 864e5 ? make(now.getFullYear() + 1, mo, +m[1]) : x;
  };
  const show = () => {
    const d = read(input.value);
    out.textContent = d ? d.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" }) : input.value.trim() ? "not a date" : "any day";
  };
  input.addEventListener("input", show);
  tries.hidden = false;
  tries.addEventListener("click", e => { if (e.target.matches("button")) { input.value = e.target.textContent; show(); } });
  show();
})();

// The icon's bars open out when they come into view.
if (!still) {
  const bars = document.getElementById("bars");
  bars.classList.add("shut");
  whenSeen(bars, .35, () => bars.classList.remove("shut"));
}
