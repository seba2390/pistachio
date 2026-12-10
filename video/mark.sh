#!/bin/sh
# Logs a click: mark.sh <label> <x> <y>. Appends "<epoch> <label> <x> <y>" to $MARKERS (default work/markers.txt).
perl -MTime::HiRes=time -e 'printf "%.3f %s\n", time, join(" ",@ARGV)' "$@" >> "${MARKERS:-work/markers.txt}"
