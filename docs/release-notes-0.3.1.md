# DontreeCrab 0.3.1 — release notes

A small follow-up to 0.3.0 that adds AI-drafted interface translations for
seven more languages and fills in the documentation for the 0.3.0 feature set.

## New interface languages

The release package now ships external GNU gettext catalogs in `locales/`
for:

- **Japanese** — `ja.po` (日本語)
- **Simplified Chinese** — `zh.po` (中文（简体）)
- **Korean** — `ko.po` (한국어)
- **Lao** — `lo.po` (ລາວ)
- **Vietnamese** — `vi.po` (Tiếng Việt)
- **Indonesian** — `id.po` (Bahasa Indonesia)
- **Malay** — `ms.po` (Bahasa Melayu)

Each catalog covers 2,684 messages (the complete union of `dontreecrab.pot`
plus the newer English/Thai entries). They are AI-drafted translations meant
for community review; missing or edited lines fall back to English. Choose the
language in **Settings → General → Language**; it applies immediately. The
bundled Noto font packs cover Japanese, Korean, Simplified Chinese and Lao,
while Vietnamese, Indonesian and Malay use Sarabun's Latin coverage.

## Documentation

- **README.md** now documents the **Send message** overlay (custom message and
  automatic next-song notice), improved **Chord editor** analysis accuracy and
  MKG/GTMID editing, the mixer **Pan** bars and **e** effect-panel buttons, LED
  meter afterglow/fall speed and meter colours, the exact **142 stock FX**
  breakdown (26 basic, 28 vintage, 26 studio, 37 guitar pedals, 13 amp heads,
  12 cabinets) and the search-popup easter eggs.
- **docs/release-notes-0.3.0.md** was expanded to describe every 0.3.0
  feature (send message next-song notice, F9 bass visualizer, F3/F2 rhythms,
  search preset box and search tabs, MKG/GTMID Chord Editor support, KMID Info
  for MP3/MP4, Lyrics Editor MP3/MKG/GTMID and lyric smoothness, Pan/e button,
  meter motion and colour, per-channel SoundFont and custom strip icons, stock
  plug-in counts, Bus Group and 7.1 output routing, Drum Humanize, Theme
  colours, hidden 3D easter eggs, and more).

## Upgrading

0.3.0 installs this release through **About → Program update** (SHA-256
verified). Existing settings, playlists (session-only) and mixer presets are
unchanged.
