#!/bin/zsh
# Photograph Tuesday for the home page, in light and dark, with made-up data only.
#   scripts/site-shots.sh <out dir>
# Writes <out dir>/{light,dark}/NN-<step>.png, and the four the page uses to site/img/. Needs a release build and Screen Recording
# permission for the terminal. See scripts/shoot.sh for the steps.
set -e
out=${1:?out dir}
here=${0:A:h}
# Table (sidebar open), Outline with subtasks open, Columns with a task picked, then the big board.
steps="view:table click:65,124 hover:700,60 \
view:outline click:284,170 hover:700,60 \
cmd-\\ view:columns click:383,105 hover:700,60 \
cmd-\\ view:table click:110,206 view:table hover:700,60"
mkdir -p "$out"
rm -f "$out"/demo-{light,dark}.db(N) "$out"/demo-{light,dark}.db-{wal,shm}(N)

shoot() {
  python3 "$here/demo-db.py" "$out/demo-$1.db"
  TUESDAY_DB="$out/demo-$1.db" TUESDAY_THEME=$2 TUESDAY_SIZE=1360x850 TUESDAY_SHOOT_MS=700 TUESDAY_FRONT=1 \
    "$here/shoot.sh" "$out/$1" "$steps"
}
# One at a time: only the active window has coloured window buttons.
shoot light paper
shoot dark graphite

# The page's pictures: 1800 px wide WebP.
for t in light dark; do
  for pair in 03:table 06:outline 10:columns 15:big-board; do
    cwebp -quiet -q 86 -resize 1800 0 "$out/$t/${pair%%:*}"-*.png -o "$here/../site/img/${pair##*:}-$t.webp"
  done
done
