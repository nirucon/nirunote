#!/bin/sh
# X11 end-to-end checks in a private Xvfb: first frame, memory and idle CPU,
# editing and saving, undo, recovery after a crash, find and replace, the
# Markdown helpers, Preview, links and Back, Quick Open, Outline, the
# read-only viewer with --heading, the scratchpad, settings in the Qt file,
# the clipboard, the unsaved-changes prompt, spelling and its install, the
# notes folder (daily note, links, backlinks, search, tables, pictures,
# export) and the session handoff.
# Usage: tests/xvfb.sh PATH/TO/nirunote [DISPLAY_NUMBER]
set -eu
BIN=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
SB=$(mktemp -d)
PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME="$SB/home" XDG_CONFIG_HOME="$SB/config" XDG_STATE_HOME="$SB/state"
export XDG_CACHE_HOME="$SB/cache" XDG_DATA_HOME="$SB/data" XDG_RUNTIME_DIR="$SB/run"
mkdir -p "$HOME/Documents" "$XDG_CONFIG_HOME" "$XDG_STATE_HOME" "$XDG_CACHE_HOME" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
HERE=$(cd "$(dirname "$0")" && pwd)
cp "$HERE/fixtures/showcase.md" "$HOME/Documents/showcase.md"
D=:${2:-$((70 + $$ % 20))}
Xvfb "$D" -screen 0 1400x900x24 -nolisten tcp >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
ST="$SB/state.json"
fail() { echo "FAIL: $*" >&2; [ -f "$ST" ] && cat "$ST" >&2; exit 1; }
j() {
    python3 -c 'import json,sys
v = json.load(open(sys.argv[1]))[sys.argv[2]]
print(str(v).lower() if isinstance(v, bool) else v)' "$ST" "$1"
}
k() { xdotool key --delay 50 "$@"; sleep 0.4; }
t() { xdotool type --delay 25 -- "$1"; sleep 0.4; }
P=""
start() {
    rm -f "$ST"
    NIRUNOTE_STATE="$ST" NIRUNOTE_TIMING=1 "$BIN" "$@" 2>"$SB/err" &
    P=$!
    PIDS="$PIDS $P"
    n=0
    while [ ! -f "$ST" ]; do sleep 0.05; n=$((n + 1)); [ $n -lt 100 ] || fail "no window"; done
    xdotool mousemove 500 400
    sleep 0.4
}
quit() { k ctrl+q; n=0; while kill -0 "$P" 2>/dev/null; do sleep 0.1; n=$((n + 1)); [ $n -lt 30 ] || fail "did not quit"; done; }
DOC="$HOME/Documents"

# --- Start-up: first frame, memory, idle CPU, window class ----------------
start "$DOC/showcase.md"
ms=$(sed -n 's/.*after \([0-9]*\)\..*/\1/p' "$SB/err")
[ -n "$ms" ] || fail "no first frame"
[ "$ms" -lt 1000 ] || fail "first frame took $ms ms"
rss=$(awk '/VmRSS/ {print $2}' /proc/$P/status)
[ "$rss" -lt 60000 ] || fail "memory $rss kB"
s1=$(awk '{print $14 + $15}' /proc/$P/stat); sleep 3; s2=$(awk '{print $14 + $15}' /proc/$P/stat)
[ $((s2 - s1)) -le 2 ] || fail "idle CPU: $((s2 - s1)) ticks in 3 s"
W=$(xdotool search --class nirunote | head -1)
xprop -id "$W" WM_CLASS | grep -q '"nirunote", "NIRUNOTE"' || fail "WM_CLASS"
[ "$(j modified)" = false ] || fail "opening a file marked it modified"
[ ! -e "$XDG_STATE_HOME/nirunote/recovery.json" ] || fail "recovery written for an unchanged file"
echo "first frame ${ms} ms, ${rss} kB, idle $((s2 - s1)) ticks/3 s"
# Preview and Outline.
k ctrl+shift+e
[ "$(j previewing)" = true ] || fail "Preview"
[ "$(j headings)" -ge 20 ] || fail "headings in the Preview"
k ctrl+shift+e
k ctrl+shift+o
t "Lists"
k Return
[ "$(j overlay)" = "" ] || fail "outline stays open"
line=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["cursor"][0])' "$ST")
grep -n '^## Lists' "$DOC/showcase.md" | grep -q "^$((line + 1)):" || fail "outline jumped to line $line"
k ctrl+plus
grep -q '^font_size=18$' "$XDG_CONFIG_HOME/NIRU/NIRUNOTE.conf" || fail "font size not in NIRUNOTE.conf"
grep -q '^\[General\]$' "$XDG_CONFIG_HOME/NIRU/NIRUNOTE.conf" || fail "not a Qt settings file"
k ctrl+0
quit
grep -q '^geometry=@ByteArray(' "$XDG_CONFIG_HOME/NIRU/NIRUNOTE.conf" || fail "geometry"
grep -q '^\[cursor\]$' "$XDG_CONFIG_HOME/NIRU/NIRUNOTE.conf" || fail "cursor position"
echo "preview, outline, settings ok"

