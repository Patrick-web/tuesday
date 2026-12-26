#!/bin/zsh
# Photograph Tuesday's window after each step, with no network calls.
#   scripts/shoot.sh <out dir> "<steps>"
# Steps are keys ("j", "cmd-k"), "hover:x,y" or "wait". Writes <out dir>/NN-<step>.png.
# Needs Screen Recording permission for the terminal. Screenshots show real board data:
# keep them out of git.
set -e
out=${1:?out dir}; steps=${2:-}
root=${0:A:h:h}
mkdir -p "$out"
winid="$root/target/winid"
[[ -x $winid && $winid -nt $root/scripts/winid.swift ]] || swiftc -O "$root/scripts/winid.swift" -o "$winid"
bin=${TUESDAY_BIN:-$root/target/release/tuesday}
TUESDAY_BENCH=shoot TUESDAY_KEYS="$steps" TUESDAY_SIZE=${TUESDAY_SIZE:-1440x900} "$bin" | while read -r tag n step; do
  [[ $tag == PID ]] && pid=$n
  [[ $tag == DONE ]] && break
  [[ $tag == SHOT ]] || continue
  # TUESDAY_SHOTS="4 7": photograph only these steps. Put a "wait" after each, so the camera
  # is done before the next step.
  [[ -z $TUESDAY_SHOTS || " $TUESDAY_SHOTS " == *" $n "* ]] || continue
  id=$("$winid" "$pid")
  name=$(printf "%02d-%s" "$n" "${step//[^a-zA-Z0-9]/_}")
  # TUESDAY_FRONT=1: bring the window to the front first, so its buttons have their colours.
  if [[ -n $TUESDAY_FRONT ]]; then
    osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $pid) to true" || true
    sleep 0.2
  fi
  # It sometimes fails once ("could not create image from window").
  for try in 1 2 3; do
    screencapture -x -o -l "$id" "$out/$name.png" && echo "$out/$name.png" && break
  done || true
done
