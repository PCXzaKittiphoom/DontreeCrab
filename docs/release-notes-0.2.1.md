# DontreeCrab 0.2.1 — release notes

A small follow-up to 0.2.0 with four fixes reported after the release.

## Fixes

- **MKG converter icon** — `mkg-pack.exe` (the MKG converter window and the
  executable itself) now carries the redesigned MKG icon. The 0.2.0 package
  was built before the new `logo/MKG_LOGO.ico` reached the release tree and
  still showed the old MKP artwork.
- **Queue indicator** — adding a song to the playlist while another one plays
  now shows just **"Added to playlist"** instead of appending the song title,
  so a long title can no longer stretch or clip the indicator.
- **Sound effects** — the release package contains the `soundeffect/` folder
  with its README again, and the player creates the folder on startup. The
  MIDI Controller's eight one-shot buttons work on a fresh install and after
  an update (the updater never touches the files inside that folder).
- **Mixer meters** — the single-bar channel and bus meters now use the same
  smoothed values as the stereo meters in the insert/effect panel, so both
  rise, hold and fall at the same speed.

## Upgrading

0.2.0 installs this release through **About → Program update** (SHA-256
verified). `settings.json`, `playlist.json`, `soundfonts/` and `soundeffect/`
are preserved. Users still on 0.1.3 must download 0.2.1 by hand once.
