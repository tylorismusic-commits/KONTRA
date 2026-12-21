//! Toontrack EZX MIDI groove player: reads the sibling `Midi/<pack>/` groove
//! tree, parses its `.mid` variations, and emits a small internal Lua script
//! that loops the selected pattern through KONTRA's Lua `playNote` timer.
//! The groove files stay in the installed library; only the parsed event table
//! of the current library is compiled into memory when the kit loads.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// First MIDI CC reserved for the face's per-pattern play/stop buttons.
pub const PLAYER_CC_BASE: u8 = 20;
/// Most pattern buttons the kit face and script expose. Keep the control CCs
/// below at or above `PLAYER_CC_BASE + MAX_PATTERNS` so pattern buttons never
/// collide with transport/mixer/pieces controls (Hard Rock EZX has 24 patterns).
pub const MAX_PATTERNS: usize = 32;
/// MIDI CC reserved for Stop.
pub const PLAYER_CC_STOP: u8 = 52;
/// MIDI CC reserved for the next variation.
pub const PLAYER_CC_NEXT: u8 = 53;
/// MIDI CC reserved for the previous variation.
pub const PLAYER_CC_PREV: u8 = 54;
/// MIDI CC reserved for the face's button that opens KONTRA's mixer dock.
pub const PLAYER_CC_MIXER: u8 = 55;
/// MIDI CC reserved for toggling the drum selector row under kit faces.
pub const PLAYER_CC_PIECES: u8 = 56;

/// One parsed MIDI note in beats relative to the start of its variation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub start: f64,
    pub key: u8,
    pub velocity: u8,
    pub duration: f64,
}

/// One groove variation (`Variation_01.mid`, …).
#[derive(Clone, Debug, PartialEq)]
pub struct Variation {
    pub name: String,
    /// On-disk `.mid` file for this variation (dragged out unchanged).
    pub path: PathBuf,
    pub notes: Vec<Note>,
    /// Written length in beats (through End-of-Track, preserving trailing silence).
    pub length: f64,
}

/// One groove pattern folder (for example `155-S032@VERSE`).
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub folder: PathBuf,
    pub variations: Vec<Variation>,
}

/// Finds and parses the EZX2 MIDI grooves belonging to `lib_dir`.
///
/// EZX2 libraries keep their sounds in `Contents/EZX2_<name>` and their MIDI
/// browser data beside it in `Contents/Midi/<pack>/<pattern>/*.mid`. A
/// library may also keep `Midi/` inside its own folder; both layouts are
/// checked, and patterns are sorted by folder name.
#[must_use]
pub fn patterns_for_library(lib_dir: &Path) -> Vec<Pattern> {
    let mut roots = vec![lib_dir.join("Midi")];
    if let Some(parent) = lib_dir.parent() {
        roots.push(parent.join("Midi"));
    }
    let mut patterns = Vec::new();
    for root in roots {
        if root.is_dir() {
            collect_patterns(&root, 0, &mut patterns);
        }
    }
    patterns.sort_by(|a, b| a.folder.cmp(&b.folder));
    patterns.dedup_by(|a, b| a.folder == b.folder);
    patterns
}

fn collect_patterns(dir: &Path, depth: usize, out: &mut Vec<Pattern>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut folders: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    for folder in folders {
        if has_midi_files(&folder) {
            if let Some(pattern) = read_pattern(&folder) {
                out.push(pattern);
            }
        } else {
            collect_patterns(&folder, depth + 1, out);
        }
    }
}

fn has_midi_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case("mid"))
        })
    })
}

fn read_pattern(folder: &Path) -> Option<Pattern> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case("mid"))
        })
        .collect();
    files.sort();
    let mut variations = Vec::new();
    for file in files {
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        let (notes, length) = parse_smf(&bytes);
        if notes.is_empty() {
            continue;
        }
        let name = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("MIDI")
            .to_owned();
        variations.push(Variation {
            name,
            path: file.clone(),
            notes,
            length,
        });
    }
    if variations.is_empty() {
        return None;
    }
    let folder_name = folder
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("MIDI");
    Some(Pattern {
        name: pattern_label(folder_name),
        folder: folder.to_path_buf(),
        variations,
    })
}

