// "How to install": the steps on the left are the page's own text (index.html); this file
// adds a drawn screen on the right that acts each one out. A scene is a picture plus beats:
// [seconds, command, target, more]. Scenes are found by each step's data-scene, so a step
// can be taken out of index.html without touching anything here.
(() => {
  const root = document.getElementById("setup"), lists = [...root.querySelectorAll("[data-system]")];
  const version = document.getElementById("version").textContent;
  const name = { Mac: `Tuesday-${version}-macos-arm64`, Windows: `Tuesday-${version}-windows-x86_64`, Linux: `Tuesday-${version}-linux-x86_64` };

  // ---- Drawing ----
  const logo = '<img src="img/icon.svg" alt="">';
  const svg = (inside, box = "0 0 24 24") => `<svg viewBox="${box}">${inside}</svg>`;
  const FOLDER = svg('<path d="M3 9a5 5 0 0 1 5-5h13l5 5h30a5 5 0 0 1 5 5v31a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5z" fill="#579bfc"/><path d="M3 17h58v28a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5z" fill="#8bbafd"/>', "0 0 64 54");
  const FILE = svg('<path d="M9 3h22l12 12v36a3 3 0 0 1-3 3H9a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3z" fill="#fff" stroke="#9aa1ad" stroke-width="1.5"/><path d="M31 3v12h12" fill="#dfe3ea" stroke="#9aa1ad" stroke-width="1.5"/><path d="M24 8v24" stroke="#9aa1ad" stroke-width="4" stroke-dasharray="3 3"/>', "0 0 49 57");
  const PLAIN = FILE.replace(/<path d="M24 8.*?\/>/, "");
  const controls = { Mac: '<u class="k-lights"><s></s><s></s><s></s></u>', Windows: '<u class="k-win"><s></s><s></s><s></s></u>', Linux: '<u class="k-lin">×</u>' };
  const win = (sys, title, body, more = "") => `<div class="k-w ${more}"><div class="k-bar k-${sys}">${controls[sys]}<b>${title}</b></div><div class="k-body">${body}</div></div>`;
  const browser = (sys, address, body, more = "") => win(sys, `<span class="k-url">${address}</span>`, body, "k-browser " + more);
  const item = (cls, art, label) => `<div class="k-item ${cls}">${art}<span>${label}</span></div>`;
  const grey = (w, more = "") => `<i class="k-grey ${more}" style="width:${w}px"></i>`;

  // Tuesday itself, small. The words are the app's (render_token_screen in crates/app/src/root.rs).
  const C = ["#fdab3d", "#00c875", "#e2445c", "#579bfc", "#a25ddc"];
  const board = `<div class="k-board off"><div class="k-side">${grey(46)}${grey(70)}${grey(58, "on")}${grey(64)}</div><div class="k-rows"><b>Your boards</b>${[92, 120, 78, 108, 88, 116, 70].map((w, i) => `<p class="off k-r${i}" style="--c:${C[(i * 3 + 1) % 5]};--d:${C[(i * 2) % 5]}">${grey(w)}<i></i><i></i></p>`).join("")}</div></div>`;
  const connect = sys => `<div class="k-connect"><b>Connect to monday.com</b><p>In monday.com, open your avatar → Developers → My access tokens, copy your token, then press the button.${sys === "Mac" ? " It is kept in your Mac's Keychain." : ""}</p><span class="k-main">Paste token from clipboard</span></div>`;
  const tuesday = (sys, more = "") => win(sys, "", connect(sys) + board, "k-tuesday " + more);

  // ---- The steps ----
  const files = sys => {
    const linux = sys === "Linux", folder = name[sys], zip = folder + (linux ? ".tar.gz" : ".zip");
    return {
      html: win(sys, '<span class="k-at">Downloads</span>', `<div class="k-files k-one">${item("k-zip", FILE, zip)}${item("k-dir off", FOLDER, folder)}</div>
        <div class="k-files k-two off">${linux ? item("", PLAIN, "tuesday.desktop") : ""}${item("k-exe", logo, linux ? "tuesday" : "Tuesday.exe")}${linux ? item("", PLAIN, "tuesday.svg") : ""}</div>
        <div class="k-menu off">${linux ? "" : `<span>Open</span>`}<span class="k-extract">${linux ? "Extract Here" : "Extract All…"}</span><span>${linux ? "Move to Trash" : "Delete"}</span></div>`),
      beats: [[.5, "go", ".k-zip svg"], [1.3, "tap", ".k-zip"], [1.4, "show", ".k-menu"], [1.9, "go", ".k-extract"], [2.7, "tap", ".k-extract"], [2.9, "hide", ".k-menu"], [3.2, "show", ".k-dir"], [3.6, "go", ".k-dir svg"], [4.4, "tap", ".k-dir"], [4.6, "tap", ".k-dir"], [4.8, "hide", ".k-one"], [4.8, "show", ".k-two"], [4.8, "text", ".k-at", "Downloads › " + folder], [5.3, "go", ".k-exe img"], [5.9, "on", ".k-exe"]], end: 7,
    };
  };
  const SCENES = {
    download: sys => ({
      html: browser(sys, "Tuesday", `<div class="k-bars">${Object.keys(name).map(s => `<span class="${s === sys ? "k-get" : ""}">${s}</span>`).join("")}</div><div class="k-dl off">${sys === "Mac" ? logo : FILE.replace("<svg", '<svg class="k-f"')}<div><span>${name[sys]}${{ Mac: ".dmg", Windows: ".zip", Linux: ".tar.gz" }[sys]}</span><i class="k-load"></i><small>Downloading…</small></div></div>`),
      beats: [[.6, "go", ".k-get"], [1.5, "tap", ".k-get"], [1.8, "show", ".k-dl"], [2.1, "on", ".k-load"], [3.8, "text", ".k-dl small", "Finished. It is in your Downloads folder."]], end: 5.2,
    }),
    drag: sys => ({
      html: item("k-disk", PLAIN, name.Mac + ".dmg") + win(sys, "Tuesday " + version, `<div class="k-files">${item("k-app", logo, "Tuesday")}${item("k-apps", FOLDER, "Applications")}</div><div class="k-done off">Tuesday is in Applications</div>`, "k-dmg off"),
      beats: [[.4, "go", ".k-disk svg"], [1.2, "tap", ".k-disk"], [1.4, "tap", ".k-disk"], [1.7, "show", ".k-dmg"], [2.2, "go", ".k-app img"], [3, "tap", ".k-app"], [3.2, "drag", ".k-app img", ".k-apps svg"], [3.2, "on", ".k-apps"], [4.2, "hide", ".k-app img"], [4.3, "show", ".k-done"], [4.4, "home", ".k-app img"], [5.2, "show", ".k-app img"]], end: 6.4,
    }),
    allow: sys => ({
      html: win(sys, "Privacy &amp; Security", `<div class="k-set"><div class="k-side">${grey(60)}${grey(74)}${grey(52)}<em>Privacy &amp; Security</em>${grey(66)}${grey(48)}</div><div class="k-pane"><b>Security</b><div class="k-card">${grey(190)}${grey(130)}</div><div class="k-card"><p>“Tuesday” was blocked to protect your Mac.</p><span class="k-btn k-anyway">Open Anyway</span></div></div></div>`, "k-settings off")
        + `<div class="k-alert k-first">${logo}<b>“Tuesday” Not Opened</b><p>Apple could not verify “Tuesday” is free of malware.</p><span class="k-btn">Move to Trash</span><span class="k-btn k-main k-ok">Done</span></div>`
        + `<div class="k-alert k-second off">${logo}<b>Open “Tuesday”?</b><p>Apple could not verify it.</p><span class="k-btn k-yes">Open Anyway</span><span class="k-btn k-main">Done</span></div>` + tuesday(sys, "off"),
      beats: [[1, "go", ".k-ok"], [1.9, "tap", ".k-ok"], [2.1, "hide", ".k-first"], [2.4, "show", ".k-settings"], [3.2, "go", ".k-anyway"], [4.3, "tap", ".k-anyway"], [4.6, "show", ".k-second"], [5.1, "go", ".k-yes"], [6, "tap", ".k-yes"], [6.2, "hide", ".k-second"], [6.2, "hide", ".k-settings"], [6.5, "show", ".k-tuesday"]], end: 7.8,
    }),
    run: sys => ({
      html: win(sys, name.Windows, `<div class="k-files">${item("k-exe", logo, "Tuesday.exe")}</div>`)
        + `<div class="k-smart off"><b>Windows protected your PC</b><p>Microsoft Defender SmartScreen prevented an unrecognized app from starting. <a class="k-more">More info</a></p><p class="k-info off">App: Tuesday.exe<br>Publisher: Unknown publisher</p><div><span class="k-run off">Run anyway</span><span>Don’t run</span></div></div>` + tuesday(sys, "off"),
      beats: [[.4, "go", ".k-exe img"], [1.2, "tap", ".k-exe"], [1.4, "tap", ".k-exe"], [1.8, "show", ".k-smart"], [2.6, "go", ".k-more"], [3.5, "tap", ".k-more"], [3.7, "show", ".k-info"], [3.7, "show", ".k-run"], [4.3, "go", ".k-run"], [5.2, "tap", ".k-run"], [5.4, "hide", ".k-smart"], [5.7, "show", ".k-tuesday"]], end: 7,
    }),
    terminal: sys => ({
      html: win(sys, "Terminal", `<p>~ $ <span class="k-type" style="--n:${14 + name.Linux.length}">cd ~/Downloads/${name.Linux}</span></p><p class="k-l2 off">$ <span class="k-type k-t2" style="--n:9">./tuesday</span></p>`, "k-term") + tuesday(sys, "off"),
      beats: [[.5, "on", ".k-type"], [2.4, "show", ".k-l2"], [2.7, "on", ".k-t2"], [4.2, "show", ".k-tuesday"]], end: 5.6,
    }),
    token: sys => ({
      html: browser(sys, "monday.com", `<div class="k-top">${grey(80)}<span class="k-me">You</span></div><div class="k-page">${[150, 210, 180, 230, 160].map(w => grey(w)).join("")}</div>
        <div class="k-dev off"><div class="k-side"><em>Developers</em>${grey(56)}${grey(70)}<span class="k-tokens">My access tokens</span>${grey(50)}</div><div class="k-pane"><b class="off k-tok">Personal API token</b><div class="k-field off k-tok"><span>••••••••••••••••••••</span><span class="k-btn k-main k-copy">Copy</span></div></div></div>
        <div class="k-menu k-mine off">${grey(70)}${grey(96)}<span class="k-devs">Developers</span>${grey(60)}</div>`),
      beats: [[.4, "go", ".k-me"], [1.3, "tap", ".k-me"], [1.5, "show", ".k-mine"], [2, "go", ".k-devs"], [2.8, "tap", ".k-devs"], [3, "hide", ".k-mine"], [3, "show", ".k-dev"], [3.5, "go", ".k-tokens"], [4.4, "tap", ".k-tokens"], [4.5, "on", ".k-tokens"], [4.6, "show", ".k-tok"], [5, "go", ".k-copy"], [5.9, "tap", ".k-copy"], [6, "text", ".k-copy", "Copied"]], end: 7.4,
    }),
    connect: sys => ({
      html: tuesday(sys),
      beats: [[.9, "go", ".k-connect .k-main"], [1.9, "tap", ".k-connect .k-main"], [2.2, "hide", ".k-connect"], [2.4, "show", ".k-board"], ...[0, 1, 2, 3, 4, 5, 6].map(i => [2.8 + i * .16, "show", ".k-r" + i])], end: 5.6,
    }),
    unpack: files,
  };

  // ---- The picture and its cursor ----
  const show = document.createElement("div");
  show.className = "setup-show";
  show.innerHTML = '<div class="k-stage" aria-hidden="true"><div class="k-screen"></div></div><button type="button" class="button quiet"></button>';
  root.append(show);
  const stage = show.firstElementChild, screen = stage.firstElementChild, button = show.lastElementChild;
  new ResizeObserver(() => screen.style.setProperty("--k", stage.clientWidth / 520)).observe(stage);
  // Where something is on the drawing, before any movement or scaling.
  const centre = el => {
    if (el instanceof SVGElement) { const p = el.parentElement, [x, y] = centre(p); return [x, y - p.offsetHeight / 2 + 28]; }
    let x = el.offsetWidth / 2, y = el.offsetHeight / 2;
    for (; el && el !== screen; el = el.offsetParent) { x += el.offsetLeft + el.clientLeft; y += el.offsetTop + el.clientTop; }
    return [x, y];
  };
  const all = s => screen.querySelectorAll(s), one = s => screen.querySelector(s);
  const point = s => { const [x, y] = centre(one(s)); one(".k-cursor").style.translate = `${x}px ${y}px`; };
  const DO = {
    go: point,
    tap: s => { if (still) return; for (const el of [one(s), one(".k-cursor")]) { el.classList.remove("k-tap"); void el.offsetWidth; el.classList.add("k-tap"); } },
    show: s => all(s).forEach(el => el.classList.remove("off")), hide: s => all(s).forEach(el => el.classList.add("off")),
    on: s => all(s).forEach(el => el.classList.add("on")), text: (s, words) => { one(s).textContent = words; },
    home: s => { one(s).style.translate = ""; },
    drag: (s, to) => { const a = centre(one(s)), b = centre(one(to)); one(s).style.translate = `${b[0] - a[0]}px ${b[1] - a[1]}px`; point(to); },
  };

  // ---- The player ----
  let system, steps, step = 0, scene, time = 0, next = 0, auto = true, playing = false, started = false, inView = false, frame, last;
  const label = () => { button.textContent = playing ? "Pause" : time >= scene.end ? "Play again" : "Play"; };
  const line = () => steps[step].style.setProperty("--p", still ? 1 : Math.min(1, time / scene.end));
  function load(i) {
    step = i; time = next = 0;
    steps.forEach((li, n) => { li.classList.toggle("on", n === i); li.style.setProperty("--p", 0); li.querySelector("button").setAttribute("aria-expanded", n === i); });
    scene = SCENES[steps[i].dataset.scene](system);
    stage.style.setProperty("--c", `var(--${["red", "amber", "green", "blue", "purple"][i % 5]})`);
    screen.innerHTML = scene.html + `<div class="k-cursor">${svg('<path d="M5 2v17l4.3-4 2.9 6.6 3.2-1.4-2.9-6.5h6z" fill="#0b0b0d" stroke="#fff" stroke-width="1.6" stroke-linejoin="round"/>')}</div>`;
    if (still) { beats(Infinity); line(); }
  }
  function beats(until) {
    for (; next < scene.beats.length && scene.beats[next][0] <= until; next++) { const [, act, ...rest] = scene.beats[next]; DO[act](...rest); }
  }
  function tick(now) {
    if (!playing || !inView) return;
    time += Math.min(now - last, 100) / 1000; last = now; // a hidden tab doesn't count
    beats(time); line();
    if (time >= scene.end) {
      if (auto && step < steps.length - 1) load(step + 1);
      else { playing = false; return label(); }
    }
    frame = requestAnimationFrame(tick);
  }
  function play(on = true) {
    playing = on && !still; label(); cancelAnimationFrame(frame);
    if (playing) { last = performance.now(); frame = requestAnimationFrame(tick); }
  }
  function choose(name) {
    system = name;
    lists.forEach(l => { l.hidden = l.dataset.system !== name; });
    tabs.forEach(b => b.setAttribute("aria-pressed", b.textContent === name));
    steps = [...lists.find(l => !l.hidden).querySelectorAll("li")];
    load(0);
  }

  const picker = document.createElement("div");
  picker.className = "setup-pick"; picker.setAttribute("role", "group"); picker.setAttribute("aria-label", "Your computer");
  picker.innerHTML = Object.keys(name).map(s => `<button type="button">${s}</button>`).join("");
  root.before(picker);
  const tabs = [...picker.children];
  tabs.forEach(b => b.addEventListener("click", () => { choose(b.textContent); auto = started = true; play(); }));
  lists.forEach(list => list.querySelectorAll("li").forEach((li, i) => {
    const title = li.querySelector("h4"), words = li.querySelector("div"), b = document.createElement("button");
    b.type = "button"; b.innerHTML = title.innerHTML; title.replaceChildren(b);
    b.setAttribute("aria-controls", words.id = `setup-${list.dataset.system}-${i + 1}`);
    b.addEventListener("click", () => { auto = false; started = true; load(i); play(); });
  }));
  button.addEventListener("click", () => {
    started = true;
    if (!playing && time >= scene.end) { if (auto) load(0); else load(step); }
    play(!playing);
  });
  button.hidden = still;
  root.classList.add("ready");
  choose(visitorSystem); label();
  new IntersectionObserver(([e]) => {
    inView = e.isIntersecting;
    if (inView && e.intersectionRatio >= .5 && !started) { started = true; play(); }
    else if (inView && playing) play();
  }, { threshold: [0, .5] }).observe(stage);
  // The steps have just folded up, so a link to something below them needs a second look.
  if (location.hash.length > 1) document.getElementById(location.hash.slice(1))?.scrollIntoView();
})();
