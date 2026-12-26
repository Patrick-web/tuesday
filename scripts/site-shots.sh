#!/bin/zsh
# Photograph Tuesday for the home page, in light and dark, with made-up data only.
#   scripts/site-shots.sh <out dir> [light|dark] [big|views|small|bigsmall|ticked]
# Writes the screenshots to <out dir> and the page's pictures to site/img/. Needs a release
# build and Screen Recording permission for the terminal. See scripts/shoot.sh for the steps.
# TUESDAY_BIN=<path> photographs another build. Leave the Mac alone while it runs (about a
# minute): only the window in front has coloured buttons, and Mission Control shrinks it.
set -e
out=${1:?out dir}
here=${0:A:h}
img=$here/../site/img
only=$3
mkdir -p "$out"

# shoot <theme name> <theme id> <set> <window size> "<steps to photograph>" "<steps>"
shoot() {
  [[ -z $only || $only == $3 ]] || return 0
  local db="$out/demo-$1-$3.db"
  rm -f "$db" "$db"-{wal,shm}(N)
  rm -rf "$out/$1-$3"
  python3 "$here/demo-db.py" "$db"
  TUESDAY_DB=$db TUESDAY_THEME=$2 TUESDAY_SIZE=$4 TUESDAY_SHOTS=$5 TUESDAY_SHOOT_MS=400 TUESDAY_FRONT=1 \
    "$here/shoot.sh" "$out/$1-$3" "$6"
}

# picture <theme name> <set> <step> <name> <width> <x> <y> <w> <h>
# The crop is in window points. Every crop leaves out the status bar (the bottom 26 points):
# with no network it says "Not checked yet".
picture() {
  [[ -z $only || $only == $2 ]] || return 0
  cwebp -quiet -q 86 -crop $(($6 * 2)) $(($7 * 2)) $(($8 * 2)) $(($9 * 2)) -resize $5 0 \
    "$out/$1-$2/$3"-*.png -o "$img/$4-$1.webp"
}

for pair in light:paper dark:graphite; do
  t=${pair%%:*} id=${pair##*:}
  [[ -z $2 || $2 == $t ]] || continue
  # The big board, with the sidebar.
  shoot $t $id big 1360x850 "4" "click:65,124 click:110,206 view:table hover:700,60 wait"
  # The three views of one board, then the palette.
  shoot $t $id views 1360x620 "3 7 11 15" "cmd-\\ view:table hover:700,60 wait \
view:outline click:43,170 hover:700,60 wait view:columns click:300,104 hover:700,60 wait \
view:table cmd-k wait wait"
  # Phones: a narrow window, so the text is large enough to read.
  shoot $t $id small 560x560 "3 7 10" "cmd-\\ view:table hover:300,60 wait view:outline click:43,170 hover:300,60 wait \
view:table cmd-k wait"
  shoot $t $id bigsmall 560x560 "5" "click:65,124 click:110,206 cmd-\\ view:table hover:300,60 wait"
  # Three ticked tasks, with the bar that acts on them. By keyboard: a real mouse over the
  # window undoes the pretend one's hover, and a row's box only shows on hover.
  shoot $t $id ticked 560x400 "9" "cmd-\\ view:table j j x j x j x wait"

  picture $t big 04 big-board 1800 0 0 1360 824
  picture $t views 03 table 1800 0 0 1360 594
  picture $t views 07 outline 1800 0 0 1360 594
  picture $t views 11 columns 1800 0 0 1360 594
  picture $t small 03 table-small 1000 0 0 560 534
  picture $t small 07 outline-small 1000 0 0 560 534
  picture $t small 10 palette-small 1000 0 0 560 534
  picture $t bigsmall 05 big-board-small 1000 0 0 560 534
  picture $t views 11 columns-small 1000 836 80 524 500
  picture $t views 15 palette 1120 360 70 640 428
  picture $t ticked 09 ticked 1120 0 0 560 374
done
