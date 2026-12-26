// The playable board: a copy of Tuesday's window for the page. Sizes, icons, colours and
// words are the app's own (crates/app/src/board.rs, root.rs, status_bar.rs, palette.rs,
// task.rs), and so is the made-up company (scripts/demo-db.py). When the app's look
// changes, change it here and in board.css too. Only the rows in sight are in the page.
(() => {
  const root = document.getElementById("demo"), hero = document.getElementById("hero");

  // ---- Icons (Lucide, as in the app) ----
  const ICONS = {
    search: '<path d="m21 21-4.34-4.34"/><circle cx="11" cy="11" r="8"/>',
    hide: '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/><path d="m16 15-3-3 3-3"/>',
    show: '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/><path d="m14 9 3 3-3 3"/>',
    folder: '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
    folderOpen: '<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>',
    board: '<rect width="7" height="9" x="3" y="3" rx="1"/><rect width="7" height="5" x="14" y="3" rx="1"/><rect width="7" height="9" x="14" y="12" rx="1"/><rect width="7" height="5" x="3" y="16" rx="1"/>',
    right: '<path d="m9 18 6-6-6-6"/>', down: '<path d="m6 9 6 6 6-6"/>',
    open: '<path d="M8 3H5a2 2 0 0 0-2 2v3"/><path d="M21 8V5a2 2 0 0 0-2-2h-3"/><path d="M3 16v3a2 2 0 0 0 2 2h3"/><path d="M16 21h3a2 2 0 0 0 2-2v-3"/>',
    close: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>', copy: '<rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>', check: '<path d="M20 6 9 17l-5-5"/>', minus: '<path d="M5 12h14"/>',
    move: '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
    archive: '<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>',
    pencil: '<path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/>',
    grip: '<circle cx="9" cy="12" r="1"/><circle cx="9" cy="5" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="19" r="1"/>',
    fold: '<path d="m7 20 5-5 5 5"/><path d="m7 4 5 5 5-5"/>', unfold: '<path d="m7 15 5 5 5-5"/><path d="m7 9 5-5 5 5"/>',
    pin: '<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/>',
    unpin: '<path d="M12 17v5"/><path d="M15 9.34V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H7.89"/><path d="m2 2 20 20"/><path d="M9 9v1.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h11"/>',
    synced: '<path d="m17 15-5.5 5.5L9 18"/><path d="M5.516 16.07A7 7 0 1 1 15.71 8h1.79a4.5 4.5 0 0 1 3.501 7.327"/>',
    sending: '<path d="M12 13v8"/><path d="M4 14.899A7 7 0 1 1 15.71 8h1.79a4.5 4.5 0 0 1 2.5 8.242"/><path d="m8 17 4-4 4 4"/>',
  };
  const icon = (name, size = 14) => `<svg class="i" width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`;
  const GLYPHS = { // the view buttons' pictures (board/switcher.rs)
    table: '<rect width="14" height="2" rx="1"/><rect y="3.33" width="14" height="2" rx="1" opacity=".6"/><rect y="6.67" width="14" height="2" rx="1" opacity=".6"/><rect y="10" width="14" height="2" rx="1" opacity=".6"/>',
    outline: '<rect width="12" height="2" rx="1"/><rect x="3" y="3.33" width="11" height="2" rx="1" opacity=".7"/><rect x="6" y="6.67" width="8" height="2" rx="1" opacity=".7"/><rect x="3" y="10" width="11" height="2" rx="1" opacity=".7"/>',
    columns: '<g fill="none" stroke="currentColor"><rect x=".5" y=".5" width="2.7" height="11" rx="1"/><rect x="5.6" y=".5" width="2.7" height="11" rx="1"/><rect x="10.8" y=".5" width="2.7" height="11" rx="1" fill="currentColor" fill-opacity=".35"/></g>',
  };

  // ---- Colours ----
  const ORANGE = "#fdab3d", GREEN = "#00c875", RED = "#df2f4a", BLUE = "#579bfc", PURPLE = "#a25ddc", YELLOW = "#ffcb00";
  const STATUS = { "Working on it": ORANGE, "Done": GREEN, "Stuck": RED, "Up next": BLUE, "In review": PURPLE };
  const PRIORITY = { High: RED, Medium: YELLOW, Low: BLUE };
  const light = c => { const [r, g, b] = c.map(v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b; };
  const inkOn = c => 1.05 / (light(c) + .05) >= (light(c) + .05) / (light([27, 27, 31]) + .05) ? "#fff" : "#1b1b1f";
  const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16));
  const fill = c => c ? `background:${c};color:${inkOn(rgb(c))}` : "background:var(--empty)";
  // A person's colour comes from their name, as in the app (theme::avatar_color).
  const face = name => {
    let h = 2166136261;
    for (const b of new TextEncoder().encode(name)) h = Math.imul(h ^ b, 16777619) >>> 0;
    const hue = h % 8 * 45, a = .55 * .42, f = n => { const k = (n + hue / 30) % 12; return Math.round(255 * (.42 - a * Math.max(-1, Math.min(k - 3, 9 - k, 1)))); };
    const c = [f(0), f(8), f(4)];
    return `background:rgb(${c});color:${inkOn(c)}`;
  };

  // ---- Data ----
  let seed = 7, nextId = 0;
  const rnd = n => (seed = (seed * 48271) % 2147483647) % n, pick = list => list[rnd(list.length)];
  const NOW = new Date(), day = n => new Date(NOW.getFullYear(), NOW.getMonth(), NOW.getDate() + n);
  const showDay = d => d ? d.toLocaleDateString("en-US", { month: "short", day: "numeric", ...(d.getFullYear() !== NOW.getFullYear() && { year: "numeric" }) }) : "";
  const ADA = "Ada Moreno", BEN = "Ben Okafor", CLARA = "Clara Lind", DEV = "Dev Patel", ELIN = "Elin Berg", FEMI = "Femi Adeyemi", PEOPLE = [ADA, BEN, CLARA, DEV, ELIN, FEMI];
  const task = (name, status, who, due, pri = null, cost = null, notes = "", subs = null, comments = []) =>
    ({ id: ++nextId, name, status, who, due: due == null ? null : day(due), pri, cost, notes, subs: subs || [], comments, open: false });
  const group = (name, colour, tasks = []) => ({ name, colour, tasks, open: true });
  const statuses = Object.keys(STATUS), priorities = Object.keys(PRIORITY);
  const small = names => [group("To do", BLUE, names.map(n => task(n, pick(statuses), [pick(PEOPLE)], 1 + rnd(20), pick(priorities)))), group("Finished", GREEN)];

  const spring = [
    group("This week", BLUE, [
      task("Choose the two spring single origins", "Working on it", [ADA, DEV], 2, "High", 640, "Down to four samples",
        [task("Order samples from three importers", "Done", [DEV], -6), task("Roast each sample twice", "Done", [ADA], -2), task("Taste with the shop managers", "Working on it", [ADA], 1), task("Confirm price and stock", "Up next", [DEV], 2)],
        [[DEV, "The importer can hold 20 bags of the Huila for us until Friday.", -1], [CLARA, "Both shops can join the tasting. We'll bring the filter gear.", -2]]),
      task("Print new bag labels", "In review", [CLARA], 1, "High", 420, "Proof is with the printer"),
      task("Fix the cooling tray on the small roaster", "Stuck", [BEN], 0, "High", 275, "Waiting for a bearing"),
      task("Write tasting notes for the house blend", "Working on it", [ADA], 3, "Medium"),
      task("Send the new price list to cafes", "Up next", [FEMI], 4, "Medium")]),
    group("Next week", PURPLE, [
      task("Train the weekend team on the new grinder", "Up next", [ELIN], 8, "Medium", 180, "Two sessions"),
      task("Test rhubarb syrup recipe", "Working on it", [ELIN, CLARA], 9, "Low", 60, "", ["Buy rhubarb", "Make three small batches", "Check how long it keeps"].map(n => task(n, "Up next", [ELIN], 8))),
      task("Photograph the spring drinks", "Up next", [CLARA], 10, "Medium", 350, "Morning light is best"),
      task("Order oat milk for both shops", "Up next", [FEMI], 7, "High", 510),
      task("Update allergen cards", null, [ELIN], 11, "High")]),
    group("Later", ORANGE, [
      task("Compare compostable cup suppliers", null, [BEN], 24, "Low", null, "Ask for samples first"),
      task("Plan a public tasting evening", null, [ADA, FEMI], 30, "Medium", 800),
      task("Service the big roaster", null, [BEN], 35, "Medium", 1200, "Book before the busy weeks")]),
    group("Finished", GREEN, [
      task("Agree the spring drinks list", "Done", [ADA, ELIN], -5, "High"),
      task("Count green coffee stock", "Done", [DEV], -4, "Medium", null, "38 bags left"),
      task("Renew the food safety certificate", "Done", [FEMI], -9, "High", 95)])];
  const months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
  const orders = months.map((m, i) => group(m + " orders", [ORANGE, GREEN, RED, BLUE, PURPLE, YELLOW][(i + 3) % 6]));
  for (let n = 0; n < 1700; n++) {
    const a = pick(PEOPLE), b = pick(PEOPLE), due = rnd(80) - 28;
    orders[Math.floor(n * 12 / 1700)].tasks.push(task(
      `${pick(["Corner Table", "Little Owl", "Quay Street", "Northlight", "The Reading Room", "Bakehouse", "Pebble", "Mill Lane"])}: ${2 + rnd(39)} kg ${pick(["house blend", "decaf", "Huila", "Sidama", "dark roast", "filter pack"])}`,
      pick(statuses), a !== b && rnd(3) === 0 ? [a, b] : [a], due, pick(priorities), 60 + rnd(840), pick(["Deliver before 8", "Invoice monthly", "Ground for filter", "Whole beans", ""]),
      ["Roast", "Pack", "Deliver"].slice(0, n % 17 < 9 ? 3 : 2).map((s, i) => task(s, pick(statuses), [a], due - 3 + i))));
  }
  const BOARDS = [
    ["Roastery", "Equipment", small(["Replace the scale battery", "Clean the chaff collector", "Order grinder burrs"])],
    ["Roastery", "Spring menu", spring], ["Roastery", "Wholesale orders", orders],
    ["Shops", "Mill Lane shop", small(["Hire a weekend barista", "Move the pastry case", "Check the fire alarm"])],
    ["Shops", "Quay Street shop", small(["Repaint the front door", "Fix the wobbly table", "New opening hours sign"])],
    ["Shops", "Rota", small(["Plan the bank holiday rota", "Swap Elin's Friday shift"])],
    ["Website", "Newsletter", small(["Write the next issue", "Tidy the subscriber list"])],
    ["Website", "Online shop", small(["Add spring coffees", "Shorten the checkout page", "Update delivery prices"])],
  ].map(([space, name, groups], id) => ({ id, space, name, groups }));

  const COLS = [["status", "Status", 140], ["who", "Owner", 140], ["due", "Due", 120], ["pri", "Priority", 140], ["cost", "Budget", 120], ["notes", "Notes", 200]];
  const VIEWS = ["table", "outline", "columns"], ROW = 36;

  // ---- State ----
  let board = BOARDS[2], view = "table", rows = [], sel = null, pane = 1, sheet = null, tab = 0, col = 0;
  let sidebar = innerWidth > 900, sideBefore = null, sideText = "", adding = null, renaming = null, scrollX = 0;
  let filter = { text: "", person: null, status: undefined }, searching = false, calls = 958, sync = null, first = true;
  const opened = new Set(["Roastery"]), pinned = [], ticked = new Set();

  const esc = s => String(s).replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`), num = n => n.toLocaleString("en-US");
  const has = (text, words) => { text = text.toLowerCase(); return words.toLowerCase().split(/\s+/).every(w => text.includes(w)); };
  const find = (id, b = board) => { for (const g of b.groups) for (const t of g.tasks) { if (t.id === id) return { g, t }; const s = t.subs.find(s => s.id === id); if (s) return { g, t: s, parent: t }; } };
  const filtering = () => filter.text || filter.person || filter.status !== undefined;
  const subHits = t => filter.text ? t.subs.filter(s => has(s.name, filter.text)) : [];
  const matches = t => (!filter.text || has(t.name, filter.text) || subHits(t).length) && (!filter.person || t.who.includes(filter.person)) && (filter.status === undefined || t.status === filter.status);
  const shownTasks = g => filtering() ? g.tasks.filter(matches) : g.tasks;

  // ---- The window ----
  root.innerHTML = `<div class="app" role="region" aria-label="Tuesday, a small working copy"><div class="top"><div class="side"></div><div class="main">
    <div class="titlebar"></div><div class="boardbar"></div><div class="body"></div><button type="button" class="hint">Scroll all 1,700 tasks</button></div></div><div class="foot"></div></div>`;
  const app = root.firstElementChild, $ = s => app.querySelector(s), side = $(".side"), main = $(".main"), body = $(".body"), foot = $(".foot");
  let scroller, tall;
  const btn = (cls, act, label, html, extra = "") => `<button type="button" class="${cls}" data-act="${act}" ${label ? `aria-label="${esc(label)}" title="${esc(label)}"` : ""} ${extra}>${html}</button>`;
  const lights = '<div class="lights" aria-hidden="true"><i></i><i></i><i></i></div>';

  function drawSide() {
    app.classList.toggle("no-side", !sidebar);
    const shown = BOARDS.filter(b => !sideText || has(b.name, sideText));
    const item = (b, kind) => `<div class="s-item${b === board ? " on" : ""}">${btn("s-name", "board", "", icon("board") + `<span>${b.name}</span>`, `data-id="${b.id}"${b === board ? ' aria-current="true"' : ""}`)}${b === board || kind === "pinned" ? btn("s-pin", "pin", pinned.includes(b.id) ? "Unpin" : "Pin to the top", icon(pinned.includes(b.id) ? "unpin" : "pin", 12), `data-id="${b.id}"`) : ""}</div>`;
    const pins = pinned.map(id => BOARDS[id]).filter(b => shown.includes(b));
    const folders = ["Roastery", "Shops", "Website"].map(space => {
      const list = shown.filter(b => b.space === space), open = sideText || opened.has(space);
      return !list.length ? "" : `<div class="s-folder">${btn("s-space", "space", "", `${icon(open ? "folderOpen" : "folder")}<span>${space}</span><small>${list.length}</small>${icon(open ? "down" : "right", 12)}`, `data-id="${space}" aria-expanded="${!!open}"`)}${open ? `<div class="s-list">${list.map(b => item(b)).join("")}</div>` : ""}</div>`;
    }).join("");
    if (!side.firstChild) side.innerHTML = `<div class="s-top">${lights}${btn("tool", "sidebar", "Hide sidebar  ⌘\\", icon("hide", 16))}</div><label class="box s-filter">${icon("search")}<input type="text" placeholder="Filter boards" aria-label="Filter boards" spellcheck="false" autocomplete="off"></label><div class="s-body"></div>`;
    $(".s-body").innerHTML = (pins.length ? `<p>Pinned</p>${pins.map(b => item(b, "pinned")).join("")}` : "") + (folders ? `<p>Workspaces</p>${folders}` : '<p class="none">No boards match</p>');
    $(".titlebar").innerHTML = (sidebar ? "" : lights + btn("tool", "sidebar", "Show sidebar  ⌘\\", icon("show", 16))) +
      btn("box command", "palette", "", `${icon("search")}<span>Search boards and commands</span><kbd>⌘K</kbd>`, 'aria-label="Search boards and commands"');
  }
  function drawBar() {
    const chip = (k, label) => btn("chip", "chip", "Remove this filter", esc(label) + " ×", `data-id="${k}"`);
    const anyOpen = board.groups.some(g => g.open);
    const bar = $(".boardbar"), typing = bar.contains(document.activeElement) && document.activeElement.matches("input");
    if (typing) return; // the search box keeps its place while you type
    bar.innerHTML = `<h3>${board.name}</h3><div class="chips">${searching ? `<label class="box find">${icon("search")}<input type="text" placeholder="Search this board" aria-label="Search this board" value="${esc(filter.text)}" spellcheck="false" autocomplete="off"></label>` : filter.text ? chip("text", `“${filter.text}”`) : ""}${filter.person ? chip("person", filter.person) : ""}${filter.status !== undefined ? chip("status", filter.status) : ""}</div><div class="controls">${view === "columns" ? "" : `<div class="frame">${btn("", "fold", (anyOpen ? "Fold" : "Unfold") + " all groups  ⇧X", icon(anyOpen ? "fold" : "unfold"))}</div>`}<div class="frame" role="group" aria-label="View">${VIEWS.map((v, i) => btn("", "view", `${v[0].toUpperCase() + v.slice(1)} view  ⌘${i + 1}`, `<svg width="14" height="12" viewBox="0 0 14 12" fill="currentColor" aria-hidden="true">${GLYPHS[v]}</svg>`, `data-id="${v}" aria-pressed="${v === view}"`)).join("")}</div></div>`;
  }
  const clock = () => new Date().toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  let syncedAt = clock();
  function drawFoot() {
    const all = board.groups.reduce((n, g) => n + g.tasks.length, 0), subs = board.groups.reduce((n, g) => n + g.tasks.reduce((m, t) => m + t.subs.length, 0), 0);
    const left = sync ? icon("sending", 12) + sync : icon("synced", 12) + "Up to date · " + syncedAt;
    const sum = filtering() ? `${num(board.groups.reduce((n, g) => n + shownTasks(g).length, 0))} of ${num(all)} tasks match` : `${num(all)} tasks · ${num(subs)} subtasks · ${board.groups.length} groups`;
    foot.innerHTML = `<span>${left}</span><span class="sum">${sum}</span><span class="budget">${calls} / 1,000<i><b style="width:${calls / 10}%"></b></i></span>`;
  }
  // Edits wait, go out together, and the bar says so. Nothing leaves the page.
  let waiting = 0, timer;
  function changed(n = 1) {
    waiting += n; sync = `${waiting} change${waiting > 1 ? "s" : ""} waiting`; drawFoot();
    clearTimeout(timer);
    timer = setTimeout(() => { waiting = 0; sync = null; calls = Math.max(0, calls - 1); syncedAt = clock(); drawFoot(); }, 1100);
  }

  // ---- Rows (Table and Outline) ----
  function flatten() {
    rows = [];
    for (const g of board.groups) {
      const tasks = shownTasks(g), open = g.open || filtering();
      if (filtering() && !tasks.length) continue;
      rows.push({ kind: "group", g, n: tasks.length, open });
      if (!open) continue;
      if (view === "table") rows.push({ kind: "head", g });
      tasks.forEach((t, i) => {
        const hits = subHits(t), kids = t.open ? t.subs : has(t.name, filter.text || "") && filter.text ? [] : hits, last = i === tasks.length - 1;
        rows.push({ kind: "task", g, t, last, open: kids.length > 0 });
        if (kids.length) rows.push({ kind: "subhead", g, t, last: false, up: last });
        kids.forEach((s, j) => rows.push({ kind: "sub", g, t: s, last: j === kids.length - 1, up: last }));
      });
      if (!filtering()) rows.push({ kind: "add", g });
    }
  }
  const box = (ids, act, id, label) => { const n = ids.filter(i => ticked.has(i)).length, on = n && n === ids.length; return `<button type="button" tabindex="-1" class="tick" role="checkbox" aria-checked="${on ? true : n ? "mixed" : false}" aria-label="${esc(label)}" data-act="${act}" data-id="${id}">${on ? icon("check", 11) : n ? icon("minus", 11) : ""}</button>`; };
  const faces = who => who.map(w => `<span class="who" style="${face(w)}" title="${w}">${w[0]}</span>`).join("");
  const titles = sub => `<div class="cells"><div>${COLS.slice(0, sub ? 3 : 6).map(([, t, w]) => `<div class="cell mid" style="width:${w}px">${t}</div>`).join("")}</div></div>`;
  const guides = (depth, last, up) => Array.from({ length: depth }, (_, l) => l === depth - 1 ? `<i class="guide own${last ? " last" : ""}"></i>` : `<i class="guide${up ? " none" : ""}"></i>`).join("");
  function cells(t, sub) {
    const cell = (k, w) => {
      const at = `data-act="cell" data-id="${t.id}" data-col="${k}" style="width:${w}px;`, cur = sel === t.id && COLS[col - 1]?.[0] === k ? " cur" : "";
      if (k === "status" || k === "pri") { const c = (k === "status" ? STATUS : PRIORITY)[t[k]]; return `<button type="button" tabindex="-1" class="cell mid pick${cur}" ${at}${fill(c)}" aria-label="${k === "status" ? "Status" : "Priority"}: ${t[k] || "none"}"><span>${t[k] || ""}</span>${icon("down")}</button>`; }
      if (k === "who") return `<button type="button" tabindex="-1" class="cell mid pick${cur}" ${at}" aria-label="Owner: ${t.who.join(", ") || "none"}">${faces(t.who)}${icon("down")}</button>`;
      return `<button type="button" tabindex="-1" class="cell${k === "due" ? " mid" : ""}${cur}" ${at}"><span>${k === "due" ? showDay(t.due) : k === "cost" ? t.cost ? "$" + num(t.cost) : "" : esc(t.notes)}</span></button>`;
    };
    return `<div class="cells"><div>${COLS.slice(0, sub ? 3 : 6).map(([k, , w]) => cell(k, w)).join("")}</div></div>`;
  }
  function rowHtml(r, i, n) {
    const { g, t } = r, out = view === "outline", at = `style="top:${i * ROW}px;--g:${g.colour};--n:${n}"`, gi = board.groups.indexOf(g);
    if (r.kind === "group") {
      const count = filtering() ? `${r.n} of ${g.tasks.length}` : out ? g.tasks.length : g.tasks.length === 1 ? "1 task" : `${g.tasks.length} tasks`;
      return out
        ? `<div class="row group" ${at} data-act="group" data-id="${gi}"><button type="button" tabindex="-1" class="arrow" aria-expanded="${r.open}" aria-label="${g.name}">${icon(r.open ? "down" : "right")}</button><i class="dot"></i>${box(g.tasks.map(t => t.id), "tick-group", gi, "Select all of these")}<b>${g.name}</b><small>${count}</small></div>`
        : `<div class="row group" ${at} data-act="group" data-id="${gi}"><button type="button" tabindex="-1" class="g-name" aria-expanded="${r.open}">${icon(r.open ? "down" : "right")}<b>${g.name}</b></button><small>${count}</small></div>`;
    }
    if (r.kind === "head") return `<div class="row head-row" ${at}><div class="name"><i class="bar"></i><div class="n-in">${box(g.tasks.map(t => t.id), "tick-group", gi, "Select all of these")}Task</div></div>${titles()}</div>`;
    if (r.kind === "subhead") return `<div class="row head-row subhead" ${at}><div class="name">${out ? guides(2, false, r.up) + '<i class="arrow"></i>' : '<i class="bar"></i>'}<div class="n-in">${box(t.subs.map(s => s.id), "tick-subs", t.id, "Select all of these")}${out ? "Subtask" : "Subitem"}</div></div>${titles(true)}</div>`;
    if (r.kind === "add") return `<div class="row add" ${at}>${out ? "" : '<i class="bar"></i>'}${adding === g ? `<div class="adding"><input type="text" aria-label="New task" spellcheck="false" autocomplete="off"></div>` : `<button type="button" tabindex="-1" data-act="add" data-id="${gi}">+ Add task</button>`}</div>`;
    const sub = r.kind === "sub", kids = t.subs.length;
    const name = renaming === t.id ? `<input class="rename" type="text" aria-label="Task name" value="${esc(t.name)}" spellcheck="false" autocomplete="off">` : `<span class="text">${esc(t.name)}</span>${!kids ? "" : out ? `<small>${kids}</small>` : btn(`kids${r.open ? " open" : ""}`, "subs", "", icon(r.open ? "down" : "right", 11) + kids, `tabindex="-1" data-id="${t.id}" aria-expanded="${r.open}" aria-label="${kids} subtasks"`)}<span class="tools">${btn("", "rename", "Rename", icon("pencil", 13), `tabindex="-1" data-id="${t.id}"`)}${sub ? "" : `<span class="grip" draggable="true" title="Drag to move" data-drag="${t.id}">${icon("grip", 13)}</span>`}${btn("", "sheet", "Open", icon("open", 13), `tabindex="-1" data-id="${t.id}"`)}</span>`;
    return `<div class="row ${r.kind}${t.id === sel ? " on" : ""}" ${at} data-act="row" data-id="${t.id}"><div class="name">${out ? guides(sub ? 2 : 1, r.last, r.up) + (kids ? btn("arrow", "subs", "", icon(r.open ? "down" : "right"), `tabindex="-1" data-id="${t.id}" aria-expanded="${r.open}" aria-label="${kids} subtasks"`) : '<i class="arrow"></i>') : '<i class="bar"></i>'}<div class="n-in">${box([t.id], "tick", t.id, "Tick " + t.name)}${name}</div></div>${cells(t, sub)}</div>`;
  }
  function paint() {
    if (view === "columns" || !scroller) return;
    if (tall.contains(document.activeElement) && document.activeElement.matches("input")) return; // typing in a row
    const from = Math.max(0, Math.floor(scroller.scrollTop / ROW) - 4), to = Math.min(rows.length, from + Math.ceil(scroller.clientHeight / ROW) + 9);
    let html = "";
    for (let i = from; i < to; i++) html += rowHtml(rows[i], i, i - from);
    tall.innerHTML = html;
  }
  const maxX = () => Math.max(0, COLS.reduce((n, c) => n + c[2], 0) - (tall?.querySelector(".cells")?.clientWidth || 0));
  const slide = x => { scrollX = Math.max(0, Math.min(maxX(), x)); app.style.setProperty("--x", -scrollX + "px"); };

  function draw() {
    const y = scroller && scroller.isConnected ? scroller.scrollTop : 0, focused = body.contains(document.activeElement);
    drawSide(); drawBar(); drawFoot();
    app.classList.toggle("ticking", ticked.size > 0);
    if (view === "columns") drawColumns(focused);
    else {
      flatten();
      if (!body.querySelector(".scroll")) {
        body.innerHTML = `<div class="o-head"><div>Name</div>${titles()}</div><div class="scroll" tabindex="0" role="group" aria-label="Tasks. J and K move, X ticks, E edits, O opens subtasks, Enter opens the task"><div class="tall"></div></div>`;
        scroller = body.querySelector(".scroll"); tall = scroller.firstElementChild;
        scroller.addEventListener("scroll", paint, { passive: true });
      }
      body.className = "body " + view;
      tall.style.height = rows.length * ROW + 40 + "px";
      scroller.scrollTop = y;
      if (first) { first = false; tall.classList.add("arrive"); setTimeout(() => tall.classList.remove("arrive"), 1600); }
      if (focused && document.activeElement !== scroller) scroller.focus({ preventScroll: true });
      paint();
    }
    drawBulk(); drawSheet();
  }

  // ---- A task's details: the Columns view's last pane, and the panel ----
  function details(t, g, parent, inSheet) {
    const field = (label, k, html, blank) => ({ blank, html: `<button type="button" class="field" data-act="cell" data-id="${t.id}" data-col="${k}"><span>${label}</span><span class="${blank ? "blank" : ""}">${html}</span></button>` });
    const tag = (v, c) => `<b class="tag" style="${fill(c)}">${v}</b>`;
    const fields = [t.status ? field("Status", "status", tag(t.status, STATUS[t.status])) : field("Status", "status", "Set status", 1), t.who.length ? field("Owner", "who", t.who.join(", ")) : field("Owner", "who", "Assign", 1), t.due ? field("Due", "due", showDay(t.due)) : field("Due", "due", "Pick a date", 1)];
    if (!parent) fields.push(t.pri ? field("Priority", "pri", tag(t.pri, PRIORITY[t.pri])) : field("Priority", "pri", "Set status", 1), t.cost ? field("Budget", "cost", "$" + num(t.cost)) : field("Budget", "cost", "Add a number", 1), t.notes ? field("Notes", "notes", esc(t.notes)) : field("Notes", "notes", "Add text", 1));
    const at = tab === 1 && !t.subs.length ? 0 : tab, tabs = [[0, "Fields"], ...(t.subs.length ? [[1, "Subtasks", t.subs.length]] : []), [2, "Comments", t.comments.length]];
    const inside = at === 0 ? fields.filter(f => !f.blank).concat(fields.filter(f => f.blank)).map(f => f.html).join("")
      : at === 1 ? t.subs.map(s => `<div class="d-sub"><span>${esc(s.name)}</span>${s.status ? tag(s.status, STATUS[s.status]) : ""}</div>`).join("")
        : `<textarea class="box" rows="2" placeholder="Write a comment" aria-label="Write a comment"></textarea>${btn("send", "comment", "", "Comment", `data-id="${t.id}"`)}${t.comments.map(([who, text, ago]) => `<div class="note"><div><b>${who}</b><span>${ago ? showDay(day(ago)) : "Just now"}</span></div>${esc(text)}</div>`).join("")}`;
    return `<div class="detail"><div class="d-in">in <i style="background:${g.colour}"></i>${g.name}</div><div class="d-title"><h4>${esc(t.name)}</h4>${btn("tool", "copy", "Duplicate", icon("copy"), `data-id="${t.id}"`)}${btn("tool", "archive-one", "Archive", icon("archive"), `data-id="${t.id}"`)}${inSheet ? btn("tool", "close-sheet", "Close", icon("close")) : ""}</div>
      <div class="tabs" role="group" aria-label="Task">${tabs.map(([k, label, n]) => `<button type="button" data-act="tab" data-id="${k}" aria-pressed="${k === at}">${label}${n === undefined ? "" : `<small>${n}</small>`}</button>`).join("")}</div><div class="d-body">${inside}</div></div>`;
  }
  function drawSheet() {
    let el = $(".sheet");
    const hit = sheet && find(sheet);
    if (!hit) { sheet = null; return el && el.parentElement.remove(); }
    if (!el) { app.insertAdjacentHTML("beforeend", '<div class="shade" data-act="close-sheet"><div class="sheet" role="dialog" aria-label="Task" tabindex="-1"></div></div>'); el = $(".sheet"); }
    const had = el.contains(document.activeElement);
    el.innerHTML = details(hit.t, hit.g, hit.parent, true);
    if (had || !app.contains(document.activeElement) || body.contains(document.activeElement)) el.focus({ preventScroll: true });
  }
  function drawColumns(focused) {
    const hit = (sel && find(sel)) || { g: board.groups.find(g => shownTasks(g).length) || board.groups[0] }, { g, t, parent } = hit, top = parent || t, old = [...body.querySelectorAll(".pane-list")].map(p => p.scrollTop);
    const dot = c => `<i class="dot" style="background:${c || "var(--empty)"}"></i>`;
    const item = (x, on, p, strong) => btn(`p-row${on ? strong ? " on" : " trail" : ""}`, "pick", "", `${dot(STATUS[x.status])}<span>${esc(x.name)}</span>${x.subs.length ? `<small>${x.subs.length}${icon("right", 12)}</small>` : ""}`, `data-id="${x.id}" data-pane="${p}"`);
    body.className = "body columns";
    body.innerHTML = `<div class="cols"><div class="pane-list p0">${board.groups.map((x, i) => btn(`p-row${x === g ? pane === 0 ? " on" : " trail" : ""}`, "into", "", `${icon(x === g ? "down" : "right", 12)}${dot(x.colour)}<span class="med">${x.name}</span><small>${shownTasks(x).length}</small>`, `data-id="${i}"`)).join("")}</div>
      <div class="pane-list p1">${shownTasks(g).map(x => item(x, x === top, 1, pane === 1)).join("")}</div>${top && top.subs.length ? `<div class="pane-list p2">${top.subs.map(x => item(x, x === t, 2, pane === 2)).join("")}</div>` : ""}<div class="p3">${t ? details(t, g, parent) : '<p class="none">Pick a task to see its details</p>'}</div></div>`;
    body.querySelectorAll(".pane-list").forEach((p, i) => {
      p.scrollTop = old[i] || 0;
      const on = p.querySelector(".on, .trail");
      if (on && (on.offsetTop < p.scrollTop || on.offsetTop + 36 > p.scrollTop + p.clientHeight)) p.scrollTop = on.offsetTop - p.clientHeight / 3;
    });
    const on = body.querySelector(".p-row.on");
    if (focused && on) on.focus({ preventScroll: true });
  }
  function drawBulk() {
    let bar = $(".bulk");
    const n = ticked.size;
    if (!n || view === "columns") return bar && bar.remove();
    if (!bar) { bar = document.createElement("div"); bar.className = "bulk"; main.append(bar); }
    bar.innerHTML = `<span role="status"><b>${n}</b>selected</span>${btn("", "bulk-move", "", icon("move") + "Move to group")}${btn("", "bulk-archive", "", icon("archive") + "Archive")}${btn("", "bulk-clear", "Clear the selection", icon("close"))}`;
  }

  // ---- Menus: a value to pick, a date, or some text ----
  const refocus = () => { const el = $(".sheet") || (view === "columns" ? body.querySelector(".p-row.on") : scroller); if (el) el.focus({ preventScroll: true }); };
  const closeMenu = () => { const m = $(".menu"); if (m) m.remove(); };
  function place(m, anchor, width) {
    m.style.width = width + "px"; app.append(m);
    const a = anchor.getBoundingClientRect(), w = app.getBoundingClientRect();
    m.style.left = Math.max(6, Math.min(a.left - w.left, w.width - width - 6)) + "px";
    const below = a.bottom - w.top + 4;
    m.style.top = Math.max(6, below + m.offsetHeight > w.height - 6 ? a.top - w.top - m.offsetHeight - 4 : below) + "px";
  }
  // The app's picker: a search box over a list. `many` keeps it open for several people.
  function menu(anchor, choices, chosen, done, many) {
    closeMenu();
    const m = document.createElement("div");
    m.className = "menu";
    m.innerHTML = `<label class="m-find">${icon("search")}<input type="text" placeholder="Search" aria-label="Search" spellcheck="false" autocomplete="off"></label><ul role="listbox"></ul>`;
    const input = m.querySelector("input"), ul = m.querySelector("ul"), on = new Set(chosen);
    let hits, at = Math.max(0, choices.findIndex(c => on.has(c[1])));
    const show = () => {
      hits = choices.filter(c => has(c[0], input.value)); at = Math.max(0, Math.min(at, hits.length - 1));
      ul.innerHTML = hits.map(([label, value, colour], i) => `<li role="option" aria-selected="${on.has(value)}" class="${i === at ? "at" : ""}">${colour ? `<i style="background:${colour}"></i>` : ""}<span>${esc(label)}</span>${on.has(value) ? icon("check") : ""}</li>`).join("");
    };
    const choose = i => { if (!hits[i]) return; const v = hits[i][1]; if (many) { on.has(v) ? on.delete(v) : on.add(v); at = i; show(); done([...on]); input.focus({ preventScroll: true }); } else { closeMenu(); done(v); refocus(); } };
    input.addEventListener("input", () => { at = 0; show(); });
    m.addEventListener("keydown", e => {
      e.stopPropagation();
      if (e.key === "ArrowDown") at++; else if (e.key === "ArrowUp") at--;
      else if (e.key === "Enter") { e.preventDefault(); return choose(at); }
      else if (e.key === "Escape" || e.key === "Tab") { e.preventDefault(); closeMenu(); return refocus(); } else return;
      e.preventDefault(); show();
    });
    ul.addEventListener("click", e => { const li = e.target.closest("li"); if (li) choose([...ul.children].indexOf(li)); });
    show(); place(m, anchor, 220); input.focus({ preventScroll: true });
  }
  function textMenu(anchor, value, hint, done, calendar) {
    closeMenu();
    const m = document.createElement("div");
    m.className = "menu m-text";
    m.innerHTML = `<input class="box" type="text" value="${esc(value)}" placeholder="${hint}" aria-label="New value" spellcheck="false" autocomplete="off">${calendar ? '<div class="cal"></div>' : ""}`;
    const input = m.querySelector("input"), save = v => { closeMenu(); done(v); refocus(); };
    m.addEventListener("keydown", e => {
      e.stopPropagation();
      if (e.key === "Enter" && e.target === input) { e.preventDefault(); const v = calendar ? readDate(input.value) : input.value.trim(); if (calendar && input.value.trim() && !v) return m.classList.add("bad"); save(v || null); }
      else if (e.key === "Escape") { e.preventDefault(); closeMenu(); refocus(); }
    });
    input.addEventListener("input", () => m.classList.remove("bad"));
    if (calendar) {
      const cal = m.querySelector(".cal"); let month = new Date((calendar === true ? NOW : calendar).getFullYear(), (calendar === true ? NOW : calendar).getMonth(), 1);
      const show = () => {
        const start = new Date(month); start.setDate(1 - month.getDay());
        cal.innerHTML = `<div>${btn("tool", "", "Earlier", icon("right"), 'data-by="-1"')}<b>${month.toLocaleDateString("en-US", { month: "short", year: "numeric" })}</b>${btn("tool", "", "Later", icon("right"), 'data-by="1"')}</div><ol>${["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].map(d => `<li>${d}</li>`).join("")}${Array.from({ length: 42 }, (_, i) => { const d = new Date(start); d.setDate(d.getDate() + i); return `<li><button type="button" data-day="${+d}" class="${d.getMonth() === month.getMonth() ? "" : "out"}${+d === +calendar ? " on" : ""}${+d === +day(0) ? " now" : ""}" aria-label="${d.toDateString()}">${d.getDate()}</button></li>`; }).join("")}</ol>`;
      };
      cal.addEventListener("click", e => { const b = e.target.closest("button"); if (!b) return; if (b.dataset.by) { month.setMonth(month.getMonth() + +b.dataset.by); show(); } else save(new Date(+b.dataset.day)); });
      show();
    }
    place(m, anchor, calendar ? 268 : 240); input.focus({ preventScroll: true }); input.select();
  }
  function readDate(text) {
    const s = text.toLowerCase().trim(), names = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"], mon = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    if (s === "today") return day(0);
    if (s === "tomorrow") return day(1);
    let m = s.match(/^\+?(\d{1,3}) ?([dw])/);
    if (m) return day(m[1] * (m[2] === "w" ? 7 : 1));
    const wd = names.indexOf(s.replace(/^next /, "").slice(0, 3));
    if (wd >= 0) return day((wd - NOW.getDay() + 6) % 7 + 1);
    m = s.match(/^([a-z]{3,}) (\d{1,2})(?:,? (\d{4}))?$/) || (m = s.match(/^(\d{1,2}) ([a-z]{3,})(?: (\d{4}))?$/)) && [0, m[2], m[1], m[3]];
    return m && mon.includes(m[1].slice(0, 3)) ? new Date(m[3] || NOW.getFullYear(), mon.indexOf(m[1].slice(0, 3)), +m[2]) : null;
  }

  // ---- Edits ----
  // A change to a ticked task goes to every ticked task, as in the app.
  function set(id, k, value) {
    const ids = ticked.has(id) ? [...ticked] : [id];
    let n = 0;
    for (const x of ids) { const hit = find(x); if (hit && !(hit.parent && !["status", "who", "due"].includes(k))) { hit.t[k] = value; n++; } }
    // On this page, a status also colours the hero.
    if (k === "status" && value) hero.style.setProperty("--status", value === "Stuck" ? "var(--red)" : STATUS[value]);
    changed(n); draw();
  }
  function edit(anchor, id, k) {
    const { t } = find(id);
    if (k === "status" || k === "pri") menu(anchor, [...Object.entries(k === "status" ? STATUS : PRIORITY).map(([s, c]) => [s, s, c]), ["Clear", null]], [t[k]].filter(Boolean), v => set(id, k, v));
    else if (k === "who") menu(anchor, [...PEOPLE].sort((a, b) => t.who.includes(b) - t.who.includes(a)).map(p => [p, p]), t.who, v => set(id, k, v), true);
    else if (k === "due") textMenu(anchor, showDay(t.due), "fri, +3d, dec 24", v => set(id, k, v), t.due || true);
    else textMenu(anchor, t[k] ?? "", k === "cost" ? "Number" : "Text", v => set(id, k, k === "cost" ? parseFloat(String(v).replace(/[$,]/g, "")) || null : v || ""));
  }
  function archive(ids) {
    for (const g of board.groups) { g.tasks = g.tasks.filter(t => !ids.has(t.id)); g.tasks.forEach(t => t.subs = t.subs.filter(s => !ids.has(s.id))); }
    changed(ids.size); if (ids.has(sel)) sel = null; if (ids.has(sheet)) sheet = null; ids.clear(); draw(); refocus();
  }
  function startRename(id) {
    renaming = id; sel = id; paint();
    const input = tall.querySelector(".rename");
    if (!input) return;
    input.focus({ preventScroll: true }); input.select();
    const end = keep => { if (renaming !== id) return; renaming = null; const v = input.value.trim(); if (keep && v) { const { t } = find(id); if (t.name !== v) { t.name = v; changed(); } } input.remove(); draw(); scroller.focus({ preventScroll: true }); };
    input.addEventListener("keydown", e => { e.stopPropagation(); if (e.key === "Enter") end(true); if (e.key === "Escape") end(false); });
    input.addEventListener("blur", () => end(true));
  }
  function startAdding(g) {
    if (view === "columns") setView("table");
    adding = g; g.open = true; draw();
    const i = rows.findIndex(r => r.kind === "add" && r.g === g);
    show(i); paint();
    const input = tall.querySelector(".adding input");
    if (!input) return;
    input.focus({ preventScroll: true });
    const end = () => { if (adding !== g) return; adding = null; input.blur(); draw(); scroller.focus({ preventScroll: true }); };
    input.addEventListener("keydown", e => {
      e.stopPropagation();
      if (e.key === "Escape") return end();
      if (e.key !== "Enter") return;
      const name = input.value.trim();
      if (!name) return end();
      const t = task(name, null, [], null); g.tasks.push(t); sel = t.id; col = 0; changed();
      adding = null; input.blur(); startAdding(g); // ready for the next one
    });
    input.addEventListener("blur", () => setTimeout(() => { if (adding === g && !tall.querySelector(".adding input:focus")) { adding = null; draw(); } }));
  }

  // ---- Moving about ----
  function show(i) {
    if (i < 0) return;
    const y = i * ROW, h = scroller.clientHeight;
    if (y < scroller.scrollTop + ROW) scroller.scrollTop = y - ROW; else if (y + ROW * 2 > scroller.scrollTop + h) scroller.scrollTop = y + ROW * 2 - h;
  }
  const reveal = () => show(rows.findIndex(r => r.t && r.t.id === sel && r.kind !== "subhead"));
  function move(by) {
    if (view === "columns") {
      const hit = sel && find(sel), g = hit ? hit.g : board.groups[0];
      if (pane === 0) { const gs = board.groups, n = gs[Math.max(0, Math.min(gs.length - 1, gs.indexOf(g) + by))]; if (shownTasks(n)[0]) sel = shownTasks(n)[0].id; return draw(); }
      const list = pane === 2 && hit.parent ? hit.parent.subs : shownTasks(g), at = hit ? list.indexOf(pane === 1 && hit.parent ? hit.parent : hit.t) : -1;
      if (list.length) sel = list[Math.max(0, Math.min(list.length - 1, at + by))].id;
      return draw();
    }
    const list = rows.filter(r => r.kind === "task" || r.kind === "sub");
    if (!list.length) return;
    const i = list.findIndex(r => r.t.id === sel);
    sel = list[Math.max(0, Math.min(list.length - 1, i + by))].t.id; reveal(); paint();
  }
  function setView(v) {
    // The Columns view needs the room, so the sidebar makes way for it here.
    if (v === "columns") { ticked.clear(); if (sideBefore === null) sideBefore = sidebar; sidebar = false; pane = 1; if (!sel || !find(sel)) sel = shownTasks(board.groups[0])[0]?.id ?? null; } else if (view === "columns" && sideBefore !== null) { sidebar = sideBefore; sideBefore = null; }
    view = v; scroller = null; body.innerHTML = ""; draw();
    if (v !== "columns") { reveal(); paint(); slide(scrollX); }
  }
  function setBoard(id) {
    board = BOARDS[id]; opened.add(board.space); ticked.clear(); sel = null; sheet = null; adding = renaming = null; filter = { text: "", person: null, status: undefined }; searching = false; scroller = null; body.innerHTML = "";
    if (innerWidth <= 760) sidebar = false;
    if (view === "columns") return setView(view);
    slide(0); draw();
  }
  const foldAll = () => { const open = !board.groups.some(g => g.open); board.groups.forEach(g => g.open = open); draw(); };
  const toggleSubs = id => { const { t } = find(id); if (t.subs.length) t.open = !t.open; draw(); };
  const togglePin = id => { const i = pinned.indexOf(id); i < 0 ? pinned.push(id) : pinned.splice(i, 1); drawSide(); };
  const openSheet = id => { sel = id; tab = 0; sheet = id; draw(); };
  function search() { searching = true; drawBar(); $(".find input").focus({ preventScroll: true }); }
  function setTheme(id) {
    document.documentElement.dataset.theme = id;
    document.querySelectorAll("[data-theme-id]").forEach(b => b.setAttribute("aria-pressed", b.dataset.themeId === id));
  }

  // ---- ⌘K ----
  function palette() {
    closeMenu();
    if ($(".veil")) return;
    const LIST = [
      ["Search", "Search this workspace", "Tasks and subtasks", () => "workspace"], ["Search", "Search this board", "Tasks and subtasks", () => "board"],
      ["This board", "Filter this board", "/", search],
      ["This board", "Show tasks of a person", "p", () => pickFilter("person")], ["This board", "Show tasks with a status", "s", () => pickFilter("status")],
      ["This board", "Clear filters", "esc", clear], ["This board", "New task", "n", () => startAdding(sel && find(sel) ? find(sel).g : board.groups[0])], ["This board", "Pin or unpin this board", "", () => togglePin(board.id)],
      ["View", "Table view", "⌘1", () => setView("table")], ["View", "Outline view", "⌘2", () => setView("outline")], ["View", "Columns view", "⌘3", () => setView("columns")],
      ["View", "Fold or unfold all groups", "⇧X", foldAll], ["View", "Show or hide subitems", "o", () => sel && find(sel) && toggleSubs((find(sel).parent || find(sel).t).id)], ["View", "Show or hide sidebar", "⌘\\", () => { sidebar = !sidebar; draw(); }],
      ["Tuesday", "Refresh from monday", "⌘R", () => { sync = "Checking…"; drawFoot(); clearTimeout(timer); timer = setTimeout(() => { sync = null; waiting = 0; calls--; syncedAt = clock(); drawFoot(); }, 900); }],
      ...BOARDS.filter(b => b.space === board.space).map(b => ["Boards", b.name, b.space, () => setBoard(b.id)])];
    const veil = document.createElement("div");
    veil.className = "veil";
    veil.innerHTML = '<div class="pal" role="dialog" aria-label="Commands"><div class="pal-top"><label class="box"><span class="scope"></span><input type="text" aria-label="Type a command or board" role="combobox" aria-expanded="true" aria-controls="pal-list" autocomplete="off" spellcheck="false"></label></div><div class="pal-list" id="pal-list" role="listbox"></div></div>';
    app.append(veil);
    const input = veil.querySelector("input"), list = veil.querySelector(".pal-list");
    let hits = [], at = 0, scope = null;
    const show = () => {
      const q = input.value.trim();
      veil.querySelector(".scope").innerHTML = icon("search") + (scope ? `<b>${icon(scope === "board" ? "board" : "folder", 12)}${scope === "board" ? board.name : board.space}</b>` : "");
      input.placeholder = scope ? "Search tasks and subtasks" : "Type a command or board";
      if (scope) {
        hits = [];
        if (q) outer: for (const b of BOARDS.filter(b => scope === "board" ? b === board : b.space === board.space)) for (const g of b.groups) for (const t of g.tasks) for (const x of [t, ...t.subs]) if (has(x.name, q)) {
          hits.push(["", x.name, [...(scope === "board" ? [] : [b.name]), g.name, ...(x === t ? [] : [t.name])].join("  ›  "), () => { if (b !== board) setBoard(b.id); if (x !== t) t.open = true; g.open = true; sel = x.id; live(true); draw(); if (view !== "columns") { reveal(); paint(); } }]);
          if (hits.length === 60) break outer;
        }
      } else hits = LIST.filter(c => !q || has(c[1] + " " + c[2], q));
      at = Math.max(0, Math.min(at, hits.length - 1));
      list.innerHTML = hits.map((c, i) => (c[0] && (!i || hits[i - 1][0] !== c[0]) ? `<p>${c[0]}</p>` : "") + `<div class="p-item" role="option" id="pal-${i}" aria-selected="${i === at}"><i>${c[0] === "Search" ? icon("search", 13) : ""}</i><span>${esc(c[1])}</span><small>${esc(c[2])}</small></div>`).join("") || `<p class="none">${scope ? q ? "No tasks or subtasks match" : `Type to search tasks and subtasks in ${scope === "board" ? board.name : board.space}` : "Nothing matches"}</p>`;
      input.setAttribute("aria-activedescendant", "pal-" + at);
      const el = list.querySelector("[aria-selected=true]");
      if (el) { if (el.offsetTop + 34 > list.scrollTop + list.clientHeight) list.scrollTop = el.offsetTop + 38 - list.clientHeight; else if (el.offsetTop - 30 < list.scrollTop) list.scrollTop = el.offsetTop - 34; }
    };
    const close = () => { veil.remove(); refocus(); };
    const run = c => { if (!c) return; if (c[0] === "Search") { scope = c[3](); input.value = ""; at = 0; return show(); } close(); c[3](); };
    input.addEventListener("input", () => { at = 0; show(); });
    veil.addEventListener("keydown", e => {
      e.stopPropagation();
      if (e.key === "ArrowDown") at++; else if (e.key === "ArrowUp") at--;
      else if (e.key === "Enter") { e.preventDefault(); return run(hits[at]); }
      else if (e.key === "Backspace" && scope && !input.value) scope = null;
      else if (e.key === "Escape" && scope) { scope = null; input.value = ""; }
      else if (e.key === "Escape" || e.key === "Tab") { e.preventDefault(); return close(); } else return;
      e.preventDefault(); show();
    });
    veil.addEventListener("click", e => { if (e.target === veil) return close(); const el = e.target.closest(".p-item"); if (el) { run(hits[+el.id.slice(4)]); if (veil.isConnected) input.focus({ preventScroll: true }); } });
    show(); input.focus({ preventScroll: true });
  }
  const pickFilter = k => menu($(".controls"), k === "person" ? PEOPLE.map(p => [p, p]) : Object.entries(STATUS).map(([s, c]) => [s, s, c]), [filter[k]], v => { filter[k] = v; draw(); });
  function clear() { filter = { text: "", person: null, status: undefined }; searching = false; draw(); }

  // ---- Clicks and keys ----
  const flip = (ids, on = !ids.every(i => ticked.has(i))) => { ids.forEach(i => on ? ticked.add(i) : ticked.delete(i)); draw(); };
  const ACTS = {
    board: id => setBoard(+id), pin: id => togglePin(+id), space: id => { opened.has(id) ? opened.delete(id) : opened.add(id); drawSide(); },
    sidebar: () => { sidebar = !sidebar; draw(); }, palette, fold: foldAll, view: setView,
    chip: k => { if (k === "status") filter.status = undefined; else filter[k] = k === "text" ? "" : null; draw(); },
    group: id => { const g = board.groups[id]; g.open = !g.open; draw(); }, add: id => startAdding(board.groups[id]),
    tick: id => { sel = +id; flip([+id]); }, "tick-group": id => flip(board.groups[id].tasks.map(t => t.id)), "tick-subs": id => flip(find(+id).t.subs.map(s => s.id)),
    row: id => { sel = +id; col = 0; toggleSubs(+id); }, subs: id => { sel = +id; toggleSubs(+id); }, rename: id => startRename(+id), sheet: id => openSheet(+id),
    cell: (id, el) => { const k = el.dataset.col; if (view !== "columns" && !sheet) { sel = +id; col = COLS.findIndex(c => c[0] === k) + 1; paint(); el = tall.querySelector(`[data-id="${id}"][data-col="${k}"]`) || el; } edit(el, +id, k); },
    into: id => { pane = 0; const t = shownTasks(board.groups[id])[0]; if (t) { sel = t.id; draw(); } }, pick: (id, el) => { pane = +el.dataset.pane; sel = +id; draw(); },
    tab: id => { tab = +id; draw(); }, "close-sheet": () => { sheet = null; draw(); refocus(); }, copy: id => {
      const { g, t, parent } = find(+id), list = parent ? parent.subs : g.tasks, twin = x => ({ ...x, id: ++nextId, who: [...x.who], subs: x.subs.map(twin), comments: [], open: false }), made = twin(t);
      made.name += " (copy)"; list.splice(list.indexOf(t) + 1, 0, made); sel = made.id; if (sheet) sheet = made.id; changed(); draw();
    },
    "archive-one": id => archive(new Set([+id])),
    comment: (id, el) => { const box = el.parentElement.querySelector("textarea"), text = box.value.trim(); if (!text) return box.focus(); find(+id).t.comments.unshift([ADA, text, 0]); changed(); draw(); },
    "bulk-move": (_, el) => menu(el, board.groups.map((g, i) => [g.name, i, g.colour]), [], i => { const moved = []; for (const g of board.groups) g.tasks = g.tasks.filter(t => !ticked.has(t.id) || !moved.push(t)); board.groups[i].tasks.unshift(...moved); changed(moved.length || 1); ticked.clear(); draw(); }),
    "bulk-archive": () => archive(ticked), "bulk-clear": () => { ticked.clear(); draw(); refocus(); },
  };
  app.addEventListener("click", e => {
    const el = e.target.closest("[data-act]");
    if (!el || e.target.closest(".menu, .veil") || (e.target.closest(".sheet") && !el.closest(".sheet")) || e.target.matches("input")) return;
    if (e.target.closest(".grip")) return;
    const act = ACTS[el.dataset.act];
    if (act) act(el.dataset.id, el);
  });
  app.addEventListener("input", e => {
    if (e.target.closest(".s-filter")) { sideText = e.target.value.trim(); drawSide(); }
    else if (e.target.closest(".find")) { filter.text = e.target.value.trim(); if (view === "columns") drawColumns(false); else { flatten(); tall.style.height = rows.length * ROW + 40 + "px"; scroller.scrollTop = 0; paint(); } drawFoot(); }
  });
  app.addEventListener("keydown", e => {
    const k = e.key, el = document.activeElement;
    if (el.closest(".s-filter") && k === "Escape") { el.value = sideText = ""; drawSide(); return refocus(); }
    if (el.closest(".find")) { if (k === "Escape") { el.blur(); clear(); refocus(); } else if (k === "Enter" || k === "ArrowDown") { e.preventDefault(); el.blur(); searching = false; const hit = rows.find(r => r.t && r.kind !== "subhead"); if (hit) sel = hit.t.id; draw(); refocus(); } return; }
    if (sheet) { if (k === "Escape") ACTS["close-sheet"](); return; }
    if (e.metaKey || e.ctrlKey || e.altKey || el.matches("input, textarea") || !body.contains(el)) return;
    const hit = sel && find(sel);
    if (k === "j" || k === "ArrowDown") move(1); else if (k === "k" || k === "ArrowUp") move(-1);
    else if (k === "/") search(); else if (k === "p") pickFilter("person"); else if (k === "s") pickFilter("status"); else if (k === "n") startAdding(hit ? hit.g : board.groups[0]);
    else if (view === "columns") {
      if ((k === "ArrowRight" || k === "l") && hit) { if (pane === 0) pane = 1; else if (pane === 1 && hit.t.subs.length) { pane = 2; sel = hit.t.subs[0].id; } draw(); }
      else if (k === "ArrowLeft" || k === "h") { if (pane === 2) { sel = hit.parent.id; pane = 1; } else pane = 0; draw(); } else return;
    } else if (k === "X") foldAll();
    else if (k === "Escape") { if (ticked.size) { ticked.clear(); draw(); } else if (filtering()) clear(); else return; }
    else if (!hit) return;
    else if (k === "x") flip([sel]); else if (k === "o" || k === " ") toggleSubs((hit.parent || hit.t).id);
    else if (k === "ArrowRight" || k === "l" || k === "ArrowLeft" || k === "h") { col = Math.max(0, Math.min(hit.parent ? 3 : 6, col + (k === "ArrowRight" || k === "l" ? 1 : -1))); const right = COLS.slice(0, col).reduce((n, c) => n + c[2], 0), wide = tall.querySelector(".cells").clientWidth; slide(right > scrollX + wide ? right - wide : col < 2 ? 0 : Math.min(scrollX, right - COLS[col - 1][2])); paint(); }
    else if (k === "Enter") openSheet(sel);
    else if (k === "e") { reveal(); paint(); if (!col) startRename(sel); else { const c = COLS[col - 1][0], cell = tall.querySelector(`[data-id="${sel}"][data-col="${c}"]`); if (cell) edit(cell, sel, c); } }
    else return;
    e.preventDefault();
  });

  // Drag a task by its handle to just above another.
  let dragged = null;
  const over = el => { app.querySelectorAll(".drop").forEach(r => r.classList.remove("drop")); if (el) el.classList.add("drop"); };
  app.addEventListener("dragstart", e => { const g = e.target.closest?.("[data-drag]"); if (g) { dragged = +g.dataset.drag; e.dataTransfer.effectAllowed = "move"; e.dataTransfer.setData("text/plain", find(dragged).t.name); } });
  app.addEventListener("dragover", e => { const r = dragged && e.target.closest?.(".row.task"); if (r) { e.preventDefault(); over(r); } });
  app.addEventListener("dragend", () => { dragged = null; over(null); });
  app.addEventListener("drop", e => {
    const r = dragged && e.target.closest?.(".row.task"), id = r && +r.dataset.id;
    if (!r || id === dragged) return;
    e.preventDefault();
    const from = find(dragged); from.g.tasks.splice(from.g.tasks.indexOf(from.t), 1);
    const to = find(id); to.g.tasks.splice(to.g.tasks.indexOf(to.t), 0, from.t);
    sel = dragged; dragged = null; changed(); draw();
  });

  // The board only takes over scrolling once it has been clicked or tabbed into, so it
  // never catches someone on their way down the page.
  const live = on => app.classList.toggle("live", on);
  $(".hint").addEventListener("click", () => { live(true); refocus(); });
  app.addEventListener("focusin", () => live(true));
  addEventListener("pointerdown", e => { live(app.contains(e.target)); if (!e.target.closest(".menu")) closeMenu(); });
  // Sideways, the columns move and the names stay.
  body.addEventListener("wheel", e => { if (view === "columns" || !app.classList.contains("live")) return; const dx = e.shiftKey ? e.deltaY : e.deltaX; if (Math.abs(dx) > Math.abs(e.shiftKey ? 0 : e.deltaY)) { e.preventDefault(); slide(scrollX + dx); } }, { passive: false });
  let touch = null;
  body.addEventListener("touchstart", e => { touch = [e.touches[0].clientX, scrollX]; }, { passive: true });
  body.addEventListener("touchmove", e => { if (touch && view !== "columns") slide(touch[1] + touch[0] - e.touches[0].clientX); }, { passive: true });
  addEventListener("keydown", e => {
    if (!(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== "k") return;
    const r = app.getBoundingClientRect();
    if (r.bottom < 120 || r.top > innerHeight - 120) return;
    e.preventDefault(); palette();
  });
  addEventListener("resize", () => { paint(); if (view !== "columns") slide(scrollX); });
  document.querySelectorAll("[data-theme-id]").forEach(b => { b.setAttribute("aria-pressed", "false"); b.addEventListener("click", () => setTheme(b.dataset.themeId)); });
  document.getElementById("under").hidden = false;
  draw();
})();