# --- A new note: typing, lists, Save As, undo to the saved state ----------
start --new
t "# Hello world"
k Return
t "- one"
k Return
t "two"
[ "$(j text)" = "$(printf '# Hello world\n- one\n- two')" ] || fail "list continuation"
[ "$(j modified)" = true ] || fail "not modified"
k ctrl+s
case "$(j overlay)" in chooser:Save*) ;; *) fail "no Save As";; esac
t "notes"
k Return
[ -f "$DOC/notes.md" ] || fail "Save As did not write notes.md"
[ "$(cat "$DOC/notes.md")" = "$(printf '# Hello world\n- one\n- two')" ] || fail "saved text"
[ "$(j modified)" = false ] || fail "modified after save"
[ "$(j title)" = notes.md ] || fail "title"
t " x"
sleep 2.6
grep -q '"text"' "$XDG_STATE_HOME/nirunote/recovery.json" || fail "no recovery snapshot"
k ctrl+z
[ "$(j modified)" = false ] || fail "undo to the saved text"
[ ! -e "$XDG_STATE_HOME/nirunote/recovery.json" ] || fail "recovery kept after undo"
k ctrl+shift+z
[ "$(j modified)" = true ] || fail "redo"
k ctrl+z
# Find and replace: Tab through the bar to All.
k ctrl+h
t "two"
k Tab
t "2"
k Tab Tab Tab Tab Tab Tab Return
case "$(j text)" in *"- 2"*) ;; *) fail "replace all";; esac
k Escape
[ "$(j find)" = false ] || fail "Esc closes the find bar"
k ctrl+End
k Return Return
k ctrl+b
t "b"
k End Return
k ctrl+shift+8
t "item"
case "$(j text)" in *"**b**"*"- item"*) ;; *) fail "Markdown helpers";; esac
k ctrl+s
[ "$(j modified)" = false ] || fail "save"
# The clipboard, both ways.
if command -v xclip >/dev/null 2>&1; then
    k ctrl+a ctrl+c
    [ "$(xclip -o -selection clipboard)" = "$(cat "$DOC/notes.md")" ] || fail "copy"
    printf 'pasted text' | xclip -loops 1 -selection clipboard
    k ctrl+End
    k ctrl+v
    case "$(j text)" in *"pasted text") ;; *) fail "paste";; esac
    k ctrl+z
    echo "clipboard ok"
fi
# Quick Open.
k ctrl+p
t "showcase"
k Return
[ "$(j title)" = showcase.md ] || fail "quick open"
# An external change reloads an unmodified file.
printf '# Changed outside\n' > "$DOC/showcase.md"
sleep 0.8
[ "$(j text)" = "# Changed outside" ] || fail "external reload"
cp "$HERE/fixtures/showcase.md" "$DOC/showcase.md"
sleep 0.6
# The unsaved prompt: Cancel keeps the window, Don't Save backs the text up.
t "zzz"
k ctrl+q
[ "$(j overlay)" = "form:Unsaved changes" ] || fail "no unsaved prompt"
k Escape
kill -0 "$P" || fail "Cancel closed the window"
k ctrl+q
k Left Return
n=0; while kill -0 "$P" 2>/dev/null; do sleep 0.1; n=$((n + 1)); [ $n -lt 30 ] || fail "Don't Save"; done
grep -q zzz "$XDG_STATE_HOME/nirunote/recovery-discarded.json" || fail "discarded text not kept"
echo "editing, saving, find, clipboard, quick open, prompts ok"

# --- Crash recovery: kill -9, Restore ---------------------------------------
start "$DOC/notes.md"
k ctrl+End
t " unsaved"
sleep 2.6
kill -9 "$P"
sleep 0.3
start "$DOC/notes.md"
[ "$(j overlay)" = "form:Recover unsaved text" ] || fail "no recovery prompt"
k Return
case "$(j text)" in *" unsaved") ;; *) fail "not restored";; esac
case "$(j status_left)" in *RECOVERED*) ;; *) fail "RECOVERED missing";; esac
grep -q unsaved "$DOC/notes.md" && fail "restore wrote the file"
k ctrl+s
quit
grep -q unsaved "$DOC/notes.md" || fail "save after restore"
echo "recovery ok"

# --- Links and Back in the Preview -------------------------------------------
printf '# A\n\nGo to [b](b.md).\n' > "$DOC/a.md"
printf '# B\n\nBack.\n' > "$DOC/b.md"
start "$DOC/a.md" --preview
k Tab Return
[ "$(j title)" = b.md ] || fail "link"
k alt+Left
[ "$(j title)" = a.md ] || fail "Back"
quit
echo "links ok"

