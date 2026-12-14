#!/bin/sh
# PocketBook BG Store launcher. The firmware lists this script in the Applications menu.
#
# The store cannot safely replace its own program while it runs (the reader's storage is
# usually FAT32), so a self-update is downloaded as bgstore/bgstore.new and swapped in here,
# just before the program starts.
DIR="$(dirname "$0")/bgstore"
[ -d "$DIR" ] || DIR=/mnt/ext1/applications/bgstore
if [ -f "$DIR/bgstore.new" ]; then
    mv -f "$DIR/bgstore.new" "$DIR/bgstore"
fi
chmod +x "$DIR/bgstore" 2>/dev/null
exec "$DIR/bgstore" "$@"
