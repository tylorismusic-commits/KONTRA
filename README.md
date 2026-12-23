# KONTRA

**One free, open-source sampler for the libraries you paid for.**

KONTRA is a plugin that plays Kontakt and UVI / Falcon sample libraries, aiming to sound and behave like the originals and then to do more.

> **Fork note:** this branch (`ggd-drum-optimized`) is a personal Linux/Fedora fork with GGD/OKW fixes, dedicated single-kit plugin entries, a PunkBass keyboard option, and script-performance improvements. See [Fork addendum](#fork-addendum-ggd--single-kit-linux-fork) at the end of this README. No library content is bundled.

<!-- derpcat-support -->
<p align="center">
  <a href="https://www.patreon.com/checkout/derpcatmusic?rid=9896858">
    <img src=".github/support-derpcat.svg" alt="Donate on Patreon" width="480">
  </a>
</p>
<!-- /derpcat-support -->

[Website](https://derpcatmusic.github.io/KONTRA/) · [Progress and roadmap](https://derpcatmusic.github.io/KONTRA/progress.html) · [Releases](https://github.com/DerpcatMusic/KONTRA/releases)

## Downloads

[![Download for Windows x64](https://img.shields.io/badge/Download-Windows%20x64-0078D4?style=for-the-badge)](https://github.com/DerpcatMusic/KONTRA/releases/latest/download/KONTRA-windows-x86_64.zip)
[![Download for macOS, universal](https://img.shields.io/badge/Download-macOS%20Universal-222222?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/DerpcatMusic/KONTRA/releases/latest/download/KONTRA-macos-universal.pkg)
[![Download for Linux x64](https://img.shields.io/badge/Download-Linux%20x64-E8A317?style=for-the-badge&logo=linux&logoColor=white)](https://github.com/DerpcatMusic/KONTRA/releases/latest/download/KONTRA-linux-x86_64.zip)

A new release most days · CLAP, VST3 and Standalone · [All releases and what changed in each](https://github.com/DerpcatMusic/KONTRA/releases)

**Alpha software.** It loads and plays many Kontakt and UVI libraries, some of them closely, none of them perfectly yet. Expect wrong sounds, dead controls and changes between releases; it is not yet a replacement for Kontakt or Falcon.

## Where it stands

**[Progress](https://derpcatmusic.github.io/KONTRA/progress.html)** shows it with numbers: for each test library, how many of the same notes, chords and phrases sound the same in KONTRA as in Kontakt, and what differs in the ones that do not. The same page lists the open problems and the latest releases.

| | Today |
| :--- | :--- |
| Kontakt libraries | Load and play; sound is measured against Kontakt per library on the Progress page |
| Instrument panels and scripts | Each library's own interface is drawn and scripted; not every control works yet |
| Effects | Many Kontakt effects are modelled; some are still passed through unprocessed |
| UVI / Falcon libraries | Sample playback, scripts and interfaces work in part; sound is not yet measured |
| Plugin & app | CLAP and VST3 everywhere, Audio Unit on macOS, standalone app on Windows and Linux |

Feature by feature: [progress](https://derpcatmusic.github.io/KONTRA/progress.html#features).

## Running standalone

The release archives include a standalone executable alongside the CLAP and VST3 bundles (`./KONTRA --help` on Linux, `.\KONTRA.exe --help` on Windows) to list audio/MIDI device and buffer flags.

From source:

```sh
cargo run -p kontra-plugin --features standalone --bin kontra-standalone
```

## Something is wrong?

[Open an issue](https://github.com/DerpcatMusic/KONTRA/issues/new/choose) with the library, what you did and what you heard or saw. Questions and ideas go in [Discussions](https://github.com/DerpcatMusic/KONTRA/discussions).

## How it is built

One engine plays everything; each format is translated into the same description of an instrument. [docs/ENGINE.md](docs/ENGINE.md) explains the design and [docs/architecture-v3/VISION.md](docs/architecture-v3/VISION.md) why.

Every change arrives as a pull request whose title says what changed in plain words; a release is cut most days, numbered `0.MINOR.PATCH`, with notes that credit each change to its pull request and author. Details in [CONTRIBUTING.md](CONTRIBUTING.md#pull-requests-commits-and-releases).

[Contribute](CONTRIBUTING.md)

[Apache-2.0](LICENSE). Bring your own legally usable libraries; purchase alone may not authorize third-party playback. Parser redistribution rights remain unresolved. Independent of NI/UVI. [Legal details](docs/LEGAL.md).

## Fork addendum: GGD / single-kit Linux fork

This fork (`tylorismusic-commits/KONTRA`, branch `ggd-drum-optimized`) exists to make GGD and related Kontakt libraries reliable for day-to-day use on Fedora/Linux, while keeping the upstream project intact for fixes that belong there.

### Why this fork exists

The upstream project is an excellent general-purpose sampler, but GGD Modern & Massive and the One Kit Wonder libraries exposed several host-, UI-, and engine-level problems on Linux, and dedicated single-kit launchers/plugin identities were needed for a DAW workflow. This fork:

- Fixes GGD/OKW behavior without modifying or redistributing any library files.
- Gives each installed kit its own CLAP/VST3 identity and standalone launcher, so kits are easy to find and run side by side.
- Optimizes CPU-heavy kit scripting and graphics for large libraries.
- Packages a repeatable source-build + install workflow that works on Fedora's older glibc instead of relying on binaries built on Arch.

The core, generally useful fixes are also proposed upstream in [DerpcatMusic/KONTRA PR #1628](https://github.com/DerpcatMusic/KONTRA/pull/1628). The personal per-kit entries and Fedora scripts stay on this fork branch.

### What is changed

- **GGD/OKW fixes:** OKW XY fader dragging, Modern & Massive kit-lock persistence across snapshot recall, mode-1 array Data-folder/sigil handling, OKW/Pop Punk bus-compressor and fader/wheel translation, parallel bus latency alignment, and restored multi-part rack header order.
- **Deviant Drums Free / Kontakt 8 parity:** KSP bypass flags now preserve `-1` as bypassed instead of clamping it to active, so compressor/reverb/Inverter racks stay off on load and the kit plays cleanly; KSP page panels now stack by panel order so the Drum View kit art covers the hidden mixer page as in Kontakt 8 while explicit negative root Z_LAYER controls stay below default controls; parallel effect mixes such as Supercharger GT now delay their dry path to the oversampled wet latency, and saved interpolation quality `0` keeps the native interpolator instead of forcing 2-point linear resampling, removing the comb-filtered “lo-fi” top end against Kontakt 8.
- **Krimh Drums Free / Extinction Level Event compatibility:** KSP hex literals wrap at 32 bits like Kontakt (accepting long literals such as `9000000000h`), `mf_get_note_length` aliases `mf_get_length`, and `is_zone_empty` is supported so Krimh scripts compile and play; Extinction Level Event's `.nckp` performance view loads whether the script names it with or without the `.nckp` extension (from the library's `.nkr` resource archive), restoring its full GUI, controls and scripted playback, with the expected harmless divide-by-zero results matching Kontakt. ELE's Grooves selector falls back from the script's expected `Instruments/MIDIFiles/` path to the library-root `MIDIFiles/` folder when the former is absent, and Krimh's parent-relative `../MIDIFiles/` lookup resolves the installed `MIDIfiles/` case-insensitively on Linux, so bundled MIDI grooves list and load normally. Grooves list rows draw above the page's wallpaper panel, and numeric font ids passed with `set_control_par_str` (ELE's `$CONTROL_PAR_FONT_TYPE, 24`) use the stock font instead of looking for a missing `24.png` bitmap. Empty picture-holder labels expand to their unstretched panel-art size (ELE mixer module backgrounds). Bypassed or sleeping bus racks with oversampled effects no longer leave stale latency-compensation output in the bus mix, fixing the ELE snapshot (Supercharger/Strip bus rack) feedback blow-up and clipped output. Group insert racks are no longer duplicated across every possible destination bus, cutting ELE's idle script/rack CPU from roughly 1.25 cores to under 10% of one core. Oversampler latency probes are cached instead of being re-measured for every effect slot every block, and shallow static delay slots use a contiguous fast path with a right-sized ring; group racks, bus racks, send racks and active voices run across the RT worker pool by default (balanced by active voice count; `KONTRA_RT_THREADS=1` selects deterministic serial, up to 6 workers otherwise), cutting dense double-bass/flam groove block time to well inside the audio block budget on average. Snapshot kit switches now wake the newly selected group set off the editor thread in one batched sample-loading pass over a shared file table, reuse the open base instrument's archive/sample resolver across snapshots, cancel superseded recall threads, rebuild the exact active/purged group layout and resident samples, and coalesce superseded background loads so rapid snapshot clicks never pile up a stale loading backlog, temporary file handles or audio-starving worker threads; live delay time changes grow the delay history instead of clipping it, keeping snapshot effects aligned without comb-filtered or phasy sound.
- **Toontrack EZX2:** EZX2 `Configs` `ttfs` archives with a 16-bit header-extension length now index from the real root table, title-only `Name` files without a separate library ID use their title as the ID, `micconf` `stereo` and `instrumentgroups` `Id`/`Product` metadata are accepted, and `ttpw` takes whose RIFF size header is a few bytes shorter than their `data` chunk are read to the take's real end so those samples are not dropped. EZDrummer 2's flat `GraphicsV2/KitLayout` and flat `GraphicsV2` artwork (including its animation strips) are used for the kit view when present, instead of the SD3-style `GraphicsV3/KitLayout` whose piece pictures those libraries do not ship; the layout coordinates are offset by the background content rectangle and its z-order is inverted so the snare sits in front of the kick, cymbals sit behind the drums on their stands, and the kick pedal lines up with the floor shadow. Cymbals with a built-in top felt/nut (crash/ride/hats) are lifted 24 px only when the pack's flat background shows the stand wingnut protruding above the cymbal frames (Pop Punk), so the felt meets the stand wingnut without a second floating wingnut; packs whose background artwork is already aligned (Hard Rock) leave cymbals unlifted so they sit on their stands, and the china (wide top, no built-in felt) stays put. The flat-layout background origin now ignores thin artifact bands at the canvas edge (Hard Rock's top five rows) and anchors to the main studio-photo rectangle, so Hard Rock pieces sit on their stands and floor instead of floating. Where a flat pack's hi-hat frame overlaps a rack tom, the hi-hat is promoted in front of the tom (Pop Punk's hi-hat no longer sits behind the rack tom), while packs whose frames do not overlap keep their original depth. Hit-flash overlays paint over their own drum while later same-layer pieces (side snare) still stay in front; every pad key of a piece (toms, cymbals, hi-hat articulations, ride bell/edge notes) triggers its white hilite PNG, and flat EZX2 cymbal hit overlays authored over a different animation pose (Hard Rock's Crash1) are alpha-centroid aligned to the displayed first frame. The library selector cover is generated in memory from the flat layout (full kit composited over the background and cropped to the studio photo) so EZX2 libraries show the kit rather than the empty stand background. EZX2's sibling MIDI groove folders are read into an internal Lua groove player with a styled dark groove-player card at the bottom of the kit (header, selected-file pill, up to 32 patterns in rows of up to 10 buttons — 17 Pop Punk patterns across 155/185/190 BPM and all 24 Hard Rock patterns across 070/100/190/218 BPM — prev/next variation, stop, and a Mixer button that opens KONTRA's mixer dock with the patch strips expanded); pattern/transport CCs are reserved at 20..51 and controls at 52..56 so extra pack patterns never collide, the selected pattern is highlighted, the playing variation file name is shown in the pill and can be dragged out to the DAW/desktop, and white `<piece>-hilite.png` hit flashes show for mouse, hardware MIDI, and groove-player hits. The groove-player card's `Pieces` button (and the header grid icon) toggles the drum-selector row under kit faces. EZX2 `effect 6` chunks are decoded into KONTRA effects (EQ, compressor, transient designer, filters, plate/room/AMS reverbs, master limiter, 1176 and stereo compressor) instead of external-plugin placeholders; external Toontrack reverbs use the chunk's natural seconds/Hz/% values and wet/dry/level mix (fixing overly long and loud plate/room tails on Modern Metal/Pop Punk presets), empty sidechain strings are ignored and inactive right-half stereo-bus sends/route-0 aliases no longer raise false independent-routing warnings. Toontrack `.obw` groups stream from disk with 32 KiB preloaded heads (loaded synchronously for Toontrack so every piece plays on first hit instead of remaining silent until clicked) rather than pinning each whole sample. EZX2 factory kits come from `compoundpresetconf` inside `Configs`, so the full app lists the real kits (`Basic`, `Original Mix`, …) rather than a fallback title; the library-index format version is bumped so stale caches rescan on launch, legacy `<lib>/Configs/<title>` paths and recent entries resolve to the first playable kit (never `uberconf`'s empty `None` placeholder), and kit presets open with every piece already loaded. EZX2 packs with loose companion configs (`compoundpresetconf`, `uberconf`, `padconf`, `micconf`, `kitconf`, `instrumentgroups`) and flat `GraphicsV2` art work through the same generic path: Toontrack Hard Rock EZX (`EZX2_HardRock`, 11 factory kits, 24 sibling MIDI patterns) and Modern Metal EZX (`EZX2_ModernMetal`, 28 factory kits, 41 MIDI folders) were verified end to end as additional libraries, loading all pieces, effects and groove patterns and rendering audio for kick/snare/hats/toms/cymbals without any pack-specific code; flat cymbal strips with 20 animation frames (Modern Metal) are recognized alongside 21-frame cymbals. MIDI note names from the kit face (`set_key_name`: EZX2, GGD, ELE, Krim, Deviant) are forwarded to the host's piano-roll note-name/keyswitch extension, and each part has a compact incoming-MIDI note remap in the Mapping tab (source/target note, saved with the part; DAW notes are remapped before the engine, face clicks stay direct, and the host's note names follow the remap); the Mapping tab now lists the plan's zone rows and always shows the remap controls, so external/library instruments no longer stop at “This instrument maps no Zones”. On EZX2 presets whose source busses feed a further master bus, kick and snare channels keep their dry path on main alongside the preset bus send, fixing the buried kick/snare on Pop Punk's Happy Hardcore; other channels and packs whose busses go straight to main (Hard Rock) stay bus-only, so their levels and fidelity are preserved. MIDI grooves now loop at the written end-of-track tick, preserving trailing silent time instead of restarting early: SMF files keep each track's end-of-track delta, KSP MIDI objects receive an end-of-track sentinel only when the written end actually lies past the last real event (so files with no trailing gap, including Extinction Level Event's Savage Grooves, keep their exact event table), the sentinel is filtered from export, and the Toontrack Lua groove player waits each variation's stored silent tail before looping. Kontakt/ELE `attach_level_meter` resolves the Main/insert/bus meter constants and the face renders live compressor/limiter gain-reduction meters from the runtime racks, so enabling or bypassing a channel compressor and changing its feedback-compressor input/ratio updates both audio and the GR meters; group-level `$ENGINE_PAR_PHASE_INVERT` and `$ENGINE_PAR_LR_SWAP` drive the group's polarity/stereo swap, so ELE's mixer POL buttons and Perspective button work, and its mixer solo/mute/pan controls were verified against rendered audio. GUI Designer `.nckp` `zLayer` values map to KSP's -1/0/1 layers, and a panel's layer orders its whole subtree while preserving its children's relative layers, so ELE's channel-select button sits behind each channel's mute/solo/polarity/pan/fader controls instead of swallowing their clicks, and ELE's layer-1 snare stays in front of its layer-0 toms. A local EZX2 folder (for example Pop Punk EZX's `Contents/EZX2_PopPunk` or Hard Rock EZX's `EZX2_HardRock`) is added by path only: add it as a library root in KONTRA, or point a single-kit JSON at `Configs/Basic` / `Configs/Bob Rock 1` (or another preset) with the EZX2 folder as its library. No library files are copied or bundled.
- **Single-kit UX:** Save preset button in single-library mode, Rename/Delete controls in the Save sheet, resizable kit windows with consistent face scaling, and optional `"keyboard": true` to pin the on-screen piano keyboard along the bottom.
- **Graphics:** larger GPU image atlas (8192), decoded pictures capped at 2× device pixels, exact affine picture geometry for resized kit art and OKW overlays, and smoother picture handling while resizing.
- **Standalone / host:** persistent standalone BPM with wheel/arrow and editable tempo controls; CLAP/VST3 note-name reporting (including VST3 drum pitch names); corrected duplicate CLAP MIDI ports.
- **Performance:** hot-path script host dispatch for `allow_group`/`disallow_group`/`set_event_par_arr(...ALLOW_GROUP)`, cutting per-note kit-script callback time substantially for dense drum patterns.
- **Dedicated entries:** separate CLAP/VST3 plugins and standalone launchers for `GGD Modern & Massive`, `GGD Nu Metal`, `GGD Aggressive Rock`, `GGD Pop Punk`, `GGD Architects`, and `PunkBass`, each with its own config profile under `~/.config/kontra-v3/`.
- **DecentSampler:** tolerant XML attribute parsing (accepts missing whitespace between attributes) with UTF-8 preserved.
- **Upstream sync:** merged upstream main through v1.1.0 (upstream #965, December 2026) and refreshed the vendored `moose-morf` and `moose-vst3` wrappers to the upstream commits that include the atlas fallback, image-rect/pinning fixes, diagnostics/HangProbe and VST3 pitch-name support.
- **Fedora build workflow:** `build-ggd-linux.sh` builds all plugin entries + standalone; `create-ggd-entries.sh` writes per-kit JSON configs, wrappers, and `.desktop` launchers, and installs **KONTRA Kit Maker** for adding your own kits point-and-click. No samples, artwork, `.nki`, snapshots, or other library content is included.

### How to use it

Installed kits are configured only by local paths in `~/.config/kontra-v3/*.json`; the sample libraries themselves must already be on the machine.

Example config (`~/.config/kontra-v3/punkbass.json`):

```json
{
  "name": "PunkBass",
  "instrument": "/path/to/PunkBass/Instruments/PunkBass.nki",
  "library": "/path/to/PunkBass",
  "keyboard": true
}
```

`keyboard` is optional and defaults to `false`; set it to `true` to keep the on-screen keyboard pinned at the bottom in standalone/single-kit mode.

### Make your own standalone kit (no terminal needed)

After KONTRA and its launcher entries are installed (run `setup-fedora.sh` or `create-ggd-entries.sh` once), open the **applications menu** and choose **KONTRA Kit Maker**. It is a normal window with buttons, so no terminal commands or config editing are needed.

1. Type a name for the kit (for example `My GGD Custom Kit`).
2. Click **Choose…** beside **Instrument (.nki)** and pick the library's `.nki` file. The **Library folder** is filled in automatically when the file sits in an `Instruments` folder; change it if needed.
3. Leave **Icon** empty to use the KONTRA icon, or choose your own PNG/WebP/JPG/SVG image.
4. Tick **Pin the on-screen keyboard at the bottom** if you want the piano keys visible, as on PunkBass.
5. Click **Create standalone launcher**. It appears in the applications menu under the kit name; choose **Launch now** or open it from the menu later.

Kit Maker only writes local shortcuts and paths:

- `~/.config/kontra-v3/<kit-name>.json` (just the name and local paths)
- `~/.local/bin/kontra-<kit-name>` (launcher)
- `~/.local/share/applications/ggd-<kit-name>.desktop` (application-menu entry)
- optionally a 512×512 PNG icon under `~/.local/share/icons/hicolor/512x512/apps/`

It does not copy or bundle samples, instruments, artwork, presets, or snapshots. It creates a **standalone single-kit launcher** using KONTRA's built-in single-kit mode; adding new dedicated CLAP/VST3 plugin identities for the DAW still uses the source/plugin-entry build workflow.

From a terminal, Kit Maker has the same operation in a script-friendly form:

```sh
python3 ggd-kit-maker.py --cli \
  --name "My GGD Custom Kit" \
  --instrument "/path/to/Kit/Instruments/Kit.nki" \
  --library "/path/to/Kit" \
  --keyboard \
  --icon "/path/to/icon.png"
# Add --force to replace an existing launcher with the same name.
```

Build the plugins and standalone app from this checkout (Linux):

```sh
# toolchain once: Rust + cargo-moose are needed
bash ./build-ggd-linux.sh ../kontra-build/KONTRA-linux-x86_64-new
mv ../kontra-build/KONTRA-linux-x86_64-new ../kontra-build/KONTRA-linux-x86_64
(cd ../kontra-build/KONTRA-linux-x86_64 && bash ./install.sh)
```

Then create the per-kit configs/launchers (safe to rerun; add `--force-config` to rewrite default paths):

```sh
KONTRA_BIN="$PWD/../kontra-build/KONTRA-linux-x86_64/KONTRA" bash ./create-ggd-entries.sh
```

On Fedora, use the packaged bundle (source archive + `setup-fedora.sh` + `create-ggd-entries.sh` + `configs/`):

1. Install build dependencies listed in the bundle's `README-FEDORA.md`.
2. Run `bash ./setup-fedora.sh`; it extracts, builds, installs CLAP/VST3 bundles into `~/.clap` and `~/.vst3`, installs the standalone app, copies config templates if missing, and writes desktop launchers.
3. Edit the paths in `~/.config/kontra-v3/{modern-massive,nu-metal,aggressive-rock,pop-punk,architects,punkbass}.json` to match the library locations.
4. Rescan plugins in the DAW and look for the individual kit names, or launch a kit from the application menu / wrapper such as `~/.local/bin/kontra-punkbass`.

Standalone usage without a launcher:

```sh
kontra --single ~/.config/kontra-v3/nu-metal.json
```

Notes:

- `build-ggd-linux.sh` builds each plugin entry in its own cargo invocation (building all at once would unify feature flags into `kontra-plugin` and duplicate exported symbols).
- Changing branch: `ggd-drum-optimized` is the full fork (entries + scripts + fixes); `fix/kontakt-snapshot-and-rack-fixes` is the trimmed branch used for PR #1628.
- AXURE GMP was evaluated but is not shipped: its DecentSampler `<note>` keyswitch group-enable bindings are not yet supported, so a note stacks artics/voices. The tolerant DecentSampler parser remains available.

