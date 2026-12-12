# Pistachio product videos: how to make them

The handover for the next agent. It covers how the Pistachio YouTube demo videos are made, what the
user wants, and the tools in this folder (`video/`). Nothing here is committed. Ask before
committing it.

## The user's preferences (most important)

- **Quality bar:** "very professional and tasteful". Every video has a title card, an animated
  cursor, camera zooms, captions, music and an end card. The user liked video 1 ("almost completely
  perfect").
- **No idle time on screen, ever.** Never click and then wait many seconds before the next action,
  on camera or in the edit. Pauses are kept only to let a viewer read something (about 1–3 s).
  Every click must visibly happen before a cut.
- **A moving cursor is required.** Background clicks (`app_*` tools) don't move the real cursor,
  so the recorder hides it and `build.py` draws an eased, gliding macOS arrow with a green click
  ring from the logged click positions.
- **Wording:**
  - Say "your own device", not "your own Mac", in titles (macOS, Linux and Windows are all
    supported).
  - Captions may say "this Mac" when they describe what is shown on screen.
- **End card:** icon, "Pistachio", "Free and open source · macOS, Linux and Windows", and only the
  link `https://seba2390.github.io/pistachio/`. No install command: brew is Mac-only, and it
  overflowed its box.
- **Music:** the user likes it, but wants it about 20 % quieter than the first mix, with the
  click sounds kept at their level. `music.py` now does `music * 0.8 + sfx`, with the level set
  from the uncut mix.
- **Work independently.** Finish the video, then let the user critique it. Keep messages to the
  user short ("too much text"). Say clearly when you are done using their Mac.
- **Long waits (downloads, generation):** watch the app's own screen for the finished state, or a
  disk-size check that stops when the size stops growing. Never use a guessed size threshold:
  once it idled 2.5 minutes after a download had finished. In the edit, long waits become
  time-lapses with a "N× speed" chip.
- **Privacy: mask, don't blur.** The user rejected blurred video 3 ("all of the blurring is
  completely off"). Run a build with the **text mask** (see "Text mask" below), so host names,
  users, IPs, home paths and SSH config entries show generic stand-ins in the recording itself,
  and the edit needs no blur at all.
  - Use a separate demo profile, never the user's real one.
  - Don't open test windows while the user is working, unless they said you may use the Mac.

## Video list (the planned channel)

1. **Your own AI, on your own device.** Scan hardware → suggested models → download
   MiniCPM5-2B → new chat with web search → weather question. **Done:**
   `~/Downloads/pistachio-video1-local-ai.mp4`, 61 s.
2. **Pictures, made on your own device.** Settings → Image generation → Scan local hardware →
   download the suggested FLUX.2 [klein] 4B (5.3 GB) → Settings → Tools → turn `generate_image`
   on (the user insisted this step is shown) → new chat → "Make a picture of a cozy wooden cabin
   in a snowy pine forest at dusk, with warm light glowing in the windows" → the preview sharpens
   over 4 steps → the real PNG grows to fill the frame → end card. **Status at handover:** the
   recording and edit script are done (`video/video2/build.py`). A render was running; if
   `final.mp4` is missing, re-render (see "Render" below) and deliver it as
   `~/Downloads/pistachio-video2-image-generation.mp4`.
3. Agent builds an app (Code mode).
4. **Your own AI, on your own server** (video 3 in the file names). Settings → SSH connections →
   add the DGX Spark → pi & models → Add models → Locally hosted → Another device → DGX Spark →
   Deploy new model → scan → suggested Qwen4-35B-A3B (28.7 GB) as a 44× time-lapse → a Code
   session on the Spark: "Hey, how are you doing?", then a particle-galaxy `index.html` → the page
   in Safari → end card. **Done:** `~/Downloads/pistachio-video3-ssh-server.mp4`, about 98 s,
   recorded with the text mask (generic names, no blur). Scripts in `video/video3/`; see
   "Remote (SSH) videos" below for what was learned.
5. Voice / speech to text.
6. Chat with documents.
7. Build together (shared projects).
8. A 30 s trailer.

## Workflow, step by step

### 1. Demo profile, not the user's real one

```bash
D=$HOME/.pi/agent-demo            # check it doesn't exist first; delete it at the end
mkdir -p $D/pistachio
cat > $D/pistachio/settings.json <<'EOF'
{"theme":"dark","code_colors":"pistachio","working_indicator":"shimmer-chase","reopen_last_session":false,
 "background_notifications":false,"request_attention":false,"check_for_updates":false,"keep_log":true,
 "last_run_version":"0.7.5","auto_names":false,"start_mode":"chat"}
EOF
cd <scratch>/home && PI_CODING_AGENT_DIR=$D nohup /Applications/Pistachio.app/Contents/MacOS/pistachio > app.log 2>&1 &
```

- Put the profile under `~/.pi/…`, not under /private/tmp. Download dialogs print the full path,
  and a scratch path looks ugly; `~/.pi/agent-demo` still shows the username, so blur it.
- Restart the app before a take. After a restart only "General" is expanded in Settings, so the
  rows sit where you expect: Tools is visible, and pi & models is collapsed.
- The text size key in settings.json: `"large"` is the default size.
- Prerequisites that are not part of the story (for video 2, the chat model) are installed
  **before** recording, using the same clicks.
- Rehearse once without recording, but **don't trigger state you want to film**. A hardware
  scan's result persists, for example, so rehearse a scan only if the take will show it again.

### Text mask: generic names in the app itself (a dev switch)

Two environment variables, both off unless set:

- `PISTACHIO_TEXT_MASK=<file>`: every piece of text the app draws goes through a replacement list
  first. This covers labels, input fields, the `~/.ssh/config` list, paths, session names and the
  agent's replies. The file has one `from<TAB>to` pair per line. **Each pair must have the same
  byte length** (plain ASCII): GPUI keeps byte offsets into the text for carets, selections and
  font runs, so a different length would misplace them. Pairs of different lengths are ignored.
  Longer strings are replaced first, so specific entries win over short fallbacks such as a
  company name on its own.
  The hook is `demo_text_mask` in `vendor/gpui-pre-apple/src/text_system.rs` (`layout_line`).
  Only the displayed text changes; the app still connects to the real host.
- `PISTACHIO_DEMO_START_DIR=<path on the host>`: the remote "Open a folder" dialog starts here
  when the host has no recent folders, instead of the home folder. For example `~/spark-demo`,
  so the home folder's listing never appears (`crates/app/src/hosts/ui/connect.rs`).

The user's real mask is `~/.config/pistachio-video/text-mask.tsv`. It is **outside the repo on
purpose**: it holds the real host names, users and IPs, and the repository is public. It maps
every `~/.ssh/config` host, HostName and User, the Spark's home folder names, and the user's
names. **Truncated text** is laid out after it's cut: a sidebar row shows `my-long-folder-na…`,
which a pair for the full name never matches. Add pairs for the visible prefixes too (several
lengths, longest first wins). Add a line when a new private string shows up; check lengths with
`awk -F'\t' 'length($1)!=length($2)' text-mask.tsv` (it prints nothing when all is well).

Run it with a build that has the hook (v0.7.5 has it only on the branch with this switch, until
that's merged and released):

```bash
PI_CODING_AGENT_DIR=$HOME/.pi/agent-demo PISTACHIO_TEXT_MASK=$HOME/.config/pistachio-video/text-mask.tsv \
  PISTACHIO_DEMO_START_DIR='~/spark-demo' nohup target/release/pistachio > app.log 2>&1 &
```

A quick release build skips LTO: `CARGO_PROFILE_RELEASE_LTO=false
CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build --release -p pistachio`. Build in a
`git worktree` with its own `target/`, so the user's checkout and its release binary are left
alone. Before recording, take one screenshot of a dialog that shows a host and check the stand-ins.

Computer use can't target a bare binary. Copy `/Applications/Pistachio.app` to the scratchpad,
replace `Contents/MacOS/pistachio` with the patched build, re-sign it with
`codesign --force --deep -s -`, and start that bundle's binary with the variables above.

### 2. Recording

- `winrec/winrec <fps> <windowID> <out.mp4>` is a ScreenCaptureKit window recorder. The cursor is
  hidden. It writes `<out>.start` with the epoch of the first frame; stop it with SIGINT.
  Rebuild it with `swiftc winrec.swift -o winrec` if needed.
  - Get the window ID from `app_list_windows` for `dev.pistachio.app`.
  - The window is about 1320×778–784 points, recorded at 2× (2640×1556 or ×1568). Check with
    ffprobe and set `SW, SH` in build.py.
- `mark.sh <label> <x> <y>` appends `epoch label x y` to `$MARKERS` (default `work/markers.txt`).
  Log one before every click, with the click's window-point coordinates (the `app_screenshot`
  frame).
- `tools/` holds small Swift helpers; build each with `swiftc <name>.swift -o <name>`:
  `wins2 <owner>` lists a program's windows (id, position, size, title), `ocr <png>…` prints the
  text Vision finds in each image, and `ocrbox` prints it with bounding boxes.
- `video3/diffscan.py <mp4> <threshold>` prints the times where the picture changes, which with
  the markers gives each click's frame.
- Drive the app with `app_batch`:
  - Click by coordinate or `element_index`.
  - Use small `zoom` actions as short waits; `app_batch` has no wait action.
  - `type` sets the whole field at once. That's fine: build.py animates the typing.
- Full-screen control (`request_full_control`) needs the user to approve, and fails when they're
  away. Prefer `app_*` tools.
- Known quirks:
  - The model menu in an empty profile doesn't open. Add models via Settings → pi & models →
    Add models….
  - Clicking a generated picture with background tools only selects it; the viewer does not open.
    Video 2 ends with an edit-made reveal of the real PNG instead.
  - Settings sidebar rows answer to coordinate clicks; AX may report "ineffective" even when it
    worked. Take a screenshot to confirm.

### 3. Find exact event times

- Frame-difference scan: ffmpeg → `fps=10,scale=264:-1,format=gray` raw → numpy mean absolute
  difference per frame → runs above 0.15. These give the visible click times (marker time plus
  about 0.3–0.5 s).
- Make contact sheets with ffmpeg `tile` to understand the phases (download, generation steps,
  scroll).
- For typing: diff an empty-field frame against the typed frame to find the text line's rows and
  columns (`TY0, TY1, TX0, TX1`) and `EMPTY_T, FULL_T`.

### 4. The edit (`build.py`, one per video)

The pipeline is Python with OpenCV, numpy and scipy, in a venv:
`python3 -m venv v && v/bin/pip install opencv-python-headless numpy pillow scipy`. Assets are
SVG rendered with `rsvg-convert`, using the fonts "System Font" and "Menlo". This ffmpeg has no
drawtext. Raw BGR frames are piped into ffmpeg (libx264, crf 16, 1920×1080, 30 fps).

What a video's build.py defines:

- **Timeline `P`:**
  - `play(a, b, rate)` plays a source range.
  - `hold(t, dur)` freezes one frame. Use holds for idle stretches: fast-forwarding a blinking
    caret flickers.
  - `click_shot(c, after)` plays 0.75 s around a click, then holds; `after` is the output time to
    the next click (about 1.2–1.6 s, longer where text must be read).
  - `("type", dur)` reveals the typed text letter group by letter group, with a drawn caret, over
    the field background.
  - Time-lapses use a high rate and a chip.
  - Jumps between takes or stretches are invisible when both frames show the same screen.
- **`CLICKS`:** (source time of the visible change, x, y in window points) drive the cursor glide
  (eased, a slight arc, arriving 0.16 s early), the press and the ring.
- **`CAM`:** keyframes (anchor source time, output offset, scale, window point, transition
  seconds). Zoom to 1.2–1.6 on dialogs and the area being used, back to 1.0 before the cursor
  travels far. The focus is clamped inside the window.
- **Captions `caps`:**
  - One short line per step, as a lower-third pill. A caption goes at the top (`top=True`) when
    the camera is on the message box.
  - Chips (top right) say "N× speed" during time-lapses.
- **Blur:** regions with the username or path, per source time, detected per frame when they move.
- **Cards:**
  - The intro has the icon, title and subtitle sliding up in turn (about 4.2 s, crossfading into
    the app).
  - The outro is described in the preferences above.
  - The film fades in from and out to black.
- **Window look:** the window sits on a dark green radial-gradient stage with a soft shadow and
  rounded corners. The screen-recording pill at the window's top-left is covered by painted
  traffic lights (`cover_lights`).
- The script writes `work/video.mp4` and `work/events.json` (click and key times, duration) for
  the music.

Render (about 2–3 minutes): `v/bin/python build.py`, then `v/bin/python music.py`, then

```bash
ffmpeg -y -i work/video.mp4 -i work/music.wav -map 0:v -map 1:a -c:v copy -af volume=3.2dB \
  -ar 48000 -c:a aac -b:a 192k -movflags +faststart -shortest work/final.mp4
```

`v/bin/python build.py plan` prints the output time of each click and the length of the app
section without rendering.

Review before delivering:

- Contact sheet of about 24 frames.
- Full-resolution crops of the typing, the cursor and the blurred areas.
- Check that captions don't cover what the viewer must see, and that no idle stretches remain.

**OCR privacy check (only as a spot check now).** With the text mask there is nothing to blur,
and the user found the full every-frame OCR far too slow. OCR a contact sheet's frames, not all
of them. What follows is how blur leaks were found in the blurred cut of video 3. A tiny Swift tool using Vision
(`VNRecognizeTextRequest`, accurate, no language correction) prints every text line of a list of
PNGs. Extract every frame of the final video (`fps=30`), OCR them all (about 10 minutes for
95 s), and grep for host names, IP prefixes, `/home/`, `/Users/`, the user name, ports and folder
names. Blur rectangles measured on a still frame miss dialogs while they **open and close**
(they scale and move for about 0.3 s) and titles shown for a single frame (the Models dialog
briefly titles a new connection with its address). Contact sheets never caught these; OCR did.
Give opening/closing dialogs a large blur, or cut the frame out of the timeline.

### Remote (SSH) videos

- **Clicking.** Background `app_*` clicks don't reach GPUI rows without an AX role: the hosts
  from `~/.ssh/config` in Add SSH connection, the device rows under Another device, and the menu
  of the center "New session ▾" button. Use full-screen control (`computer_batch`) for those.
  The window sat at (16, 30) points, and screen click = ((x + 16) / 0.99, (y + 30) / 0.99) for a
  window point (x, y). Call `app_release` before `computer_batch`.
- **Add the host via "Custom connection…"** (Name + Host typed as the `~/.ssh/config` alias). Its
  host field shows the alias, and the From ~/.ssh/config list shows every host, user and IP: the
  text mask turns them all into stand-ins.
- **The folder dialog** starts at `recent_folders[0]` of the host in the demo profile's
  `pistachio/hosts.json`. Set it to an empty demo folder (`~/spark-demo`) so the home listing
  never appears. A brand-new host has no recent folders, so set `PISTACHIO_DEMO_START_DIR`.
- **Where the host's address shows:** Another device's row ("SSH · <host>") and its address
  placeholder (example IPs), the device page ("On <host>", "…like <host>:8888"), the deploy
  confirmation ("pi reaches it at <host>"), Connected models ("<host>:<port>"), the session header
  and the "What should we build?" line (`<host>:/home/<user>/…`). The sidebar lists the host's
  other sessions. Put every such string in the mask file.
- **Greet first.** Send "Hey, how are you doing?" before the real prompt so the live tokens/s
  counter at the top is running when the work starts.
- **Thinking:** expanding a thinking block auto-scrolls, so its header leaves the screen. Scroll
  up about 60 before clicking it to collapse.
- **maxTokens.** With high thinking, Qwen 4 hit the 8192 output-token limit in the middle of a
  `write` ("Tool call write was not executed…"). Raise `maxTokens` in the demo profile's
  `models.json` (16384 worked) before the take. This is probably worth fixing in the product's
  default for deployed models.
- **Remote leftovers to clean up:** sessions are stored on the host in `~/.pi/agent/sessions/`,
  Pistachio syncs the model config into `~/.pistachio/agent/models.json` (back up and restore
  it), and deployed models live under `~/.pistachio/local-models/` (`models/<id>`,
  `setups.json`, `logs/<port>.log`, `run/<port>.pid`). Stop the server via its pid file and
  leave any other setup there alone.
- **Showing the result:** `scp` the file back, check it for external URLs, open it in Safari,
  record that window with winrec (`wins2 Safari` lists the window id), and crop Safari's toolbar
  and bookmarks bar (personal) in the edit (content starts at about y 238 of a 1568-high take).
  Quit Safari afterwards if it wasn't running. Look at one frame before using it: a second run of
  the same prompt once wrote a page that stayed blank in Safari.
- **Other quirks:**
  - Two Pistachio instances share one bundle id. The user's own instance hides the demo
    instance from computer use, so ask before quitting it.
  - An interrupted wait can leave black frames in the recording (around 109–116 s in take A).
    Scan for them and skip them in the time-lapse.
  - The sidebar's "New session" opens the macOS Open panel (local folders, the user's
    Documents). For a remote session use the center "New session ▾" → host instead.

