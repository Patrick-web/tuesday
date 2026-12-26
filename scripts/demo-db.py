#!/usr/bin/env python3
"""Make a database with made-up workspaces, for screenshots and timings that can be shared.

    scripts/demo-db.py <out.db>

"Fernhill Coffee" and everyone in it is invented. The layout is read from the app's own
migrations, so it follows the schema. Point the app at it with TUESDAY_DB=<out.db>.
"Wholesale orders" is the big board (1,700 tasks, 4,300 subtasks) used for timings.
"""
import datetime as dt
import json
import pathlib
import random
import re
import sqlite3
import sys
import time

if len(sys.argv) != 2:
    sys.exit(__doc__)
out = pathlib.Path(sys.argv[1])
if out.exists():
    sys.exit(f"{out} already exists; delete it first")
out.parent.mkdir(parents=True, exist_ok=True)

root = pathlib.Path(__file__).resolve().parent.parent
schema = (root / "crates/store/src/schema.rs").read_text()
migrations = re.findall(r'r#"(.*?)"#', schema, re.S)

rng = random.Random(7)
today = dt.date.today()
db = sqlite3.connect(out)
for m in migrations:
    db.executescript(m)
db.execute(f"PRAGMA user_version = {len(migrations)}")
now = int(time.time())


def day(offset):
    return (today + dt.timedelta(days=offset)).isoformat()


# ---- people and workspaces ----
PEOPLE = ["Ada Moreno", "Ben Okafor", "Clara Lind", "Dev Patel", "Elin Berg", "Femi Adeyemi"]
USERS = {n.split()[0]: 9001 + i for i, n in enumerate(PEOPLE)}
for name in PEOPLE:
    first = name.split()[0]
    db.execute("INSERT INTO users VALUES (?,?,?,1)", (USERS[first], name, f"{first.lower()}@fernhill.example"))
db.execute("INSERT INTO accounts VALUES (1,'Fernhill Coffee','fernhill','pro',9001,'Ada Moreno',0)")
WORKSPACES = {"Roastery": 101, "Shops": 102, "Website": 103}
for name, id_ in WORKSPACES.items():
    db.execute("INSERT INTO workspaces VALUES (?,?,'open')", (id_, name))

# ---- columns ----
ORANGE, GREEN, RED, BLUE, PURPLE, YELLOW, GREY = (
    "#fdab3d", "#00c875", "#df2f4a", "#579bfc", "#a25ddc", "#ffcb00", "#c4c4c4")


def labels(pairs, done=()):
    """Status settings: [(name, colour)], numbered from 0. 5 is monday's empty label."""
    ids = [i if i < 5 else i + 1 for i in range(len(pairs))]
    return json.dumps({
        "done_colors": [ids[i] for i, p in enumerate(pairs) if p[0] in done],
        "labels": {str(i): p[0] for i, p in zip(ids, pairs)},
        "labels_positions_v2": {str(i): n for n, i in enumerate(ids)},
        "labels_colors": {str(i): {"color": p[1]} for i, p in zip(ids, pairs)},
    })


STATUS = [("Working on it", ORANGE), ("Done", GREEN), ("Stuck", RED), ("Up next", BLUE), ("In review", PURPLE)]
PRIORITY = [("High", RED), ("Medium", YELLOW), ("Low", BLUE)]
S = {n: i for i, (n, _) in enumerate(STATUS)}
P = {n: i for i, (n, _) in enumerate(PRIORITY)}
COLUMNS = [
    ("name", "Name", "name", "{}"),
    ("status", "Status", "status", labels(STATUS, done=("Done",))),
    ("people", "Owner", "people", "{}"),
    ("due", "Due", "date", "{}"),
    ("priority", "Priority", "status", labels(PRIORITY)),
    ("cost", "Budget", "numbers", json.dumps({"unit": {"symbol": "$", "direction": "left"}})),
    ("notes", "Notes", "text", "{}"),
]
SUB_COLUMNS = COLUMNS[:4]

next_id = iter(range(500_001, 10_000_000))
order = iter(range(1, 10_000_000))