fn title_words(text: &str) -> String {
    text.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            let first = chars
                .next()
                .map_or_else(String::new, |c| c.to_uppercase().collect());
            format!("{first}{}", chars.as_str().to_ascii_lowercase())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn pattern_label(folder: &str) -> String {
    let (left, right) = folder.split_once('@').unwrap_or(("", folder));
    let part = title_words(right.trim_start_matches('_'));
    let bpm = left
        .split_once('-')
        .map(|(bpm, _)| bpm)
        .or_else(|| (!left.is_empty()).then_some(left))
        .filter(|bpm| bpm.chars().all(|c| c.is_ascii_digit()));
    match (bpm, part.is_empty()) {
        (Some(bpm), false) => format!("{bpm} {part}"),
        (Some(bpm), true) => bpm.to_owned(),
        (None, false) => part,
        (None, true) => title_words(folder),
    }
}

/// Emits the internal Lua groove-player script for `patterns`, capped at
/// [`MAX_PATTERNS`]. `None` when the library has no playable groove files.
#[must_use]
pub fn player_script(patterns: &[Pattern]) -> Option<String> {
    let patterns: Vec<&Pattern> = patterns
        .iter()
        .filter(|p| !p.variations.is_empty())
        .take(MAX_PATTERNS)
        .collect();
    if patterns.is_empty() {
        return None;
    }
    let mut src = String::from(
        "-- KONTRA Toontrack EZX MIDI groove player. Triggered by reserved\n\
         -- face CCs; all other controllers and all notes pass through.\n\
         local PATTERNS = {\n",
    );
    for pattern in patterns {
        src.push_str("{");
        for variation in &pattern.variations {
            // Each variation is `{ length_beats, {note}, {note}, ... }`.
            let _ = write!(src, "{{{:.4},", variation.length);
            for note in &variation.notes {
                let _ = write!(
                    src,
                    "{{{:.4},{},{},{:.4}}},",
                    note.start, note.key, note.velocity, note.duration
                );
            }
            src.push_str("},\n");
        }
        src.push_str("},\n");
    }
    let _ = write!(
        src,
        "}}\nlocal CC_BASE, CC_STOP, CC_NEXT, CC_PREV = {PLAYER_CC_BASE}, {PLAYER_CC_STOP}, {PLAYER_CC_NEXT}, {PLAYER_CC_PREV}\n"
    );
    src.push_str(
        r#"local playing = false
local current = nil
local variation = 1
local generation = 0

local function stop()
  generation = generation + 1
  playing = false
end

local function start()
  stop()
  if current == nil then return end
  local pattern = PATTERNS[current]
  if not pattern or #pattern == 0 then return end
  variation = ((variation - 1) % #pattern) + 1
  local variation_data = pattern[variation]
  local length = variation_data[1]
  local sequence = variation_data
  playing = true
  local mine = generation
  spawn(function()
    while playing and mine == generation do
      local at = 0
      for i = 2, #sequence do
        if not playing or mine ~= generation then return end
        local event = sequence[i]
        local when = event[1]
        if when > at then
          waitBeat(when - at)
          at = when
        end
        if not playing or mine ~= generation then return end
        playNote(event[2], event[3], beat2ms(event[4]))
      end
      -- Wait out the file's trailing silent beats before looping.
      if length > at then
        waitBeat(length - at)
      end
    end
  end)
end

function onController(e)
  local cc = e.controller
  local value = e.value or 0
  if cc == CC_STOP then
    if value >= 64 then stop() end
    return
  end
  if cc == CC_NEXT or cc == CC_PREV then
    if value >= 64 and current ~= nil then
      local pattern = PATTERNS[current]
      if pattern and #pattern > 0 then
        if cc == CC_NEXT then
          variation = (variation % #pattern) + 1
        else
          variation = ((variation - 2) % #pattern) + 1
        end
        start()
      end
    end
    return
  end
  local index = cc - CC_BASE + 1
  if index >= 1 and index <= #PATTERNS then
    if value >= 64 then
      if current == index and playing then
        stop()
      else
        current = index
        variation = 1
        start()
      end
    elseif current == index then
      stop()
    end
    return
  end
  postEvent(e)
end
"#,
    );
    Some(src)
}

/// Parses SMF Type 0/1 note on/off pairs into beats (quarter notes) relative
/// to the start of the file. Tempo/meta events are ignored; the host tempo
/// drives playback.
#[must_use]
pub fn parse_smf_notes(bytes: &[u8]) -> Vec<Note> {
    parse_smf(bytes).0
}

/// Note events and the written length (through End-of-Track) in beats.
fn parse_smf(bytes: &[u8]) -> (Vec<Note>, f64) {
    let Some((mut notes, mut length)) = parse_smf_inner(bytes) else {
        return (Vec::new(), 0.0);
    };
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
    for note in &notes {
        length = length.max(note.start + note.duration);
    }
    (notes, length)
}

fn parse_smf_inner(bytes: &[u8]) -> Option<(Vec<Note>, f64)> {
    if bytes.get(0..4) != Some(b"MThd") || bytes.len() < 14 {
        return None;
    }
    let header_len = u32::from_be_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    let tracks = u16::from_be_bytes(bytes.get(10..12)?.try_into().ok()?) as usize;
    let division = u16::from_be_bytes(bytes.get(12..14)?.try_into().ok()?);
    if division == 0 || division & 0x8000 != 0 {
        return None;
    }
    let tpq = f64::from(division);
    let mut pos = 8usize.checked_add(header_len)?;
    let mut out = Vec::new();
    let mut length = 0.0f64;
    for _ in 0..tracks {
        if bytes.get(pos..pos + 4) != Some(b"MTrk") {
            break;
        }
        let len = u32::from_be_bytes(bytes.get(pos + 4..pos + 8)?.try_into().ok()?) as usize;
        pos = pos.checked_add(8)?;
        let end = pos.checked_add(len)?.min(bytes.len());
        let mut tick = 0u64;
        let mut running = 0u8;
        let mut open: HashMap<(u8, u8), (u64, u8)> = HashMap::new();
        let mut last_tick = 0u64;
        while pos < end {
            let delta = read_vlq(bytes, &mut pos, end)?;
            tick = tick.saturating_add(u64::from(delta));
            last_tick = last_tick.max(tick);
            let first = *bytes.get(pos)?;
            let status = if first & 0x80 != 0 {
                pos += 1;
                if first < 0xf0 {
                    running = first;
                }
                first
            } else {
                running
            };
            if status == 0 {
                break;
            }
            let channel = status & 0x0f;
            match status & 0xf0 {
                0x90 => {
                    let note = *bytes.get(pos)? & 0x7f;
                    let velocity = *bytes.get(pos + 1)? & 0x7f;
                    pos += 2;
                    if velocity > 0 {
                        open.insert((channel, note), (tick, velocity));
                    } else if let Some((start, vel)) = open.remove(&(channel, note)) {
                        let duration = ((tick.saturating_sub(start)) as f64 / tpq).max(0.05);
                        out.push(Note {
                            start: start as f64 / tpq,
                            key: note,
                            velocity: vel,
                            duration,
                        });
                    }
                }
                0x80 => {
                    let note = *bytes.get(pos)? & 0x7f;
                    pos += 2;
                    if let Some((start, vel)) = open.remove(&(channel, note)) {
                        let duration = ((tick.saturating_sub(start)) as f64 / tpq).max(0.05);
                        out.push(Note {
                            start: start as f64 / tpq,
                            key: note,
                            velocity: vel,
                            duration,
                        });
                    }
                }
                0xa0 | 0xb0 | 0xe0 => pos = pos.checked_add(2)?,
                0xc0 | 0xd0 => pos = pos.checked_add(1)?,
                0xf0 => {
                    if status == 0xff {
                        let _kind = *bytes.get(pos)?;
                        pos += 1;
                        let len = read_vlq(bytes, &mut pos, end)? as usize;
                        pos = pos.checked_add(len)?;
                    } else if status == 0xf0 || status == 0xf7 {
                        let len = read_vlq(bytes, &mut pos, end)? as usize;
                        pos = pos.checked_add(len)?;
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        for ((_, note), (start, vel)) in open {
            let duration = ((last_tick.saturating_sub(start)) as f64 / tpq).max(0.05);
            out.push(Note {
                start: start as f64 / tpq,
                key: note,
                velocity: vel,
                duration,
            });
        }
        length = length.max(last_tick as f64 / tpq);
        pos = end;
    }
    Some((out, length))
}

fn read_vlq(bytes: &[u8], pos: &mut usize, end: usize) -> Option<u32> {
    let mut value = 0u32;
    for _ in 0..4 {
        if *pos >= end {
            return None;
        }
        let b = *bytes.get(*pos)?;
        *pos += 1;
        value = (value << 7) | u32::from(b & 0x7f);
        if b & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_name_patterns_by_bpm_and_part() {
        assert_eq!(pattern_label("155-S032@VERSE"), "155 Verse");
        assert_eq!(pattern_label("185-S023@PRE_CHORUS"), "185 Pre Chorus");
        assert_eq!(pattern_label("190-S016@FILLS"), "190 Fills");
        assert_eq!(pattern_label("midi-pack"), "Midi Pack");
    }

    #[test]
    fn smf_parser_reads_meta_running_status_and_note_off_velocity_zero() {
        let mut track = Vec::new();
        // Tempo meta event at delta 0.
        track.extend([0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20]);
        // Note on C2 velocity 127 at 0, note off via velocity 0 after 96 ticks.
        track.extend([0x00, 0x90, 0x24, 0x7f, 0x60, 0x24, 0x00]);
        // Running-status note on D2 velocity 100 at tick 96, off after 48.
        track.extend([0x00, 0x3e, 0x64, 0x30, 0x3e, 0x00]);
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
        bytes.extend(u32::try_from(track.len()).unwrap().to_be_bytes());
        bytes.extend(&track);
        let notes = parse_smf_notes(&bytes);
        assert_eq!(notes.len(), 2);
        assert_eq!((notes[0].key, notes[0].velocity), (36, 127));
        assert!((notes[0].start - 0.0).abs() < 1e-9);
        assert!((notes[0].duration - 0.2).abs() < 1e-9);
        assert_eq!((notes[1].key, notes[1].velocity), (62, 100));
        assert!((notes[1].start - 0.2).abs() < 1e-9);
        assert!((notes[1].duration - 0.1).abs() < 1e-9);
    }

    #[test]
    fn player_script_embeds_patterns_and_cc_triggers() {
        let patterns = vec![Pattern {
            name: "155 Verse".into(),
            folder: PathBuf::from("155-S032@VERSE"),
            variations: vec![Variation {
                name: "Variation_01".into(),
                path: PathBuf::from("155-S032@VERSE/Variation_01.mid"),
                notes: vec![Note {
                    start: 0.0,
                    key: 36,
                    velocity: 110,
                    duration: 0.25,
                }],
                length: 1.0,
            }],
        }];
        let script = player_script(&patterns).unwrap();
        assert!(script.contains("local PATTERNS"));
        assert!(script.contains("{0.0000,36,110,0.2500}"));
        assert!(script.contains("function onController"));
        assert!(script.contains("postEvent(e)"));
        assert!(player_script(&[]).is_none());
    }

    #[test]
    fn player_keeps_pack_patterns_beyond_twenty_and_controls_stay_above_them() {
        let pattern = |i: usize| Pattern {
            name: format!("Pattern {i}"),
            folder: PathBuf::from(format!("{i:03}@TEST")),
            variations: vec![Variation {
                name: "Variation_01".into(),
                path: PathBuf::from(format!("{i:03}@TEST/Variation_01.mid")),
                notes: vec![Note {
                    start: 0.0,
                    key: 36,
                    velocity: 100,
                    duration: 0.25,
                }],
                length: 1.0,
            }],
        };
        let patterns: Vec<Pattern> = (0..24).map(pattern).collect();
        let script = player_script(&patterns).unwrap();
        assert!(
            script.contains("Pattern") || script.matches("{0.0000,36,100,0.2500}").count() == 24
        );
        assert!(MAX_PATTERNS >= 24);
        assert!(usize::from(PLAYER_CC_STOP - PLAYER_CC_BASE) >= MAX_PATTERNS);
        assert!(PLAYER_CC_NEXT > PLAYER_CC_STOP);
        assert!(PLAYER_CC_PREV > PLAYER_CC_NEXT);
        assert!(PLAYER_CC_MIXER > PLAYER_CC_PREV);
        assert!(PLAYER_CC_PIECES > PLAYER_CC_MIXER);
    }
}