# --- The read-only viewer at a heading, and the scratchpad -------------------
start "$DOC/showcase.md" --read-only --heading "Lists"
[ "$(j read_only)" = true ] && [ "$(j previewing)" = true ] || fail "viewer"
[ "$(j preview_scroll)" -gt 0 ] || fail "--heading"
W=$(xdotool search --class nirunote | head -1)
xprop -id "$W" _NET_WM_NAME | grep -q 'read-only' || fail "viewer title"
k ctrl+s
[ "$(j status_right)" = "Read-only viewer: saving is off" ] || fail "viewer saved"
k ctrl+shift+e
t "nope"
cmp -s "$DOC/showcase.md" "$HERE/fixtures/showcase.md" || fail "viewer changed the file"
[ "$(j modified)" = false ] || fail "viewer edited"
quit
start --scratchpad
[ "$(j path)" = "$XDG_STATE_HOME/nirunote/scratchpad.md" ] || fail "scratchpad path"
t "scratch note"
k ctrl+s
[ "$(cat "$XDG_STATE_HOME/nirunote/scratchpad.md")" = "scratch note" ] || fail "scratchpad save"
quit
echo "viewer and scratchpad ok"

# --- Spelling: a missing dictionary is offered, the install goes through
# pkexec (a stand-in here), then a tiny real dictionary checks and suggests.
mkdir -p "$SB/bin" "$SB/sys"
printf 'ID=debian\n' > "$SB/os-release"
cat > "$SB/bin/pkexec" <<H
#!/bin/sh
echo "\$*" > "$SB/pkexec.args"
printf 'SET UTF-8\n' > "$SB/sys/sv_SE.aff"
printf '2\nhej\nwrong\n' > "$SB/sys/sv_SE.dic"
H
chmod +x "$SB/bin/pkexec"
export PATH="$SB/bin:$PATH" NIRUNOTE_SYSTEM_DICTS="$SB/sys" NIRUNOTE_OS_RELEASE="$SB/os-release"
start --new
[ "$(j spell)" = "Spelling: Swedish not installed, click to install" ] || fail "missing dictionary status"
k ctrl+shift+p
t "Install Swedish"
k Return
[ "$(j overlay)" = "form:Swedish spell checking" ] || fail "no install offer"
k Return
sleep 1
grep -q 'apt-get install -y hunspell hunspell-sv' "$SB/pkexec.args" || fail "pkexec args: $(cat "$SB/pkexec.args")"
[ "$(j spell)" = "Spelling: sv (auto)" ] || fail "spelling after install"
t "Hej wrongg"
sleep 0.8
k Left Left shift+F10 Down Return
[ "$(j text)" = "Hej wrong" ] || fail "spelling suggestion"
"$BIN" --spell-status | grep -q "^sv_SE" || fail "--spell-status"
printf 'hej wrongg\n' > "$SB/check.md"
[ "$("$BIN" --check-spelling "$SB/check.md" 2>/dev/null)" = "1: wrongg" ] || fail "--check-spelling"
k ctrl+q
k Left Return
echo "spelling ok"

# --- The notes folder: today's note, [[links]], backlinks, search,
# tables, a pasted picture and export. -------------------------------------
NOTES="$HOME/Notes"
start --daily
today=$(date +%F)
[ "$(j path)" = "$NOTES/Daily/$today.md" ] || fail "daily note $(j path)"
[ -f "$NOTES/Templates/Meeting.md" ] || fail "templates not made"
k ctrl+End
t "Plan: [["
[ "$(j overlay)" = "picker:Link to a note" ] || fail "no link picker"
t "Kitchen plan"
k Return
case "$(j text)" in *"Plan: [[Kitchen plan]]"*) ;; *) fail "wiki link not inserted";; esac
k ctrl+s
k Left Left
k ctrl+Return
[ "$(j path)" = "$NOTES/Kitchen plan.md" ] || fail "following a new link $(j path)"
t "budget #home"
k ctrl+s
k ctrl+shift+b
sleep 0.6
case "$(j picker_items)" in *"Daily/$today"*) ;; *) fail "backlinks: $(j picker_items)";; esac
k Escape
k ctrl+alt+f
t "budget"
sleep 0.8
case "$(j picker_items)" in *"Kitchen plan:3"*) ;; *) fail "search: $(j picker_items)";; esac
k Escape
# A table: insert, Tab between cells (a new row at the end), align.
k ctrl+End Return
k ctrl+alt+t
t "Item"
k Tab
t "Cost"
k Tab Tab Tab Tab Tab
t "Oven"
k Tab
t "900"
k Tab Tab
case "$(j text)" in *"| Item | Cost "*"| Oven | 900 "*) ;; *) fail "table: $(j text)";; esac
k ctrl+s
if command -v xclip >/dev/null 2>&1; then
    python3 -c 'import zlib,struct,sys
