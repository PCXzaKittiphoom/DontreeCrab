# DontreeCrab 0.2.2 — release notes

Fixes a Windows 10 startup failure and three playback and interface issues
reported after 0.2.1.

## Windows 10 startup

- The player and the 32-bit plug-in host are now built with the **static C
  runtime**, so a clean Windows 10 install no longer needs the Visual C++
  2015–2022 redistributable (`VCRUNTIME140.dll`).
- The window now falls back from Direct3D 12 (wgpu) to **OpenGL** when no D3D12
  adapter or surface is available (older drivers, virtual machines, Remote
  Desktop). `DONTREECRAB_RENDERER=glow` or `DONTREECRAB_RENDERER=wgpu` forces
  one of them.
- If no renderer works, a message box explains the failure and the details are
  written to `%TEMP%\DontreeCrab-startup.log` instead of the windowless process
  exiting silently.

## Playback

- **GTMID** songs no longer freeze on the last block when the guitar audio ends
  a few milliseconds before the declared length, and no longer stop early when
  the MIDI timeline is shorter than the audio. The package length now follows
  the audio, a drained decoder counts as the end, and Play rewinds when the
  transport is already at the end. **MKG** shares the same end-of-song fix.
- Other formats were checked: MIDI-based songs use their own clock and MP3
  already handled a short decoder tail.

## Playlist

- The playlist is **session-only** again: it starts empty on every launch, and
  a `playlist.json` left by an older build is removed. Import/export of
  playlist JSON still works as before.

## Credits

- Added the **CBK** credit: the `.cbk` package format belongs to
  [CarbonKaraoke](https://github.com/SEMET-GH/CarbonKaraoke), which is freeware
  (not open source) and used with the author's permission. DontreeCrab's CBK
  reader/writer is an independent Rust implementation; the credit appears in
  the About page, the README and `THIRD_PARTY_NOTICES.md`.

## Upgrading

0.2.1 installs this release through **About → Program update** (SHA-256
verified). Users still on 0.1.3 must download 0.2.2 by hand once.