### 5. Music (`music.py`)

- The composition is synthesized in numpy:
  - 92 BPM, Dmaj9 – Bm9 – Gmaj9 – A6/9sus.
  - A detuned-saw pad (low-passed, ducked by the kick) and an FM electric-piano arpeggio with
    echo.
  - A sine sub bass, a soft kick, snare and hats.
  - A noise swell into the drums.
  - A shared convolution reverb.
- Arrangement: pad and keys only under the title card, drums from the app's start until the
  outro, and a final Dmaj9 chord that rings out.
- UI sounds: soft clicks at each click and ticks for typed keys (from `events.json`).
- Levels:
  - Stems are set to target RMS: pad −27, keys −25, bass −27.5, drums −26 dB.
  - The mix comes to about −21 dBFS RMS with a soft limiter. The mux adds +3.2 dB, which lands at
    about −16 LUFS (the user approved the level after a 20 % music cut).
- You can't listen, so check `ebur128` loudness and a `showspectrumpic` image. Too much sub-bass
  and tanh crushing were the first mistakes.

### 6. Deliver and clean up

- Copy the video to `~/Downloads/pistachio-videoN-<topic>.mp4` and send it with `SendUserFile`
  (display render).
- Kill the demo Pistachio and any `llama-server` or `sd-server` started from the demo profile:
  `pgrep -fl agent-demo`. Only kill processes you started.
- `rm -rf ~/.pi/agent-demo` (it holds GBs of models), and tell the user it's done.
- Tell the user in one or two lines what the video shows and that you're done with the Mac.

## Uploading

The user uploads to YouTube themselves (unlisted for the Google OAuth demo; the channel is still
being planned).