def board(id_, workspace, name, groups, columns=COLUMNS):
    db.execute(
        "INSERT INTO boards(id,workspace_id,name,kind,position,last_full_sync_at,opened_at) VALUES (?,?,?,'board',?,?,?)",
        (id_, WORKSPACES[workspace], name, id_, now, now))
    db.execute(
        "INSERT INTO boards(id,workspace_id,name,kind,parent_board_id,position) VALUES (?,?,?,'sub_items',?,?)",
        (id_ + 5000, WORKSPACES[workspace], f"Subitems of {name}", id_, id_ + 5000))
    for i, (gid, title, color) in enumerate(groups):
        db.execute("INSERT INTO groups(board_id,id,title,color,position,collapsed_local) VALUES (?,?,?,?,?,0)",
                   (id_, gid, title, color, i))
    for b, cols in ((id_, columns), (id_ + 5000, SUB_COLUMNS)):
        for i, (cid, title, kind, settings) in enumerate(cols):
            db.execute("INSERT INTO columns(board_id,id,title,kind,settings,position) VALUES (?,?,?,?,?,?)",
                       (b, cid, title, kind, settings, i))


def item(board_id, group, name, status=None, who=(), due=None, priority=None, cost=None, notes=None,
         parent=None, description=None):
    id_ = next(next_id)
    stamp = f"{day(-rng.randint(1, 20))}T09:{rng.randint(10, 59)}:00Z"
    db.execute("INSERT INTO items VALUES (?,?,?,?,?,?,'active',?,?,?,?)",
               (id_, board_id, group, parent, name, next(order), stamp, stamp, description, now))
    db.execute("INSERT INTO item_fts(rowid,name,body) VALUES (?,?,'')", (id_, name))
    cells = {
        "status": None if status is None else {"index": S[status]},
        "people": {"personsAndTeams": [{"id": USERS[w], "kind": "person"} for w in who]} if who else None,
        "due": None if due is None else {"date": day(due)},
        "priority": None if priority is None else {"index": P[priority]},
        "cost": None if cost is None else str(cost),
        "notes": notes,
    }
    for column, value in cells.items():
        if value is not None:
            db.execute("INSERT INTO column_values VALUES (?,?,?,NULL)", (id_, column, json.dumps(value)))
    return id_


def comment(item_id, who, text, days_ago):
    db.execute("INSERT INTO updates VALUES (?,?,NULL,?,?,?,?,NULL)",
               (next(next_id), item_id, USERS[who], f"<p>{text}</p>", text, f"{day(-days_ago)}T10:24:00Z"))


# ---- the board in the screenshots ----
SPRING = 1001
board(SPRING, "Roastery", "Spring menu", [
    ("now", "This week", BLUE), ("next", "Next week", PURPLE), ("later", "Later", ORANGE), ("done", "Finished", GREEN)])

cupping = item(SPRING, "now", "Choose the two spring single origins", "Working on it", ["Ada", "Dev"], 2, "High", 640,
               "Down to four samples",
               description="Pick two coffees for the spring menu.\n\nOne should work well as filter and the other as "
                           "espresso. Both need enough stock to last until the end of May.")
for name, status, who, due in [
    ("Order samples from three importers", "Done", ["Dev"], -6), ("Roast each sample twice", "Done", ["Ada"], -2),
    ("Taste with the shop managers", "Working on it", ["Ada"], 1), ("Confirm price and stock", "Up next", ["Dev"], 2)]:
    item(SPRING + 5000, "subs", name, status, who, due, parent=cupping)
comment(cupping, "Dev", "The importer can hold 20 bags of the Huila for us until Friday.", 1)
comment(cupping, "Clara", "Both shops can join the tasting. We'll bring the filter gear.", 2)

item(SPRING, "now", "Print new bag labels", "In review", ["Clara"], 1, "High", 420, "Proof is with the printer")
item(SPRING, "now", "Fix the cooling tray on the small roaster", "Stuck", ["Ben"], 0, "High", 275, "Waiting for a bearing")
item(SPRING, "now", "Write tasting notes for the house blend", "Working on it", ["Ada"], 3, "Medium")
item(SPRING, "now", "Send the new price list to cafes", "Up next", ["Femi"], 4, "Medium")
item(SPRING, "next", "Train the weekend team on the new grinder", "Up next", ["Elin"], 8, "Medium", 180, "Two sessions")
syrup = item(SPRING, "next", "Test rhubarb syrup recipe", "Working on it", ["Elin", "Clara"], 9, "Low", 60)
for name in ["Buy rhubarb", "Make three small batches", "Check how long it keeps"]:
    item(SPRING + 5000, "subs", name, "Up next", ["Elin"], 8, parent=syrup)
