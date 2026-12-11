# Installs and starts Pistachio's file server for shared projects (POSIX sh: Linux, macOS, and
# Windows hosts whose SSH shell is Git Bash), without prompts or root.
#
# Arguments: <version> <owner key> <data folder> <autostart: yes|no> <largest file, bytes>
# <days deleted files are kept> (the last two may be empty: unchanged). The program goes into
# ~/.pistachio/fileshare:
#   bin/pistachio-fileshare   the server, from the GitHub release of <version> (SHA-256
#                             checked), or bin/pistachio-fileshare.upload when the app sent one
#   data-dir                  the data folder: its projects and key (see the server's docs);
#                             empty <data folder> keeps it, else ~/.pistachio/fileshare/data
#   serve.log                 what it says
# It is started in the background, and with autostart again when the device starts (a crontab
# @reboot line; on Windows a scheduled task at log-on), if that can be set up without root.
#
# Progress lines start with PISTACHIO_STEP=; then PISTACHIO_FILESHARE=<JSON from `init`>,
# PISTACHIO_AUTOSTART=yes|no and PISTACHIO_RUNNING=yes|no.
set -eu
VERSION=$1
OWNER=$2
DATA=$3
WANT_AUTOSTART=$4
MAX_FILE=$5
TRASH_DAYS=$6
D=$HOME/.pistachio/fileshare
REPO=https://github.com/seba2390/pistachio
step() { printf 'PISTACHIO_STEP=%s\n' "$1"; }
die() { printf '%s\n' "$1" >&2; exit 1; }
fetch() {
  if command -v curl >/dev/null 2>&1; then curl -fsSL --retry 2 "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then wget -q "$1" -O "$2"
  else die "Neither curl nor wget is installed on this machine."
  fi
}

case $(uname -s) in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  MINGW*|MSYS*|CYGWIN*) os=windows ;;
  *) die "Pistachio's file sharing doesn't run on $(uname -s) yet." ;;
esac
case $(uname -m) in
  x86_64|amd64) arch=x86_64 ;;
  arm64|aarch64) arch=arm64 ;;
  *) die "Pistachio's file sharing doesn't run on $(uname -m) processors yet." ;;
