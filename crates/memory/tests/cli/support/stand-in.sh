#!/bin/sh
# A stand-in for a program on a Caller's PATH. The test links it there under the program's name, so
# that no test writes a script and runs it at once. `stand_in.rs` says what it does.
state="${0%/*}/../stand-ins/${0##*/}"
echo "$*" >> "$state/calls"
pwd > "$state/directory"
answer="$state/$*"
if [ -e "$answer.hangs" ]; then
  # Held by this process and its child, so that the pipe ends when neither runs any more.
  exec 3> "$state/running"
  trap '' TERM
  sleep 60 &
  wait
fi
if [ ! -e "$answer.code" ]; then
  echo "${0##*/}: usage: unexpected: $*" >&2
  exit 2
fi
cat "$answer.stderr" >&2
cat "$answer.stdout"
read -r code < "$answer.code"
exit "$code"