def c(t,d): return struct.pack(">I",len(d))+t+d+struct.pack(">I",zlib.crc32(t+d))
open(sys.argv[1],"wb").write(b"\x89PNG\r\n\x1a\n"+c(b"IHDR",struct.pack(">IIBBBBB",2,2,8,2,0,0,0))+c(b"IDAT",zlib.compress(b"\0"+b"\xff\0\0"*2+b"\0"+b"\0\0\xff"*2))+c(b"IEND",b""))' "$SB/pic.png"
    xclip -loops 3 -selection clipboard -t image/png -i "$SB/pic.png"
    k ctrl+End Return
    k ctrl+v
    sleep 0.5
    case "$(j text)" in *"![](Kitchen%20plan.assets/pasted-"*".png)") ;; *) fail "pasted picture: $(j text)";; esac
    ls "$NOTES/Kitchen plan.assets/"pasted-*.png >/dev/null || fail "picture not saved"
    k ctrl+s
    echo "pasted picture ok"
fi
k ctrl+shift+p
t "Export as HTML"
k Return
case "$(j overlay)" in chooser:Export*) ;; *) fail "no export chooser";; esac
k Return
sleep 1
grep -q '>Oven<' "$NOTES/Kitchen plan.html" || fail "HTML export"
quit
"$BIN" --export pdf "$NOTES/Kitchen plan.md" >/dev/null || fail "PDF export"
head -c 5 "$NOTES/Kitchen plan.pdf" | grep -q '%PDF-' || fail "not a PDF"
"$BIN" --export docx "$NOTES/Kitchen plan.md" -o "$SB/k.docx" >/dev/null || fail "DOCX export"
python3 -c 'import zipfile,sys; z=zipfile.ZipFile(sys.argv[1]); assert z.testzip() is None; assert b"Oven" in z.read("word/document.xml")' "$SB/k.docx" || fail "DOCX"
echo "notes folder, links, search, tables, export ok"

# --- Session handoff (NIRULINK): the dump names the note and the cursor;
# a window started with that state opens the note at the same place. -----
start "$DOC/showcase.md"
k ctrl+Home Down Down Down Down End
cur=$(j cursor)
python3 - "$XDG_RUNTIME_DIR/nirulink/app/$P.sock" >"$SB/handoff.json" <<'PY'
import json, socket, struct, sys
s = socket.socket(socket.AF_UNIX); s.settimeout(2); s.connect(sys.argv[1])
b = json.dumps({"op": "handoff.dump", "v": 1}).encode(); s.sendall(struct.pack(">I", len(b)) + b)
d = b""
while len(d) < 4 or len(d) < 4 + struct.unpack(">I", d[:4])[0]:
    c = s.recv(65536)
    if not c: break
    d += c
print(json.dumps(json.loads(d[4:])))
PY
python3 - "$SB/handoff.json" "$cur" <<'PY' || fail "handoff dump: $(cat "$SB/handoff.json")"
import json, sys
d = json.load(open(sys.argv[1])); st = d["windows"][0]["state"]
assert d["app"] == "nirunote", d
assert st["path"] == "~/Documents/showcase.md", st
assert str([st["line"], st["col"]]) == sys.argv[2], (st, sys.argv[2])
assert d["paths"] == [{"path": "~/Documents/showcase.md"}], d
PY
quit
mkdir -p "$XDG_RUNTIME_DIR/nirulink/in"; chmod 700 "$XDG_RUNTIME_DIR/nirulink/in"
python3 - "$SB/handoff.json" "$XDG_RUNTIME_DIR/nirulink/in/note.json" <<'PY'
import json, os, sys, time
st = json.load(open(sys.argv[1]))["windows"][0]["state"]
fd = os.open(sys.argv[2], os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
os.write(fd, json.dumps({"v": 1, "source": "void3", "created": int(time.time()), "options": {},
    "files": {}, "apps": [{"app": "nirunote", "state": st}]}).encode())
os.close(fd)
PY
export NIRULINK_RESTORE="$XDG_RUNTIME_DIR/nirulink/in/note.json"
start --new
unset NIRULINK_RESTORE
[ "$(j path)" = "$DOC/showcase.md" ] || fail "handoff opened $(j path)"
[ "$(j cursor)" = "$cur" ] || fail "handoff cursor $(j cursor), wanted $cur"
[ ! -e "$XDG_RUNTIME_DIR/nirulink/in/note.json" ] || fail "restore file not used up"
quit
echo "session handoff ok"
echo "PASS"