esac
EXE=
[ "$os" = windows ] && EXE=.exe
BIN=$D/bin/pistachio-fileshare$EXE
mkdir -p "$D/bin"
OLD_DATA=
[ -f "$D/data-dir" ] && OLD_DATA=$(cat "$D/data-dir")
[ -n "$DATA" ] || DATA=${OLD_DATA:-$D/data}
case $DATA in
  "~") DATA=$HOME ;;
  "~/"*) DATA=$HOME/${DATA#"~/"} ;;
  /*) ;;
  [A-Za-z]:*) DATA=$(cygpath -u "$DATA" 2>/dev/null || printf '%s' "$DATA") ;;
  *) DATA=$HOME/$DATA ;;
esac
DATA=${DATA%/}
mkdir -p "$DATA" || die "Couldn't make the folder $DATA."
printf '%s\n' "$DATA" > "$D/data-dir"
# Set when a new program is put in place: a running server is started again with it.
RESTART=0

if [ -f "$D/bin/pistachio-fileshare.upload" ]; then
  step "Installing file sharing"
  chmod 755 "$D/bin/pistachio-fileshare.upload"
  rm -f "$BIN.old"
  [ -f "$BIN" ] && mv "$BIN" "$BIN.old"
  mv "$D/bin/pistachio-fileshare.upload" "$BIN"
  RESTART=1
elif [ ! -x "$BIN" ] || [ "$("$BIN" version 2>/dev/null)" != "$VERSION" ]; then
  name=pistachio-fileshare-$os-$arch.tar.gz
  base=$REPO/releases/download/v$VERSION
  t=$(mktemp -d "${TMPDIR:-/tmp}/pistachio-fileshare.XXXXXX")
  trap 'rm -rf "$t"' EXIT
  step "Downloading file sharing"
  fetch "$base/$name" "$t/$name" || die "Couldn't download $name from Pistachio's release $VERSION."
  fetch "$base/$name.sha256" "$t/$name.sha256" || die "Couldn't download the checksum of $name."
  step "Verifying file sharing"
  want=$(cut -d' ' -f1 < "$t/$name.sha256")
  if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$t/$name" | cut -d' ' -f1)
  elif command -v shasum >/dev/null 2>&1; then got=$(shasum -a 256 "$t/$name" | cut -d' ' -f1)
  else die "Neither sha256sum nor shasum is installed, so the download can't be checked."
  fi
  [ "$got" = "$want" ] || die "The download is damaged (checksum mismatch)."
  step "Unpacking file sharing"
  tar -xzf "$t/$name" -C "$t"
  rm -f "$BIN.old"
  [ -f "$BIN" ] && mv "$BIN" "$BIN.old"
  mv "$t/pistachio-fileshare$EXE" "$BIN"
  chmod 755 "$BIN"
  RESTART=1
fi
rm -f "$BIN.old" 2>/dev/null || true

step "Setting up file sharing"
set -- init --dir "$DATA" --owner "$OWNER"
[ -n "$MAX_FILE" ] && set -- "$@" --max-file "$MAX_FILE"
[ -n "$TRASH_DAYS" ] && set -- "$@" --trash-days "$TRASH_DAYS"
INIT=$("$BIN" "$@")
printf 'PISTACHIO_FILESHARE=%s\n' "$INIT"
# New limits or another folder: the server starts again with them.
case $INIT in *'"changed":true'*) RESTART=1 ;; esac
[ -n "$OLD_DATA" ] && [ "$OLD_DATA" != "$DATA" ] && RESTART=1

step "Starting file sharing"
running() { "$BIN" status --dir "$DATA" 2>/dev/null | grep -q '"running":true'; }
if [ $RESTART = 0 ] && running; then :; else
  if [ "$os" = windows ]; then taskkill //f //im pistachio-fileshare.exe >/dev/null 2>&1 || true
  else pkill -f "$BIN serve" 2>/dev/null || true
  fi
  sleep 1
  if command -v setsid >/dev/null 2>&1; then
    setsid nohup "$BIN" serve --dir "$DATA" >> "$D/serve.log" 2>&1 < /dev/null &
  else
    nohup "$BIN" serve --dir "$DATA" >> "$D/serve.log" 2>&1 < /dev/null &
  fi
fi

q() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
AUTOSTART=no
# Tests set PISTACHIO_FILESHARE_NO_AUTOSTART: the crontab is the user's, whatever $HOME is.
if [ -n "${PISTACHIO_FILESHARE_NO_AUTOSTART:-}" ]; then :
elif [ "$os" = windows ]; then
  if [ "$WANT_AUTOSTART" = yes ]; then
    win_bin=$(cygpath -w "$BIN" 2>/dev/null || printf '%s' "$BIN")
    win_data=$(cygpath -w "$DATA" 2>/dev/null || printf '%s' "$DATA")
    if schtasks //create //f //tn PistachioFileshare //sc onlogon \
         //tr "\"$win_bin\" serve --dir \"$win_data\"" >/dev/null 2>&1; then
      AUTOSTART=yes
    fi
  else
    schtasks //delete //f //tn PistachioFileshare >/dev/null 2>&1 || true
  fi
elif command -v crontab >/dev/null 2>&1; then
  others=$(crontab -l 2>/dev/null | grep -v '# pistachio-fileshare$' || true)
  if [ "$WANT_AUTOSTART" = yes ]; then
    line="@reboot $(q "$BIN") serve --dir $(q "$DATA") >> $(q "$D/serve.log") 2>&1 # pistachio-fileshare"
    { [ -n "$others" ] && printf '%s\n' "$others"; printf '%s\n' "$line"; } \
      | crontab - 2>/dev/null && AUTOSTART=yes
  elif crontab -l 2>/dev/null | grep -q '# pistachio-fileshare$'; then
    printf '%s\n' "$others" | crontab - 2>/dev/null || true
  fi
fi
printf 'PISTACHIO_AUTOSTART=%s\n' "$AUTOSTART"

i=0
while [ $i -lt 20 ]; do
  if running; then printf 'PISTACHIO_RUNNING=yes\n'; exit 0; fi
  sleep 1
  i=$((i + 1))
done
printf 'PISTACHIO_RUNNING=no\n'
tail -n 5 "$D/serve.log" >&2 2>/dev/null || true
