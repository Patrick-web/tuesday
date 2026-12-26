// The playable board: a small copy of Tuesday with made-up data (the same invented company
// as scripts/demo-db.py). Only the rows in sight are in the page, as in the app.
(() => {
  const STATUS = { "Working on it": "#fdab3d", "Done": "#00c875", "Stuck": "#df2f4a", "Up next": "#579bfc", "In review": "#a25ddc" };
  const PRIORITY = { High: "#df2f4a", Medium: "#ffcb00", Low: "#579bfc" };
  const COLOURS = ["#579bfc", "#a25ddc", "#fdab3d", "#00c875", "#e2445c", "#ffcb00"];
  const PEOPLE = { Ada: ["Ada Moreno", "#4faa57"], Ben: ["Ben Okafor", "#6a35ad", 1], Clara: ["Clara Lind", "#3a4fa8", 1], Dev: ["Dev Patel", "#9c3432", 1], Elin: ["Elin Berg", "#a13a86", 1], Femi: ["Femi Adeyemi", "#7ba63c"] };
  const fill = c => `--c:${c}${c === "#df2f4a" ? ";--on:#fff" : ""}`; // white on red, as the app picks it
  const ROW = 36, CHEV = '<svg class="chev" viewBox="0 0 14 14" aria-hidden="true"><path d="M5 3l4 4-4 4"/></svg>';

  let seed = 7;
  const rnd = n => (seed = (seed * 48271) % 2147483647) % n;
  const pick = list => list[rnd(list.length)];
  const day = n => { const d = new Date(); d.setDate(d.getDate() + n); return d.toLocaleDateString("en-US", { month: "short", day: "numeric" }); };
  let nextId = 0;
  const task = (name, status, who, due, pri, cost, notes, subs = []) => ({ id: ++nextId, name, status, who, due: day(due), pri, cost, notes, subs, open: false });

  const orders = { name: "Wholesale orders", groups: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"].map((m, i) => ({ name: m + " orders", colour: COLOURS[i % 6], open: true, tasks: [] })) };
  const names = Object.keys(PEOPLE), statuses = Object.keys(STATUS);
  for (let n = 0; n < 1700; n++) {
    const a = pick(names), b = pick(names), who = a !== b && rnd(3) === 0 ? [a, b] : [a], due = rnd(80) - 20;
    const subs = ["Roast", "Pack", "Deliver"].slice(0, n % 17 < 9 ? 3 : 2).map((s, i) => task(s, pick(statuses), [a], due - 3 + i));
    orders.groups[Math.floor(n * 12 / 1700)].tasks.push(task(
      `${pick(["Corner Table", "Little Owl", "Quay Street", "Northlight", "The Reading Room", "Bakehouse", "Pebble", "Mill Lane"])}: ${2 + rnd(39)} kg ${pick(["house blend", "decaf", "Huila", "Sidama", "dark roast", "filter pack"])}`,
      pick(statuses), who, due, pick(Object.keys(PRIORITY)), 60 + rnd(840), pick(["Deliver before 8", "Invoice monthly", "Ground for filter", "Whole beans", ""]), subs));
  }
  const spring = { name: "Spring menu", groups: [
    { name: "This week", colour: COLOURS[0], open: true, tasks: [
      task("Choose the two spring single origins", "Working on it", ["Ada", "Dev"], 2, "High", 640, "Down to four samples", [task("Order samples from three importers", "Done", ["Dev"], -6), task("Roast each sample twice", "Done", ["Ada"], -2), task("Taste with the shop managers", "Working on it", ["Ada"], 1), task("Confirm price and stock", "Up next", ["Dev"], 2)]),
      task("Print new bag labels", "In review", ["Clara"], 1, "High", 420, "Proof is with the printer"),
      task("Fix the cooling tray on the small roaster", "Stuck", ["Ben"], 0, "High", 275, "Waiting for a bearing"),
      task("Write tasting notes for the house blend", "Working on it", ["Ada"], 3, "Medium"),
      task("Send the new price list to cafes", "Up next", ["Femi"], 4, "Medium")] },
    { name: "Next week", colour: COLOURS[1], open: true, tasks: [
      task("Train the weekend team on the new grinder", "Up next", ["Elin"], 8, "Medium", 180, "Two sessions"),
      task("Test rhubarb syrup recipe", "Working on it", ["Elin", "Clara"], 9, "Low", 60, "", [task("Buy rhubarb", "Up next", ["Elin"], 8), task("Make three small batches", "Up next", ["Elin"], 8), task("Check how long it keeps", "Up next", ["Elin"], 8)]),
      task("Photograph the spring drinks", "Up next", ["Clara"], 10, "Medium", 350, "Morning light is best"),
      task("Order oat milk for both shops", "Up next", ["Femi"], 7, "High", 510)] },
    { name: "Finished", colour: COLOURS[3], open: true, tasks: [
      task("Agree the spring drinks list", "Done", ["Ada", "Elin"], -5, "High"),
      task("Count green coffee stock", "Done", ["Dev"], -4, "Medium", 0, "38 bags left"),
      task("Renew the food safety certificate", "Done", ["Femi"], -9, "High", 95)] }] };

  const root = document.getElementById("demo");
  const total = b => b.groups.reduce((n, g) => n + g.tasks.length, 0);
  root.innerHTML = `<div class="app" role="region" aria-label="Tuesday, a small working copy">
    <div class="side"><div class="lights" aria-hidden="true"><i></i><i></i><i></i></div><p>Roastery</p><div class="boards"></div></div>
    <div class="work">
      <div class="bar"><strong></strong>
        <button type="button" class="find" aria-label="Search commands"><span>Search boards and commands</span>⌘K</button>
        <div class="views" role="group" aria-label="View">
          <button type="button" data-view="table" aria-label="Table"><svg viewBox="0 0 18 18"><path d="M2 4h14M2 7.5h14M2 11h14M2 14.5h14"/></svg></button>
          <button type="button" data-view="outline" aria-label="Outline"><svg viewBox="0 0 18 18"><path d="M2 4h12M5 7.5h11M5 11h11M8 14.5h8"/></svg></button>
          <button type="button" data-view="columns" aria-label="Columns"><svg viewBox="0 0 18 18"><path d="M2.5 3.5h3v11h-3zM7.5 3.5h3v11h-3zM12.5 3.5h3v11h-3z"/></svg></button>
        </div>
      </div>
      <div class="body"></div>
      <button type="button" class="float hint">Scroll all 1,700 tasks</button>
    </div></div>`;
  const app = root.firstElementChild, body = app.querySelector(".body"), work = app.querySelector(".work");
  let board = orders, view = "table", rows = [], sel = orders.groups[0].tasks[0].id, justSet = new Set(), scroller, tall;
  let first = true;
  const ticked = new Set();

  const esc = s => String(s).replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`);
  const faces = who => (who || []).map(w => `<span class="who${PEOPLE[w][2] ? " light" : ""}" style="--c:${PEOPLE[w][1]}" title="${PEOPLE[w][0]}">${w[0]}</span>`).join("");
  const statusCell = (t, extra = "") => `<button type="button" tabindex="-1" class="fill${justSet.has(t.id) ? " set" : ""}" data-status="${t.id}" style="${fill(STATUS[t.status])}" aria-label="Status: ${t.status}. Change" ${extra}>${t.status}</button>`;
  const find = id => { for (const g of board.groups) for (const t of g.tasks) { if (t.id === id) return { g, t }; const s = t.subs.find(s => s.id === id); if (s) return { g, t: s, parent: t }; } };

  function flatten() {
    rows = [];
    if (view === "outline") rows.push({ kind: "head" });
    for (const g of board.groups) {
      rows.push({ kind: "group", g });
      if (!g.open) continue;
      if (view === "table") rows.push({ kind: "head", g });
      for (const t of g.tasks) {
        rows.push({ kind: "task", g, t });
        if (t.open) for (const s of t.subs) rows.push({ kind: "sub", g, t: s });
      }
    }
  }
  function rowHtml(r, i, n) {
    const at = `style="top:${i * ROW}px;--g:${r.g ? r.g.colour : "transparent"};--n:${n}"`;
    if (r.kind === "group") return `<div class="row group" ${at}><button type="button" tabindex="-1" data-group="${board.groups.indexOf(r.g)}" aria-expanded="${r.g.open}">${CHEV}<span>${r.g.name}</span></button><small>${r.g.tasks.length} tasks</small></div>`;
    if (r.kind === "head") return `<div class="row head-row" ${at}><div>${view === "table" ? "Task" : "Name"}</div><div>Status</div><div>Owner</div><div>Due</div><div>Priority</div><div>Budget</div><div>Notes</div></div>`;
    const t = r.t, sub = r.kind === "sub";
    return `<div class="row ${r.kind}${t.id === sel ? " on" : ""}" data-row="${t.id}" ${at}><div><button type="button" tabindex="-1" class="tick" role="checkbox" aria-checked="${ticked.has(t.id)}" aria-label="Tick ${esc(t.name)}" data-tick="${t.id}"></button><span class="name">${esc(t.name)}</span>${t.subs.length ? `<button type="button" tabindex="-1" class="count" data-open="${t.id}" aria-expanded="${t.open}" aria-label="${t.subs.length} subtasks">${t.subs.length}</button>` : ""}</div>${statusCell(t)}<div>${faces(t.who)}</div><div>${t.due}</div>${sub ? "<div></div><div></div><div></div>" : `<div class="fill" style="${fill(PRIORITY[t.pri])}">${t.pri}</div><div class="left">${t.cost ? "$" + t.cost : ""}</div><div class="left">${esc(t.notes || "")}</div>`}</div>`;
  }
  function paint() {
    if (view === "columns") return;
    const from = Math.max(0, Math.floor(scroller.scrollTop / ROW) - 4), to = Math.min(rows.length, from + Math.ceil(scroller.clientHeight / ROW) + 9);
    let html = "";
    for (let i = from; i < to; i++) html += rowHtml(rows[i], i, i - from);
    tall.innerHTML = html;
  }
  function draw() {
    const keep = scroller && scroller.isConnected ? scroller.scrollTop : 0;
    const hadFocus = body.contains(document.activeElement);
    app.querySelector(".bar strong").textContent = board.name;
    app.querySelectorAll("[data-view]").forEach(b => b.setAttribute("aria-pressed", b.dataset.view === view));
    app.querySelector(".boards").innerHTML = [orders, spring].map((b, i) => `<button type="button" data-board="${i}" aria-current="${b === board}">${b.name}<span>${total(b).toLocaleString("en-US")}</span></button>`).join("");
    if (view === "columns") columns(keep);
    else {
      flatten();
      if (!body.querySelector(".scroll")) {
        body.innerHTML = `<div class="scroll" tabindex="0" role="group" aria-label="Tasks. J and K move, X ticks, E sets a status, O opens subtasks"><div class="tall"></div></div>`;
        scroller = body.firstElementChild; tall = scroller.firstElementChild;
        scroller.addEventListener("scroll", paint, { passive: true });
      }
      scroller.classList.toggle("outline", view === "outline");
      tall.style.height = rows.length * ROW + 60 + "px";
      scroller.scrollTop = keep;
      if (first) { first = false; tall.classList.add("intro-run"); setTimeout(() => tall.classList.remove("intro-run"), 1600); }
      paint();
      if (hadFocus) scroller.focus({ preventScroll: true });
    }
    justSet.clear();
    bulk();
  }
  function columns() {
    const at = find(sel) || { g: board.groups[0], t: board.groups[0].tasks[0] };
    const { g, t } = at, top = at.parent || t, old = body.querySelector(".tasks"), y = old ? old.scrollTop : 0;
    const had = body.contains(document.activeElement);
    const item = (x, on) => `<button type="button" data-pick="${x.id}" aria-pressed="${on}" style="--c:${STATUS[x.status]}"><span>${esc(x.name)}</span>${x.subs.length ? `<small>${x.subs.length}</small>` : ""}</button>`;
    body.innerHTML = `<div class="cols"><div class="groups">${board.groups.map((x, i) => `<button type="button" data-into="${i}" aria-pressed="${x === g}" style="--c:${x.colour}"><span>${x.name}</span><small>${x.tasks.length}</small></button>`).join("")}</div>
      <div class="tasks">${g.tasks.map(x => item(x, x === top)).join("")}</div><div class="subs">${top.subs.map(x => item(x, x === t)).join("")}</div>
      <section class="card"><h3>${esc(t.name)}</h3><dl><dt>Status</dt><dd>${statusCell(t).replace('tabindex="-1"', "")}</dd><dt>Owner</dt><dd>${t.who.map(w => PEOPLE[w][0]).join(", ")}</dd><dt>Due</dt><dd>${t.due}</dd>${t.pri ? `<dt>Priority</dt><dd>${t.pri}</dd>` : ""}${t.cost ? `<dt>Budget</dt><dd>$${t.cost}</dd>` : ""}${t.notes ? `<dt>Notes</dt><dd>${esc(t.notes)}</dd>` : ""}</dl></section></div>`;
    const list = body.querySelector(".tasks"); list.scrollTop = y;
    const cur = body.querySelector(`[data-pick="${t.id}"]`);
    if (cur) {
      const box = cur.parentElement;
      if (cur.offsetTop < box.scrollTop || cur.offsetTop + 40 > box.scrollTop + box.clientHeight) box.scrollTop = cur.offsetTop - box.clientHeight / 3;
      if (had) cur.focus({ preventScroll: true });
    }
  }
  function bulk() {
    let bar = work.querySelector(".bulk");
    const n = [...ticked].filter(find).length;
    if (!n || view === "columns") return bar && bar.remove();
    if (!bar) { bar = document.createElement("div"); bar.className = "float bulk"; work.append(bar); }
    bar.innerHTML = `<span role="status">${n} ticked</span><button type="button" data-bulk="status">Set status</button><button type="button" data-bulk="archive">Archive</button><button type="button" data-bulk="clear">Clear</button>`;
    app.classList.add("live");
  }

  // Setting a status also colours the top of the page.
  function setStatus(id, status) {
    const ids = ticked.has(id) ? [...ticked] : [id];
    for (const x of ids) { const hit = find(x); if (hit) { hit.t.status = status; justSet.add(x); } }
    document.getElementById("hero").style.setProperty("--status", status === "Stuck" ? "var(--red)" : STATUS[status]);
    draw();
  }
  function menu(anchor, id) {
    closeMenu();
    const a = anchor.getBoundingClientRect(), w = app.getBoundingClientRect(), m = document.createElement("div");
    m.className = "menu"; m.setAttribute("role", "menu"); m.setAttribute("aria-label", "Status");
    m.innerHTML = Object.entries(STATUS).map(([s, c]) => `<button type="button" role="menuitem" style="${fill(c)}">${s}</button>`).join("");
    app.append(m);
    m.style.left = Math.min(Math.max(8, a.left - w.left + a.width / 2 - 88), w.width - 184) + "px";
    const below = a.bottom - w.top + 6;
    m.style.top = (below + m.offsetHeight > w.height - 6 ? Math.max(6, a.top - w.top - m.offsetHeight - 6) : below) + "px";
    m.addEventListener("click", e => { const b = e.target.closest("button"); if (b) { closeMenu(); setStatus(id, b.textContent); refocus(); } });
    m.addEventListener("keydown", e => {
      const all = [...m.children], i = all.indexOf(document.activeElement);
      if (e.key === "ArrowDown" || e.key === "j") all[(i + 1) % 5].focus();
      else if (e.key === "ArrowUp" || e.key === "k") all[(i + 4) % 5].focus();
      else if (e.key === "Escape" || e.key === "Tab") { closeMenu(); refocus(); }
      else return;
      e.preventDefault(); e.stopPropagation();
    });
    m.firstElementChild.focus({ preventScroll: true });
  }
  const closeMenu = () => { const m = app.querySelector(".menu"); if (m) m.remove(); };
  const refocus = () => { const el = view === "columns" ? body.querySelector(".card button") : scroller; if (el) el.focus({ preventScroll: true }); };

  function reveal(id) {
    const i = rows.findIndex(r => r.t && r.t.id === id);
    if (i < 0) return;
    const y = i * ROW, h = scroller.clientHeight;
    if (y < scroller.scrollTop + ROW) scroller.scrollTop = y - ROW;
    else if (y + ROW * 2 > scroller.scrollTop + h) scroller.scrollTop = y + ROW * 2 - h;
  }
  function move(by) {
    if (view === "columns") {
      const { g, t, parent } = find(sel), list = parent ? parent.subs : g.tasks;
      sel = list[Math.max(0, Math.min(list.length - 1, list.indexOf(t) + by))].id;
      return draw();
    }
    const list = rows.filter(r => r.t);
    if (!list.length) return;
    const i = list.findIndex(r => r.t.id === sel);
    sel = list[Math.max(0, Math.min(list.length - 1, i + by))].t.id;
    reveal(sel); paint();
  }
  const toggle = (set, x) => set.has(x) ? set.delete(x) : set.add(x);

  const setView = v => { view = v; if (v === "columns") { ticked.clear(); if (!find(sel)) sel = board.groups[0].tasks[0].id; } body.innerHTML = ""; draw(); if (v !== "columns") reveal(sel), paint(); };
  const setBoard = b => { board = b; ticked.clear(); sel = b.groups[0].tasks[0].id; body.innerHTML = ""; draw(); };
  const setTheme = id => {
    document.documentElement.dataset.theme = id;
    document.querySelectorAll("[data-theme-id]").forEach(b => b.setAttribute("aria-pressed", b.dataset.themeId === id));
  };
  const COMMANDS = [
    ["Table view", "⌘1", () => setView("table")], ["Outline view", "⌘2", () => setView("outline")], ["Columns view", "⌘3", () => setView("columns")],
    ["Fold or open every group", "⇧X", () => foldAll()],
    ["Go to the last task", "", () => { if (view === "columns") setView("table"); const g = board.groups[board.groups.length - 1]; g.open = true; sel = g.tasks[g.tasks.length - 1].id; app.classList.add("live"); draw(); reveal(sel); paint(); }],
    ["Wholesale orders", "Board", () => setBoard(orders)], ["Spring menu", "Board", () => setBoard(spring)],
    ["Paper", "Theme", () => setTheme("paper")], ["Graphite", "Theme", () => setTheme("graphite")], ["Monday Night", "Theme", () => setTheme("monday-night")], ["Black", "Theme", () => setTheme("black")]];
  const foldAll = () => { const open = !board.groups.some(g => g.open); board.groups.forEach(g => g.open = open); draw(); };
  function palette() {
    closeMenu();
    if (app.querySelector(".veil")) return;
    const veil = document.createElement("div");
    veil.className = "veil";
    veil.innerHTML = `<div class="pal" role="dialog" aria-label="Commands"><input type="text" placeholder="Type a command or board" aria-label="Type a command or board" role="combobox" aria-expanded="true" aria-controls="pal-list" autocomplete="off" spellcheck="false"><ul id="pal-list" role="listbox"></ul></div>`;
    app.append(veil);
    const input = veil.querySelector("input"), ul = veil.querySelector("ul");
    let hits = [], at = 0;
    const show = () => {
      hits = COMMANDS.filter(c => (c[0] + " " + c[1]).toLowerCase().includes(input.value.trim().toLowerCase()));
      at = Math.max(0, Math.min(at, hits.length - 1));
      ul.innerHTML = hits.map((c, i) => `<li role="option" id="pal-${i}" aria-selected="${i === at}">${c[0]}<span>${c[1]}</span></li>`).join("") || "<li><span>Nothing found. Try “view” or “theme”.</span></li>";
      input.setAttribute("aria-activedescendant", "pal-" + at);
      const li = ul.children[at]; // scrollIntoView would move the page too
      if (li.offsetTop + li.offsetHeight > ul.offsetTop + ul.scrollTop + ul.clientHeight) ul.scrollTop = li.offsetTop + li.offsetHeight - ul.offsetTop - ul.clientHeight + 8;
      else if (li.offsetTop - ul.offsetTop < ul.scrollTop) ul.scrollTop = li.offsetTop - ul.offsetTop;
    };
    const close = () => { veil.remove(); refocus(); };
    const run = c => { close(); if (c) c[2](); };
    input.addEventListener("input", () => { at = 0; show(); });
    veil.addEventListener("keydown", e => {
      if (e.key === "ArrowDown") at = Math.min(at + 1, hits.length - 1);
      else if (e.key === "ArrowUp") at = Math.max(at - 1, 0);
      else if (e.key === "Enter") { e.preventDefault(); e.stopPropagation(); return run(hits[at]); }
      else if (e.key === "Escape" || e.key === "Tab") { e.preventDefault(); e.stopPropagation(); return close(); }
      else return e.stopPropagation();
      e.preventDefault(); e.stopPropagation(); show();
    });
    veil.addEventListener("click", e => { if (e.target === veil) return close(); const li = e.target.closest("[role=option]"); if (li) run(hits[[...ul.children].indexOf(li)]); });
    show(); input.focus({ preventScroll: true });
  }

  app.addEventListener("click", e => {
    const el = e.target.closest("button, .row");
    if (!el || el.closest(".menu, .veil")) return;
    const d = el.dataset;
    if (d.board) setBoard([orders, spring][d.board]);
    else if (d.view) setView(d.view);
    else if (el.matches(".find")) palette();
    else if (d.group) { const g = board.groups[d.group]; g.open = !g.open; draw(); }
    else if (d.status) { if (view !== "columns") sel = +d.status; menu(el, +d.status); }
    else if (d.tick) { toggle(ticked, +d.tick); sel = +d.tick; draw(); }
    else if (d.open) { const { t } = find(+d.open); t.open = !t.open; draw(); }
    else if (d.into) { sel = board.groups[d.into].tasks[0]?.id ?? sel; draw(); }
    else if (d.pick) { sel = +d.pick; draw(); }
    else if (d.bulk === "status") menu(el, [...ticked].find(find));
    else if (d.bulk === "clear") { ticked.clear(); draw(); refocus(); }
    else if (d.bulk === "archive") { for (const g of board.groups) { g.tasks = g.tasks.filter(t => !ticked.has(t.id)); g.tasks.forEach(t => t.subs = t.subs.filter(s => !ticked.has(s.id))); } ticked.clear(); draw(); refocus(); }
    else if (d.row) { sel = +d.row; const { t } = find(sel); if (t.subs.length) t.open = !t.open; draw(); }
  });
  app.addEventListener("keydown", e => {
    if (e.metaKey || e.ctrlKey || e.altKey || !body.contains(document.activeElement)) return;
    const k = e.key;
    if (k === "j" || k === "ArrowDown") move(1);
    else if (k === "k" || k === "ArrowUp") move(-1);
    else if (view === "columns") return;
    else if (k === "x") { if (find(sel)) toggle(ticked, sel); draw(); }
    else if (k === "X") foldAll();
    else if (k === "o") { const hit = find(sel); if (hit && hit.t.subs.length) { hit.t.open = !hit.t.open; draw(); } }
    else if (k === "e" || k === "Enter") { reveal(sel); paint(); const cell = body.querySelector(`[data-status="${sel}"]`); if (cell) menu(cell, sel); }
    else if (k === "Escape" && ticked.size) { ticked.clear(); draw(); }
    else return;
    e.preventDefault();
  });

  // The board only takes over scrolling once it has been clicked or tabbed into, so it
  // never catches someone on their way down the page.
  const live = on => app.classList.toggle("live", on);
  app.addEventListener("focusin", () => live(true));
  addEventListener("pointerdown", e => { const inside = app.contains(e.target); live(inside); if (!e.target.closest(".menu")) closeMenu(); });
  addEventListener("keydown", e => {
    if (!(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== "k") return;
    const r = app.getBoundingClientRect();
    if (r.bottom < 120 || r.top > innerHeight - 120) return;
    e.preventDefault(); palette();
  });
  addEventListener("resize", () => paint());
  document.querySelectorAll("[data-theme-id]").forEach(b => {
    b.setAttribute("aria-pressed", "false");
    b.addEventListener("click", () => setTheme(b.dataset.themeId));
  });
  document.getElementById("under").hidden = false;
  draw();
})();
