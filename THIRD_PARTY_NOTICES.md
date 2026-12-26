# Third-party notices

DontreeCrab itself is MIT-licensed (see `LICENSE`). It depends on the
following third-party components. Most crates are used unmodified and their
source is available from crates.io and the linked repositories. `vst3-host` is
vendored with local fixes, as noted below.

The complete resolved Rust crate list (name, version, license expression and
source) is in [`licenses/RUST-DEPENDENCIES.txt`](licenses/RUST-DEPENDENCIES.txt).
The full license texts of the direct Rust dependencies are collected in
[`licenses/RUST-DIRECT-LICENSES.txt`](licenses/RUST-DIRECT-LICENSES.txt), with
additional individual texts under `licenses/`.

## Audio decoding and playback

| Component | License | Source |
|---|---|---|
| [Symphonia](https://github.com/pdeljanov/Symphonia) | MPL-2.0 | MP3/OGG/WAV demuxing and decoding; license text in [`licenses/MPL-2.0.txt`](licenses/MPL-2.0.txt) |
| [wsola](https://github.com/jhheider/pdcst) | MIT | WSOLA time stretching; license text in [`licenses/MIT-wsola.txt`](licenses/MIT-wsola.txt) |
| [lewton](https://github.com/RustAudio/lewton) | MIT OR Apache-2.0 | Ogg Vorbis decoding for SoundFont3 samples; license text in [`licenses/MIT-APACHE-2.0-lewton.txt`](licenses/MIT-APACHE-2.0-lewton.txt) |
| [rtrb](https://github.com/mgeier/rtrb) | MIT OR Apache-2.0 | Lock-free audio ring buffers; license texts in [`licenses/MIT-rtrb.txt`](licenses/MIT-rtrb.txt) and [`licenses/Apache-2.0-rtrb.txt`](licenses/Apache-2.0-rtrb.txt) |
| [cpal](https://github.com/RustAudio/cpal) | Apache-2.0 | Audio device output |
| [RustySynth](https://github.com/sinshu/rustysynth) | MIT | MIDI synthesis and the mixer/master chain; license text in [`licenses/MIT-rustysynth.txt`](licenses/MIT-rustysynth.txt) |

The built-in `assets/soundfonts/silent.sf2` is a tiny original silent
SoundFont generated for this project. It is distributed under the same MIT
license as DontreeCrab.

The bundled rhythm patterns in `rhythms/` (`CHACHACHA.mid`, `LUMPHLOEN.mid`,
`MORLAM.mid`, `SOUL.mid`) are original MIDI files created by the DontreeCrab
author (PXCza / PCXzaKittiphoom) and are distributed under the same MIT
license as DontreeCrab; see `rhythms/README.txt`.

### Bundled SoundFont

`soundfonts/microgm.sf2` ("microGM", a General MIDI SoundFont for tiny
devices, built with Polyphone) ships with the release package and is
distributed under the **WTFPL 2.0**; the license text is in
[`licenses/WTFPL-2.0-microgm.txt`](licenses/WTFPL-2.0-microgm.txt).
It is used when no other SoundFont has been selected.

## Plug-ins and containers

| Component | License | Source |
|---|---|---|
| [vst3-host](https://github.com/HelgeSverre/rust-vst3-host) | MIT | VST3 plug-in hosting, vendored under [`third_party/vst3-host`](third_party/vst3-host) with local patches that queue off-thread editor messages and skip `IComponent::terminate()` for Waves `WaveShell` modules; license text in [`licenses/MIT-vst3-host.txt`](licenses/MIT-vst3-host.txt) |
| [vst3](https://github.com/coupler-rs/vst3-rs) | MIT OR Apache-2.0 | VST3 ABI bindings; MIT license text in [`licenses/MIT-vst3.txt`](licenses/MIT-vst3.txt) |
| [base64](https://github.com/marshallpierce/rust-base64) | MIT OR Apache-2.0 | Plug-in state blobs in mixer configs; license texts in [`licenses/MIT-base64.txt`](licenses/MIT-base64.txt) and [`licenses/APACHE-2.0-base64.txt`](licenses/APACHE-2.0-base64.txt) |
| [libloading](https://github.com/nagisa/rust_libloading) | ISC | Dynamic library loading; license text in [`licenses/ISC-libloading.txt`](licenses/ISC-libloading.txt) |
| [brotli](https://github.com/dropbox/rust-brotli) | BSD-3-Clause AND MIT | CBK compression; license texts in [`licenses/BSD-3-Clause-brotli.txt`](licenses/BSD-3-Clause-brotli.txt) and [`licenses/MIT-brotli.txt`](licenses/MIT-brotli.txt) |
| [flate2](https://github.com/rust-lang/flate2-rs) | MIT OR Apache-2.0 | KMID decompression |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) | MIT OR Apache-2.0 | KMID XML parsing |

## Updates

| Component | License | Source |
|---|---|---|
| [ureq](https://github.com/algesten/ureq) | MIT OR Apache-2.0 | GitHub release checks and downloads; license texts in [`licenses/MIT-ureq.txt`](licenses/MIT-ureq.txt) and [`licenses/Apache-2.0-ureq.txt`](licenses/Apache-2.0-ureq.txt) |
| [zip](https://github.com/zip-rs/zip2) | MIT | Extracting the downloaded update package; license text in [`licenses/MIT-zip.txt`](licenses/MIT-zip.txt) |
| [sha2](https://github.com/RustCrypto/hashes) | MIT OR Apache-2.0 | SHA-256 verification of the update package; license texts in [`licenses/MIT-sha2.txt`](licenses/MIT-sha2.txt) and [`licenses/Apache-2.0-sha2.txt`](licenses/Apache-2.0-sha2.txt) |
| [semver](https://github.com/dtolnay/semver) | MIT OR Apache-2.0 | Comparing release versions; license texts in [`licenses/MIT-semver.txt`](licenses/MIT-semver.txt) and [`licenses/Apache-2.0-semver.txt`](licenses/Apache-2.0-semver.txt) |

## CBK (CarbonKaraoke Bundle)

The `.cbk` karaoke package format is part of **CarbonKaraoke**
(<https://github.com/SEMET-GH/CarbonKaraoke>). CarbonKaraoke is freeware, not
open source; the format owner gave permission to use the format and the
NCN2CBK converter source as a reference.

DontreeCrab's CBK reader and writer are an independent Rust implementation
written from the `CbkFile` format description and that source. No
CarbonKaraoke or NCN2CBK code, and no CBK sample songs, are distributed with
DontreeCrab.

## Text, database and application

| Component | License |
|---|---|
| [egui / eframe](https://github.com/emilk/egui) | MIT OR Apache-2.0 |
| [midir](https://github.com/Boddlnagg/midir) | MIT |
| [midly](https://github.com/kovaxis/midly) | Unlicense |
| [rusqlite](https://github.com/rusqlite/rusqlite) | MIT |
| SQLite (bundled by rusqlite) | Public Domain |
| [rfd](https://github.com/PolyMeilex/rfd) | MIT |
| [image](https://github.com/image-rs/image) | MIT OR Apache-2.0 |
| [hound](https://github.com/ruuda/hound) | Apache-2.0 |
| [encoding_rs](https://github.com/hsivonen/encoding_rs) | Apache-2.0 / MIT / BSD-3-Clause |
| [unicode-normalization](https://github.com/unicode-rs/unicode-normalization) | MIT / Apache-2.0 |
| [unicode-segmentation](https://github.com/unicode-rs/unicode-segmentation) | MIT / Apache-2.0 |
| [serde / serde_json](https://github.com/serde-rs/serde) | MIT OR Apache-2.0 |
| [qrcodegen](https://github.com/nayuki/QR-Code-generator) | MIT | QR code generation for the LAN remote; license text in [`licenses/MIT-qrcodegen.txt`](licenses/MIT-qrcodegen.txt) |
| [clap](https://github.com/clap-rs/clap) | MIT OR Apache-2.0 |
| [anyhow](https://github.com/dtolnay/anyhow) | MIT OR Apache-2.0 |
| [directories](https://github.com/dirs-dev/directories-rs) | MIT OR Apache-2.0 |
| [windows-sys / winreg](https://github.com/microsoft/windows-rs) | MIT OR Apache-2.0 |
| [winresource](https://github.com/nabijaczleweli/rust-winresource) | MIT |

The text-normalization license texts are shipped as
[`licenses/MIT-unicode-normalization.txt`](licenses/MIT-unicode-normalization.txt),
[`licenses/Apache-2.0-unicode-normalization.txt`](licenses/Apache-2.0-unicode-normalization.txt),
[`licenses/MIT-unicode-segmentation.txt`](licenses/MIT-unicode-segmentation.txt)
and
[`licenses/Apache-2.0-unicode-segmentation.txt`](licenses/Apache-2.0-unicode-segmentation.txt).

## Fonts and artwork

The bundled fonts and their license files live under `assets/fonts/`:

- Sarabun (OFL-1.1)
- E1234 (OFL-1.1)
- Lucide (ISC)
- Noto Sans JP, KR, SC and Lao (OFL-1.1), under `assets/fonts/packs/`
- egui's default fonts: Hack, Ubuntu, Noto Emoji and the egui icon fonts
  (MIT / OFL-1.1 / UFL-1.0), under `assets/fonts/egui/`

The mixer and song-format artwork is original to the project unless noted in
`assets/`.

If you redistribute a binary, keep `LICENSE`, this file, the `licenses/`
directory and the `assets/fonts/` license files with it.
## Background video

| Component | License | Source |
|---|---|---|
| [FFmpeg](https://ffmpeg.org/) (LGPL build, used as a separate `ffmpeg.exe` sidecar) | LGPL-3.0-or-later (the bundled build is configured without `--enable-gpl`) | MP4/WebM background video decoding; license text in [`licenses/FFmpeg-LICENSE.txt`](licenses/FFmpeg-LICENSE.txt) |

The FFmpeg executable is not linked into DontreeCrab; it runs as a separate
process next to `DontreeCrab.exe` and decodes MP4/WebM video frames for the
optional video background. Source and license information:
<https://ffmpeg.org/legal.html> and <https://github.com/BtbN/FFmpeg-Builds>.

