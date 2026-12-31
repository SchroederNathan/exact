<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: a step sequencer

Loop a backing pattern on one clock with the audio module, trigger WAV pads
with `playSound`, and score MIDI or microphone input against the take.

**Targets** Web, iOS, Android, macOS

Run `exact module install audio` on standalone iOS, macOS, Android or web.
The [practice example](../../../../modules/AUTHORING.md#schedule-short-sounds)
uses `loopSounds` to repeat a backing pattern on one clock until
`stopTransport()`. Use `scheduleSounds` for a count-in. Supply short PCM
samples and convert beats to offsets in milliseconds.

To play pads or drums as someone presses them, declare each WAV file with
`sound` and call [`playSound`](../../../../docs/site/pages/contract-grammar.md#theme-font-sound-and-other-resources).
It runs on the web, macOS, and standalone iOS and Android. No host runs the
built-in `sequence`, `exactTransport()` or `exactMIDI()`.

A syntax rewrite can succeed and `exact check app.contract` can pass even
when the app cannot run. Check a copy with `exact check web`, `exact check ios`,
`exact check android` or `exact check macos` for each platform you ship.

To score notes against the take, [read a MIDI keyboard](../../../../modules/AUTHORING.md#read-notes-from-a-midi-keyboard)
on the same clock. To score a voice or an acoustic instrument on standalone iOS, macOS, Android
and the web, [hear the microphone](../../../../modules/AUTHORING.md#hear-the-microphone).
For voice notes,
[`@exact/media`](../../../../modules/PACKAGES.md#exactmedia) can return a
finished recording on the web and standalone iOS, Android and macOS.
