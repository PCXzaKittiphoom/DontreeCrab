# rustysynth 1.3.8 (locally patched)

This is the MIT-licensed `rustysynth` SoundFont synthesizer, pinned at 1.3.8
and vendored so the audio mixer can observe and shape the SoundFont output.

Upstream: <https://github.com/sinshu/rustysynth>
License: see `LICENSE.txt` (MIT, Copyright (c) 2022 Nobuaki Tanaka).

## Local changes

The patch is intentionally small and limited to `src/synthesizer.rs`:

- Added `MixerPeaks` and `MIXER_STRIP_COUNT`.
- Added a program/percussion-note to mixer-strip map and a per-strip gain
  table (`set_mixer_map`, `set_mixer_gains`).
- The render loop now:
  - multiplies each voice's dry, chorus and reverb contributions by its
    mixer-strip gain, so faders, mutes and solos apply to already sounding
    notes;
  - accumulates peak levels per MIDI channel, per percussion note and per
    mixer strip (`take_mixer_peaks`).
- `reset()` clears the accumulated peaks.

`src/voice.rs` exposes the voice's channel/key to the patched mixer code (the
getters already existed; the fields are crate-visible).

`DontreeCrab` maps General MIDI programs and drum notes to the mixer strips in
`crates/core/src/audio/mixer.rs`. The MIDI Settings groups remain separate and
still affect both MIDI output and the SoundFont velocity stage.

When updating rustysynth, re-apply these changes on top of the new version and
update this file.

## Per-note drum tuning

`Synthesizer::set_drum_tuning` stores a semitone offset for each MIDI
percussion key. When a note-on is received on the percussion channel, every
voice created for that note receives the offset as an extra pitch shift. This
lets the Tuner window correct individual drum sounds without a pitch bend on
the whole channel. The offset defaults to zero and does not affect melodic
channels.

## Insert buses

`Synthesizer::set_mixer_buses` assigns each mixer strip to one of eight
Insert buses (0 = Master). Dry voice output is accumulated in per-bus stereo
buffers, the bus gain is applied, and the result is summed into the master
block. Bus peaks are returned from `take_mixer_peaks`. The chorus/reverb send
contributions are scaled by the same bus gain, so a bus fader also controls the
channel's send levels. Reverb/chorus returns themselves stay on the master.

## Pan and stereo meters

`Synthesizer::set_mixer_pans` applies a linear strip/bus pan to the dry
signal (-1 = left, 0 = centre, 1 = right). Centre keeps both sides at 1.0, so
existing mixes do not change. `MixerPeaks` now also reports `strip_left`,
`strip_right`, `bus_left` and `bus_right`, which feed the L/R meters in the
effect panel. The reverb/chorus send contributions are still summed before the
pan.
