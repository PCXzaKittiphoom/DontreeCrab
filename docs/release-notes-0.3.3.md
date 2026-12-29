# DontreeCrab 0.3.3 — release notes

A stability and usability release since 0.3.2. It fixes the DCS Shimmer
runaway peak, the DCVA WobbleReel 707 reel animation, four Lyrics Editor
issues, makes separate popup windows stay above the player only instead of
every other program, and adds Windows input recovery for long sessions.

## Mixer and stock effects

- **DCS Shimmer**: the wet reverb comb bank is now soft-limited before the
  pitch-feedback path and the dry/wet mixer, with the normal wet gain restored.
  Freeze cuts the dry input completely so only the captured tail is held.
  Long sustained notes and Freeze no longer build up into a very loud peak.
- **DCVA WobbleReel 707**: tape reels now integrate their rotation smoothly
  over time with level-smoothed speed instead of multiplying the absolute UI
  time by the changing level. Reels spin continuously and steadily at
  silence and during playback; the right reel turns faster than the left one
  to match the smaller tape pack, and the editor repaints at 16 ms.

## Popup windows and long-session input

- **Separate popup and tool windows stay above DontreeCrab only** — settings,
  mixer, stock FX editors, MIDI editor, dialogs, file pickers, VST editors and
  the secondary display are no longer globally always-on-top over every other
  running program. They are owned by the player's main window, minimize with
  it, and sit in the normal window order so switching to another program
  covers the player and its popups together.
- **Long-use unresponsive input safeguards**:
  - Every native file picker is parented to the main window; the old topmost
    `#32770` dialog watcher was removed (including the missing wrapper on
    Stock FX **Load IR...**).
  - Remote-control state is no longer rebuilt every 250 ms while the remote
    server is disabled, avoiding unnecessary playlist cloning and file parsing
    on the UI thread. The remote playlist cache also no longer rebuilds twice
    in a row.
  - A Windows watchdog checks once a second for a disabled main window without
    a visible dialog (re-enables it), a modal dialog hidden behind the app
    (raises it), or dropped pointer tracking inside the focused window
    (re-syncs the pointer). Repairs are logged to
    `%TEMP%\DontreeCrab-input.log` (capped at 256 KB).

## Lyrics Editor

- **Plain MIDI files** without a KMID `LyrHdr` payload now open with an empty
  editable lyric document. Saving as KMID/MKC/NCN/MKG/GTMID inserts the
  payload into the untouched MIDI and repeated saves do not duplicate it.
- **Add lyrics popup** stays at its fixed 600×420 size and scrolls long text
  instead of growing past the editor window.
- **`.txt` lyric import** preserves intentional spaces around `|` word
  boundaries, so words no longer join together.
- **Chords survive repeated saves**: after saving, the edited MIDI bytes are
  kept as the new baseline, so a second save (even with no further edits) no
  longer drops the chord track.

## Upgrading

0.3.2 installs this release through **About → Program update** (SHA-256
verified). Existing settings, playlists (session-only) and mixer presets are
unchanged.
