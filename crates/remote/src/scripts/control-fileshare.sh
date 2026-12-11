# Stops, starts again or removes Pistachio's file server (installed by install-fileshare.sh into
# ~/.pistachio/fileshare), without prompts or root. Argument: stop | start | autostart-on |
# autostart-off | remove.
#
# remove stops it, takes it out of the start-up (crontab line or scheduled task) and deletes
# ~/.pistachio/fileshare with its data folder when that is inside it; a data folder chosen
# elsewhere is kept and printed as PISTACHIO_KEPT=<folder>.
set -u
ACTION=$1
D=$HOME/.pistachio/fileshare
case $(uname -s) in
  MINGW*|MSYS*|CYGWIN*) win=1; EXE=.exe ;;
  *) win=0; EXE= ;;
esac
BIN=$D/bin/pistachio-fileshare$EXE
DATA=$(cat "$D/data-dir" 2>/dev/null || true)
halt() {
  if [ $win = 1 ]; then taskkill //f //im pistachio-fileshare.exe >/dev/null 2>&1 || true
  else pkill -f "$BIN serve" 2>/dev/null || true
  fi
  sleep 1
}
q() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
autostart() {
  if [ $win = 1 ]; then
    if [ "$1" = yes ]; then
      win_bin=$(cygpath -w "$BIN" 2>/dev/null || printf '%s' "$BIN")
      win_data=$(cygpath -w "$DATA" 2>/dev/null || printf '%s' "$DATA")
      schtasks //create //f //tn PistachioFileshare //sc onlogon \
        //tr "\"$win_bin\" serve --dir \"$win_data\"" >/dev/null 2>&1 \
        || { printf "Couldn't set it to start at log-on.\n" >&2; exit 1; }
    else
      schtasks //delete //f //tn PistachioFileshare >/dev/null 2>&1 || true
    fi
  elif command -v crontab >/dev/null 2>&1; then
    others=$(crontab -l 2>/dev/null | grep -v '# pistachio-fileshare$' || true)
    if [ "$1" = yes ]; then
      line="@reboot $(q "$BIN") serve --dir $(q "$DATA") >> $(q "$D/serve.log") 2>&1 # pistachio-fileshare"
      { [ -n "$others" ] && printf '%s\n' "$others"; printf '%s\n' "$line"; } | crontab - \
        || { printf "Couldn't set it to start with the device.\n" >&2; exit 1; }
    elif crontab -l 2>/dev/null | grep -q '# pistachio-fileshare$'; then
      printf '%s\n' "$others" | crontab - 2>/dev/null || true
    fi
  elif [ "$1" = yes ]; then
    printf "This device has no crontab to start it with.\n" >&2
    exit 1
  fi
}
case $ACTION in
  stop) halt ;;
  autostart-on) autostart yes ;;
  autostart-off) autostart no ;;
  start)
    if [ ! -x "$BIN" ] || [ -z "$DATA" ]; then
      printf "File sharing isn't set up here.\n" >&2
      exit 1
    fi
    halt
    if command -v setsid >/dev/null 2>&1; then
      setsid nohup "$BIN" serve --dir "$DATA" >> "$D/serve.log" 2>&1 < /dev/null &
    else
      nohup "$BIN" serve --dir "$DATA" >> "$D/serve.log" 2>&1 < /dev/null &
    fi
    sleep 2
    ;;
  remove)
    halt
    autostart no
    case $DATA in
      ""|"$D"|"$D"/*) ;;
      *) printf 'PISTACHIO_KEPT=%s\n' "$DATA" ;;
    esac
    rm -rf "$D"
    ;;
  *) printf 'Unknown action: %s\n' "$ACTION" >&2; exit 1 ;;
esac