item(SPRING, "next", "Photograph the spring drinks", "Up next", ["Clara"], 10, "Medium", 350, "Morning light is best")
item(SPRING, "next", "Order oat milk for both shops", "Up next", ["Femi"], 7, "High", 510)
item(SPRING, "next", "Update allergen cards", None, ["Elin"], 11, "High")
item(SPRING, "later", "Compare compostable cup suppliers", None, ["Ben"], 24, "Low", None, "Ask for samples first")
item(SPRING, "later", "Plan a public tasting evening", None, ["Ada", "Femi"], 30, "Medium", 800)
item(SPRING, "later", "Service the big roaster", None, ["Ben"], 35, "Medium", 1200, "Book before the busy weeks")
item(SPRING, "done", "Agree the spring drinks list", "Done", ["Ada", "Elin"], -5, "High")
item(SPRING, "done", "Count green coffee stock", "Done", ["Dev"], -4, "Medium", None, "38 bags left")
item(SPRING, "done", "Renew the food safety certificate", "Done", ["Femi"], -9, "High", 95)

# ---- the big board, for timings ----
ORDERS = 1002
MONTHS = [f"{m} orders" for m in ["January", "February", "March", "April", "May", "June", "July", "August",
                                  "September", "October", "November", "December"]]
COLORS = [BLUE, PURPLE, ORANGE, GREEN, RED, YELLOW]
board(ORDERS, "Roastery", "Wholesale orders",
      [(f"m{i}", t, COLORS[i % 6]) for i, t in enumerate(MONTHS)])
CAFES = ["Corner Table", "Little Owl", "Quay Street", "Northlight", "The Reading Room", "Bakehouse", "Pebble", "Mill Lane"]
COFFEES = ["house blend", "decaf", "Huila", "Sidama", "dark roast", "filter pack"]
subtasks = 0
for n in range(1700):
    status = rng.choice(list(S))
    who = rng.sample(list(USERS), rng.choice([1, 1, 2]))
    top = item(ORDERS, f"m{n * 12 // 1700}", f"{rng.choice(CAFES)}: {rng.randint(2, 40)} kg {rng.choice(COFFEES)}",
               status, who, rng.randint(-40, 60), rng.choice(list(P)), rng.randint(40, 900),
               rng.choice(["Deliver before 8", "Invoice monthly", "Ground for filter", "Whole beans", None]))
    for step in ["Roast", "Pack", "Deliver"][:3 if n % 17 < 9 else 2]:
        if subtasks < 4300:
            subtasks += 1
            item(ORDERS + 5000, "subs", step, rng.choice(list(S)), who[:1], rng.randint(-40, 60), parent=top)

# ---- smaller boards, so the sidebar and search have something in them ----
for id_, workspace, name, tasks in [
    (1003, "Roastery", "Equipment", ["Replace the scale battery", "Clean the chaff collector", "Order grinder burrs"]),
    (1004, "Shops", "Quay Street shop", ["Repaint the front door", "Fix the wobbly table", "New opening hours sign"]),
    (1005, "Shops", "Mill Lane shop", ["Hire a weekend barista", "Move the pastry case", "Check the fire alarm"]),
    (1006, "Shops", "Rota", ["Plan the bank holiday rota", "Swap Elin's Friday shift"]),
    (1007, "Website", "Online shop", ["Add spring coffees", "Shorten the checkout page", "Update delivery prices"]),
    (1008, "Website", "Newsletter", ["Write the next issue", "Tidy the subscriber list"])]:
    board(id_, workspace, name, [("todo", "To do", BLUE), ("done", "Finished", GREEN)])
    for t in tasks:
        item(id_, "todo", t, rng.choice(list(S)), [rng.choice(list(USERS))], rng.randint(1, 20), rng.choice(list(P)))

db.execute("INSERT INTO kv VALUES ('last_board', ?)", (str(SPRING),))
db.execute("INSERT INTO kv VALUES ('structure_synced_at', ?)", (str(now),))
db.execute("INSERT INTO api_calls VALUES (?, 42, 1000)", (now // 86400,))
db.commit()
print(f"{out}: {db.execute('SELECT count(*) FROM items').fetchone()[0]} tasks and subtasks")
