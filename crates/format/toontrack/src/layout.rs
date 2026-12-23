//! `GraphicsV3/KitLayout` parser and kit picture resolver (F10, B18 of
//! `docs/specs/toontrack-format.md`).
//!
//! Coordinates (`Coords`) are offsets in source pixels from the center of
//! `Background.png` (+X right, +Y down). `StandCoords` is relative to the
//! drum's horizontal center and top edge. `Angle` selects the perspective
//! suffix (`1` = `_L45`/`_L`, `2` = `_C`/`_C45`, `3` = `_R45`/`_R`).
//! `EdgeDetection` carries `(alpha_threshold, contour_step)`, defaulting to
//! `(220, 7)` so semi-transparent drop shadows are excluded from click hits.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use kontra_format::io::ReadAt;

use crate::config::Unknowns;
use crate::text::{self, Node, TextError};
use crate::ttfs;

/// Default `EdgeDetection` values (`threshold`, `step`) per B18.
pub const DEFAULT_EDGE_THRESHOLD: u8 = 220;
pub const DEFAULT_EDGE_STEP: u8 = 7;

/// Alpha-threshold hit-mask parameters (`EdgeDetection a b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeDetection {
    /// Minimum alpha (`0..=255`) considered inside the drum outline.
    pub threshold: u8,
    /// Contour sampling step in pixels.
    pub step: u8,
}

impl Default for EdgeDetection {
    fn default() -> Self {
        Self {
            threshold: DEFAULT_EDGE_THRESHOLD,
            step: DEFAULT_EDGE_STEP,
        }
    }
}

/// One clickable/highlighted articulation inside a [`LayoutDrum`].
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutArt {
    /// Pad name matching `uberconf` / `KitPad::name` (e.g. `"snareR"`, `"ride4BL"`).
    pub pad: String,
    /// Highlight overlay PNG stem, if any (empty or numeric flags mean none).
    pub hilite: Option<String>,
    pub generate_hilite: bool,
    pub generate_hilite_value: i32,
    /// Top-left offset of the highlight overlay inside the drum rect.
    pub hilite_coords: [i32; 2],
    pub hit_area_coords: [i32; 2],
    pub velocity: f32,
}

impl Default for LayoutArt {
    fn default() -> Self {
        Self {
            pad: String::new(),
            hilite: None,
            generate_hilite: false,
            generate_hilite_value: 40,
            hilite_coords: [0, 0],
            hit_area_coords: [0, 0],
            velocity: 1.0,
        }
    }
}

/// One alternative drum entry inside a [`LayoutPosition`].
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutDrum {
    /// Drum code matching `uberconf` (`"1822GMS"`, `"14LBB1"`), or `"None"`.
    pub id: String,
    /// Alternative ordinal (`-1` = unloaded/empty).
    pub alt: i32,
    pub background: Option<String>,
    pub stand: Option<String>,
    pub animations: Vec<String>,
    pub state_animation: Option<String>,
    pub background_z: Option<i32>,
    pub stand_z: Option<i32>,
    pub stand_coords: Option<[i32; 2]>,
    pub animation_coords: [i32; 2],
    pub state_anim_coords: [i32; 2],
    pub prop_butt_coords: [i32; 2],
    pub animation_speed: [i32; 2],
    pub edge_detection: EdgeDetection,
    /// Sorted `[x0, y0, x1, y1]` small preview crop rectangle.
    pub crop_small_image: Option<[i32; 4]>,
    pub arts: Vec<LayoutArt>,
}

impl LayoutDrum {
    /// Whether this entry represents the empty/unloaded slot (`None -1`).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.alt < 0 || self.id.eq_ignore_ascii_case("None")
    }
}

/// One kit position in `KitLayout`.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutPosition {
    pub name: String,
    pub index: i32,
    /// Position category (`"Kick"`, `"Snare"`, `"Hihat"`, `"Tom"`, `"Cymbal"`, `"Percussion"`).
    pub kind: String,
    /// Center offset from the center of `Background.png` (`+X` right, `+Y` down).
    pub coords: [i32; 2],
    /// Stand offset relative to the drum's horizontal center and top edge.
    pub stand_coords: [i32; 2],
    /// Perspective variant `1..=3` (`1` left, `2` center, `3` right).
    pub angle: u8,
    pub background_z: i32,
    pub stand_z: i32,
    pub pos_color_correction: [i32; 3],
    pub stand_color_correction: [i32; 3],
    pub brightness: [i32; 2],
    pub opacity: i32,
    /// Offset of the flat EZX2 white hit-flash PNG from the drum frame.
    pub hit_flash_offset: [i32; 2],
    pub drums: Vec<LayoutDrum>,
}

impl LayoutPosition {
    /// Finds the layout entry for drum code `code` (case-insensitive).
    #[must_use]
    pub fn drum(&self, code: &str) -> Option<&LayoutDrum> {
        self.drums.iter().find(|d| d.id.eq_ignore_ascii_case(code))
    }
}

/// Parsed `GraphicsV3/KitLayout`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KitLayout {
    pub positions: Vec<LayoutPosition>,
    pub ezx_id: Option<String>,
    pub color_correction: [i32; 4],
    /// Parsed from EZDrummer 2's flat `GraphicsV2/KitLayout` rather than the
    /// SD3-style `Position { … }` grammar. Its pictures live in `GraphicsV2`.
    pub legacy_v2: bool,
    pub unknown: Unknowns,
}

fn int_arg(node: &Node, index: usize) -> Option<i32> {
    node.num(index).map(|v| v.round() as i32)
}

fn pair_i32(node: &Node) -> [i32; 2] {
    [int_arg(node, 0).unwrap_or(0), int_arg(node, 1).unwrap_or(0)]
}

fn triple_i32(node: &Node) -> [i32; 3] {
    [
        int_arg(node, 0).unwrap_or(0),
        int_arg(node, 1).unwrap_or(0),
        int_arg(node, 2).unwrap_or(0),
    ]
}

fn non_empty_arg(node: &Node) -> Option<String> {
    node.arg(0)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Parses `KitLayout` bytes using the shared Toontrack config tokenizer.
///
/// # Errors
/// Returns [`TextError`] when the block grammar is malformed.
pub fn parse_bytes(bytes: &[u8]) -> Result<KitLayout, TextError> {
    let nodes = text::parse_bytes(bytes)?;
    Ok(parse_nodes(&nodes))
}

/// Parses `KitLayout` text.
///
/// # Errors
/// Returns [`TextError`] when the block grammar is malformed.
pub fn parse(src: &str) -> Result<KitLayout, TextError> {
    parse_bytes(src.as_bytes())
}

/// Builds a [`KitLayout`] from already-tokenized [`Node`]s.
#[must_use]
pub fn parse_nodes(nodes: &[Node]) -> KitLayout {
    let mut layout = KitLayout::default();
    for n in nodes {
        match n.key() {
            "Position" => layout
                .positions
                .push(parse_position(n, &mut layout.unknown)),
            "EZXId" => layout.ezx_id = non_empty_arg(n),
            "ColorCorrection" => {
                layout.color_correction = [
                    int_arg(n, 0).unwrap_or(0),
                    int_arg(n, 1).unwrap_or(0),
                    int_arg(n, 2).unwrap_or(0),
                    int_arg(n, 3).unwrap_or(0),
                ];
            }
            _ => layout
                .unknown
                .0
                .push(("KitLayout".into(), n.key().to_owned(), n.line)),
        }
    }
    layout
}

fn parse_position(n: &Node, unknown: &mut Unknowns) -> LayoutPosition {
    let mut pos = LayoutPosition {
        name: n.arg(0).unwrap_or_default().to_owned(),
        index: int_arg(n, 1).unwrap_or(0),
        kind: String::new(),
        coords: [0, 0],
        stand_coords: [0, 0],
        angle: 2,
        background_z: 0,
        stand_z: -1,
        pos_color_correction: [0, 0, 0],
        stand_color_correction: [0, 0, 0],
        brightness: [0, 0],
        opacity: 100,
        hit_flash_offset: [0, 0],
        drums: Vec::new(),
    };
    for c in n.children() {
        match c.key() {
            "Type" => pos.kind = c.arg(0).unwrap_or_default().to_owned(),
            "Coords" => pos.coords = pair_i32(c),
            "StandCoords" => pos.stand_coords = pair_i32(c),
            "Angle" => pos.angle = int_arg(c, 0).unwrap_or(2).clamp(1, 3) as u8,
            "BackgroundZ" => pos.background_z = int_arg(c, 0).unwrap_or(0),
            "StandZ" => pos.stand_z = int_arg(c, 0).unwrap_or(-1),
            "PosColorCorrection" => pos.pos_color_correction = triple_i32(c),
            "StandColorCorrection" => pos.stand_color_correction = triple_i32(c),
            "Brightness" => pos.brightness = pair_i32(c),
            "Opacity" => pos.opacity = int_arg(c, 0).unwrap_or(100),
            "Drum" => pos.drums.push(parse_drum(c, &pos.name, unknown)),
            _ => unknown.0.push((
                format!("KitLayout.Position {}", pos.name),
                c.key().to_owned(),
                c.line,
            )),
        }
    }
    pos
}

fn parse_drum(n: &Node, pos_name: &str, unknown: &mut Unknowns) -> LayoutDrum {
    let mut drum = LayoutDrum {
        id: n.arg(0).unwrap_or_default().to_owned(),
        alt: int_arg(n, 1).unwrap_or(0),
        background: None,
        stand: None,
        animations: Vec::new(),
        state_animation: None,
        background_z: None,
        stand_z: None,
        stand_coords: None,
        animation_coords: [0, 0],
        state_anim_coords: [0, 0],
        prop_butt_coords: [0, 0],
        animation_speed: [0, 1],
        edge_detection: EdgeDetection::default(),
        crop_small_image: None,
        arts: Vec::new(),
    };
    for c in n.children() {
        match c.key() {
            "Background" => drum.background = non_empty_arg(c),
            "Stand" => drum.stand = non_empty_arg(c),
            "Animation" => {
                if let Some(a) = non_empty_arg(c) {
                    drum.animations.push(a);
                }
            }
            "StateAnimation" => drum.state_animation = non_empty_arg(c),
            "SelectionAnimation" | "AnimationHilite" => {}
            "BackgroundZ" => drum.background_z = int_arg(c, 0),
            "StandZ" => drum.stand_z = int_arg(c, 0),
            "StandCoords" => drum.stand_coords = Some(pair_i32(c)),
            "AnimationCoords" => drum.animation_coords = pair_i32(c),
            "StateAnimCoords" => drum.state_anim_coords = pair_i32(c),
            "PropButtCoords" => drum.prop_butt_coords = pair_i32(c),
            "AnimationSpeed" => drum.animation_speed = pair_i32(c),
            "EdgeDetection" => {
                let threshold = int_arg(c, 0)
                    .unwrap_or(i32::from(DEFAULT_EDGE_THRESHOLD))
                    .clamp(0, 255) as u8;
                let step = int_arg(c, 1)
                    .unwrap_or(i32::from(DEFAULT_EDGE_STEP))
                    .clamp(0, 255) as u8;
                drum.edge_detection = EdgeDetection { threshold, step };
            }
            "CropSmallImage" => {
                let x0 = int_arg(c, 0).unwrap_or(0);
                let y0 = int_arg(c, 1).unwrap_or(0);
                let x1 = int_arg(c, 2).unwrap_or(0);
                let y1 = int_arg(c, 3).unwrap_or(0);
                drum.crop_small_image = Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]);
            }
            "Art" => drum.arts.push(parse_art(c, pos_name, &drum.id, unknown)),
            _ => unknown.0.push((
                format!("KitLayout.Position {pos_name}.Drum {}", drum.id),
                c.key().to_owned(),
                c.line,
            )),
        }
    }
    drum
}

fn parse_art(n: &Node, pos_name: &str, drum_id: &str, unknown: &mut Unknowns) -> LayoutArt {
    let mut art = LayoutArt {
        pad: n.arg(0).unwrap_or_default().to_owned(),
        ..LayoutArt::default()
    };
    for c in n.children() {
        match c.key() {
            "Hilite" => {
                // Some entries write `Hilite 0` / `Hilite 1` / `Hilite ""` instead of a PNG stem.
                art.hilite = non_empty_arg(c).filter(|s| s != "0" && s != "1");
            }
            "GenerateHilite" => art.generate_hilite = int_arg(c, 0).unwrap_or(0) != 0,
            "GenerateHiliteValue" => art.generate_hilite_value = int_arg(c, 0).unwrap_or(40),
            "HiliteCoords" => art.hilite_coords = pair_i32(c),
            "HitAreaCoords" => art.hit_area_coords = pair_i32(c),
            "Velocity" => art.velocity = c.num(0).unwrap_or(1.0) as f32,
            _ => unknown.0.push((
                format!(
                    "KitLayout.Position {pos_name}.Drum {drum_id}.Art {}",
                    art.pad
                ),
                c.key().to_owned(),
                c.line,
            )),
        }
    }
    art
}

/// Index of all PNG files under a library's `GraphicsV3` folder, for O(1)
/// case-insensitive stem and angle-suffix resolution.
#[derive(Clone, Debug, Default)]
pub struct GraphicsIndex {
    /// Relative folder name under the library (`"GraphicsV3"`).
    prefix: String,
    /// Lowercased relative stem (without `.png`, forward slashes) -> library-relative path.
    by_rel: HashMap<String, String>,
    /// Lowercased basename (without `.png`) -> library-relative paths (sorted).
    by_base: HashMap<String, Vec<String>>,
}

const GRAPHICS_FOLDERS: [&str; 3] = ["GraphicsV3", "GraphicsV2", "Graphics"];

impl GraphicsIndex {
    /// Scans `<lib_dir>/{GraphicsV3,GraphicsV2,Graphics}` (directory or packed
    /// `ttfs` archive) for PNG files.
    #[must_use]
    pub fn scan(lib_dir: &Path) -> Option<Self> {
        for folder in GRAPHICS_FOLDERS {
            let candidate = lib_dir.join(folder);
            if candidate.is_dir() {
                return Some(Self::scan_dir(folder, &candidate));
            }
            if candidate.is_file()
                && let Some(idx) = Self::scan_ttfs(folder, &candidate)
            {
                return Some(idx);
            }
        }
        None
    }

    /// Scans the `GraphicsV2` folder specifically (for EZDrummer 2 layouts).
    #[must_use]
    pub fn scan_v2(lib_dir: &Path) -> Option<Self> {
        let candidate = lib_dir.join("GraphicsV2");
        if candidate.is_dir() {
            return Some(Self::scan_dir("GraphicsV2", &candidate));
        }
        if candidate.is_file() {
            return Self::scan_ttfs("GraphicsV2", &candidate);
        }
        None
    }

    fn scan_dir(prefix: &str, root: &Path) -> Self {
        let mut index = Self {
            prefix: prefix.to_owned(),
            by_rel: HashMap::new(),
            by_base: HashMap::new(),
        };
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                if p.is_dir() {
                    stack.push(p);
                } else if p
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("png"))
                    && let Ok(rel) = p.strip_prefix(root)
                {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    index.insert_entry(&rel_str);
                }
            }
        }
        index
    }

    fn scan_ttfs(prefix: &str, archive: &Path) -> Option<Self> {
        let f = File::open(archive).ok()?;
        let len = f.metadata().ok()?.len();
        let members = ttfs::index(&f, len).ok()?;
        let mut index = Self {
            prefix: prefix.to_owned(),
            by_rel: HashMap::new(),
            by_base: HashMap::new(),
        };
        for m in members {
            let norm = m.path.replace('\\', "/");
            if norm
                .rsplit('.')
                .next()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
            {
                index.insert_entry(&norm);
            }
        }
        (!index.by_rel.is_empty()).then_some(index)
    }

    fn insert_entry(&mut self, rel_str: &str) {
        let stem = rel_str
            .strip_suffix(".png")
            .or_else(|| rel_str.strip_suffix(".PNG"))
            .unwrap_or(rel_str);
        let lib_rel = format!("{}/{rel_str}", self.prefix);
        let key = stem.to_ascii_lowercase();
        self.by_rel.insert(key.clone(), lib_rel.clone());
        if let Some(base) = key.rsplit('/').next() {
            self.by_base
                .entry(base.to_owned())
                .or_default()
                .push(lib_rel);
        }
    }

    /// Builds an index directly from a list of library-relative PNG paths
    /// (for synthetic tests without touching disk).
    #[must_use]
    pub fn from_paths<'a>(prefix: &str, paths: impl IntoIterator<Item = &'a str>) -> Self {
        let mut index = Self {
            prefix: prefix.to_owned(),
            by_rel: HashMap::new(),
            by_base: HashMap::new(),
        };
        let pfx = format!("{prefix}/");
        for p in paths {
            let norm = p.replace('\\', "/");
            let rel = norm.strip_prefix(&pfx).unwrap_or(&norm);
            let stem = rel
                .strip_suffix(".png")
                .or_else(|| rel.strip_suffix(".PNG"))
                .unwrap_or(rel);
            let key = stem.to_ascii_lowercase();
            index.by_rel.insert(key.clone(), norm.clone());
            if let Some(base) = key.rsplit('/').next() {
                index.by_base.entry(base.to_owned()).or_default().push(norm);
            }
        }
        index
    }

    /// Resolves `Background.png` if present.
    #[must_use]
    pub fn background(&self) -> Option<&str> {
        self.by_rel.get("background").map(String::as_str)
    }

    /// Resolves a `KitLayout` picture name (`"1822GMS-Clear_Background"`,
    /// `"Sabian/CrashM_Animation"`, `"SnareStand"`) for `angle` (`1..=3`)
    /// and optional category subfolder hint (`"Kick"`, `"Snare"`, `"Cymbal"`, …).
    #[must_use]
    pub fn resolve(&self, name: &str, angle: u8, hint: Option<&str>) -> Option<&str> {
        let clean = name.trim().replace('\\', "/");
        if clean.is_empty() {
            return None;
        }
        let suffixes: &[&str] = match angle {
            1 => &["_L45", "_L", "", "_C"],
            3 => &["_R45", "_R", "", "_C"],
            _ => &["_C", "_C45", ""],
        };
        let hint_lower = hint.map(str::to_ascii_lowercase);
        for sfx in suffixes {
            let cand = format!("{clean}{sfx}").to_ascii_lowercase();
            if let Some(p) = self.by_rel.get(&cand) {
                return Some(p.as_str());
            }
            if let Some(h) = &hint_lower {
                let hinted = format!("{h}/{cand}");
                if let Some(p) = self.by_rel.get(&hinted) {
                    return Some(p.as_str());
                }
            }
            if cand.contains('/') {
                let tail = format!("/{cand}");
                if let Some((_, p)) = self.by_rel.iter().find(|(k, _)| k.ends_with(&tail)) {
                    return Some(p.as_str());
                }
            } else if let Some(matches) = self.by_base.get(&cand) {
                if let Some(h) = &hint_lower {
                    let needle = format!("/{h}/");
                    if let Some(p) = matches
                        .iter()
                        .find(|p| p.to_ascii_lowercase().contains(&needle))
                    {
                        return Some(p.as_str());
                    }
                }
                if let Some(p) = matches.first() {
                    return Some(p.as_str());
                }
            }
        }
        None
    }

    /// Resolves a stand picture for `name` at `angle`, falling back to
    /// position-named stands (`<pos_name>-Stativ`, `<pos_name>Stand`) when an
    /// authored stand stem is absent from disk (e.g. `SL-Avatar` Cowbell's
    /// `PercussionStand_C` -> `Stand/Cowbell-Stativ.png`).
    #[must_use]
    pub fn resolve_stand(&self, name: &str, angle: u8, pos_name: &str) -> Option<&str> {
        if let Some(hit) = self.resolve(name, angle, Some("Stand")) {
            return Some(hit);
        }
        let pos = pos_name.trim();
        if name.trim().is_empty() || pos.is_empty() {
            return None;
        }
        for fallback in [format!("{pos}-Stativ"), format!("{pos}Stand")] {
            if let Some(hit) = self.resolve(&fallback, angle, Some("Stand")) {
                return Some(hit);
            }
        }
        None
    }
}

type TtfsEntryMap = HashMap<String, (u64, u64)>;

struct CachedTtfsIndex {
    stamp: (Option<SystemTime>, u64),
    entries: Arc<TtfsEntryMap>,
}

static TTFS_INDEX_CACHE: LazyLock<Mutex<HashMap<PathBuf, CachedTtfsIndex>>> =
    LazyLock::new(Mutex::default);

fn cached_ttfs_index(archive: &Path) -> Option<Arc<TtfsEntryMap>> {
    let meta = std::fs::metadata(archive).ok()?;
    if !meta.is_file() {
        return None;
    }
    let stamp = (meta.modified().ok(), meta.len());
    {
        let guard = TTFS_INDEX_CACHE
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(hit) = guard.get(archive)
            && hit.stamp == stamp
        {
            return Some(Arc::clone(&hit.entries));
        }
    }
    let f = File::open(archive).ok()?;
    let members = ttfs::index(&f, stamp.1).ok()?;
    let mut map = HashMap::with_capacity(members.len());
    for m in members {
        let key = m.path.replace('\\', "/").to_ascii_lowercase();
        map.insert(key, (m.offset, m.size));
    }
    let entries = Arc::new(map);
    let mut guard = TTFS_INDEX_CACHE
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if guard.len() >= 16 {
        guard.clear();
    }
    guard.insert(
        archive.to_path_buf(),
        CachedTtfsIndex {
            stamp,
            entries: Arc::clone(&entries),
        },
    );
    Some(entries)
}

/// Bytes of `<lib_dir>/<folder>/KitLayout` (loose directory file or packed
/// inside a `ttfs` graphics archive).
fn layout_bytes(lib_dir: &Path, folder: &str) -> Option<Vec<u8>> {
    let loose = lib_dir.join(folder).join("KitLayout");
    if loose.is_file()
        && let Ok(bytes) = std::fs::read(loose)
    {
        return Some(bytes);
    }
    read_ttfs_slice(&lib_dir.join(folder), "KitLayout", None)
}

/// Reads and parses `<lib_dir>/{GraphicsV3,GraphicsV2,Graphics}/KitLayout`
/// (loose directory file or packed inside a `ttfs` graphics archive).
///
/// EZDrummer 2 libraries ship a flat `GraphicsV2/KitLayout` paired with flat
/// `GraphicsV2/*.png` artwork; when present in that older grammar it is
/// preferred over the SD3-style `GraphicsV3/KitLayout` (whose SD3 piece names
/// have no pictures in those libraries).
#[must_use]
pub fn read_layout(lib_dir: &Path) -> Option<KitLayout> {
    if let Some(bytes) = layout_bytes(lib_dir, "GraphicsV2")
        && looks_legacy_v2(&bytes)
    {
        let mut v3_kinds = HashMap::new();
        if let Some(v3) = layout_bytes(lib_dir, "GraphicsV3")
            && let Ok(layout) = parse_bytes(&v3)
        {
            for p in layout.positions {
                v3_kinds.insert(p.name.to_ascii_lowercase(), p.kind);
            }
        }
        if let Some(layout) = parse_legacy_v2(&bytes, lib_dir, &v3_kinds) {
            return Some(layout);
        }
    }
    for folder in GRAPHICS_FOLDERS {
        if let Some(bytes) = layout_bytes(lib_dir, folder)
            && let Ok(layout) = parse_bytes(&bytes)
        {
            return Some(layout);
        }
    }
    None
}

fn legacy_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// Whether `bytes` start with EZDrummer 2's quoted-position layout line.
fn looks_legacy_v2(bytes: &[u8]) -> bool {
    legacy_text(bytes).lines().any(|line| {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            return false;
        }
        line.starts_with('"')
    })
}

fn read_png_size(lib_dir: &Path, rel: &str) -> Option<(u32, u32)> {
    let b = read_asset_prefix(lib_dir, rel, 24)?;
    if b.get(..8) != Some(b"\x89PNG\r\n\x1a\n".as_slice())
        || b.get(12..16) != Some(b"IHDR".as_slice())
    {
        return None;
    }
    let w = u32::from_be_bytes([*b.get(16)?, *b.get(17)?, *b.get(18)?, *b.get(19)?]);
    let h = u32::from_be_bytes([*b.get(20)?, *b.get(21)?, *b.get(22)?, *b.get(23)?]);
    (w > 0 && h > 0).then_some((w, h))
}

/// Bounding box `(x0, y0, x1, y1)` of the non-black pixels of the EZDrummer 2
/// `GraphicsV2/Background.png`. That picture is a content image padded with
/// black inside a larger canvas, while the flat layout coordinates are
/// relative to the content image's top-left corner.
fn background_content_bbox(lib_dir: &Path) -> Option<(u32, u32, u32, u32)> {
    let bytes = read_asset_bytes(lib_dir, "GraphicsV2/Background.png")?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (color, _) = reader.output_color_type();
    let channels = color.samples();
    let mut rows: Vec<u32> = Vec::new();
    let mut cols: Vec<u32> = Vec::new();
    let mut width = 0usize;
    let mut y = 0u32;
    loop {
        let Ok(Some(row)) = reader.next_row() else {
            break;
        };
        if cols.is_empty() {
            width = row.data().len() / channels;
            cols.resize(width, 0);
        }
        let mut count = 0u32;
        for (x, pixel) in row.data().chunks_exact(channels).enumerate() {
            if pixel.iter().any(|&v| v > 0) {
                count = count.saturating_add(1);
                if let Some(c) = cols.get_mut(x) {
                    *c = c.saturating_add(1);
                }
            }
        }
        rows.push(count);
        y = y.saturating_add(1);
    }
    if rows.is_empty() || width == 0 {
        return None;
    }
    // A few EZX2 backgrounds carry a thin unrelated artifact band at the
    // canvas edge (e.g. Hard Rock's top 5 rows above a black gap). The layout
    // coordinates anchor to the main photo rectangle, so pick the longest
    // contiguous run of rows/columns with meaningful content.
    let run = |counts: &[u32], threshold: u32| -> Option<(usize, usize)> {
        let (mut best, mut start) = ((0usize, 0usize), None);
        for (i, &c) in counts.iter().enumerate() {
            if c >= threshold {
                if start.is_none() {
                    start = Some(i);
                }
                if let Some(s) = start
                    && i + 1 - s > best.1.saturating_sub(best.0)
                {
                    best = (s, i + 1);
                }
            } else {
                start = None;
            }
        }
        (best.1 > best.0).then_some(best)
    };
    let (y0, y1) = run(&rows, (width as u32 / 20).max(1))?;
    let (x0, x1) = run(&cols, (rows.len() as u32 / 20).max(1))?;
    Some((
        u32::try_from(x0).ok()?,
        u32::try_from(y0).ok()?,
        u32::try_from(x1.saturating_sub(1)).ok()?,
        u32::try_from(y1.saturating_sub(1)).ok()?,
    ))
}

/// Whether the first frame of a cymbal PNG has a narrow top stem/felt
/// section before the cymbal edge widens. EZDrummer 2 cymbals drawn with a
/// built-in felt/nut need to sit slightly higher on their background stand
/// so that felt overlaps the stand's own wingnut; a china with a wide top row
/// (no built-in top felt) must not move.
fn has_top_stem(lib_dir: &Path, rel: &str, height: u32, frames: u32) -> bool {
    let Some(bytes) = read_asset_bytes(lib_dir, rel) else {
        return false;
    };
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let (color, _) = reader.output_color_type();
    let channels = color.samples();
    let alpha_channel = matches!(color, png::ColorType::Rgba | png::ColorType::GrayscaleAlpha);
    let frame_h = (height / frames.max(1)).max(1);
    let mut y = 0u32;
    let mut narrow_rows = 0u32;
    loop {
        let Ok(Some(row)) = reader.next_row() else {
            break;
        };
        if y >= frame_h {
            break;
        }
        let data = row.data();
        let mut opaque = 0u32;
        for pixel in data.chunks_exact(channels) {
            let solid = if alpha_channel {
                pixel.get(channels - 1).is_some_and(|&a| a > 16)
            } else {
                pixel.iter().any(|&v| v > 16)
            };
            if solid {
                opaque = opaque.saturating_add(1);
            }
        }
        if opaque == 0 {
            y = y.saturating_add(1);
            continue;
        }
        if opaque <= 20 {
            narrow_rows = narrow_rows.saturating_add(1);
        } else {
            break;
        }
        y = y.saturating_add(1);
    }
    narrow_rows >= 4 && frame_h > 0
}

fn legacy_kind(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    if n.starts_with("kick") {
        "Kick".to_owned()
    } else if n.starts_with("hat") {
        "Hihat".to_owned()
    } else if ["crash", "ride", "china", "splash", "bell"]
        .iter()
        .any(|p| n.starts_with(p))
    {
        "Cymbal".to_owned()
    } else {
        "Tom".to_owned()
    }
}

/// Whether the flat `GraphicsV2/Background.png` shows a bright stand
/// wingnut just above several cymbal sprites. EZDrummer 2 packs differ: in
/// Pop Punk the background wingnut protrudes 9–18 px above the cymbal frame,
/// so the felted cymbals need lifting to cover it; in Hard Rock the background
/// wingnut is already at the frame top and lifting cymbals would leave them
/// floating above their stands.
fn flat_background_needs_cymbal_lift(
    lib_dir: &Path,
    bytes: &[u8],
    v3_kinds: &HashMap<String, String>,
    origin_y: i64,
) -> bool {
    let Some(bg) = read_asset_bytes(lib_dir, "GraphicsV2/Background.png") else {
        return false;
    };
    let Some((bw, bh, rgba)) = decode_png_rgba(&bg) else {
        return false;
    };
    let (bw, bh) = (bw as usize, bh as usize);
    let origin_x = background_content_bbox(lib_dir)
        .map(|(x0, ..)| i64::from(x0))
        .unwrap_or(0);
    let mut hits = 0usize;
    for line in legacy_text(bytes).lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if !line.starts_with('"') {
            continue;
        }
        let Some(end) = line.get(1..).and_then(|l| l.find('"')) else {
            continue;
        };
        let name = &line[1..1 + end];
        let rest = line.get(2 + end..).unwrap_or("").trim();
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        if tokens.len() < 5 {
            continue;
        }
        let Some(Ok(x)) = tokens.first().map(|t| t.parse::<i64>()) else {
            continue;
        };
        let Some(Ok(y)) = tokens.get(1).map(|t| t.parse::<i64>()) else {
            continue;
        };
        let kind = v3_kinds
            .get(&name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_else(|| legacy_kind(name));
        if !matches!(kind.as_str(), "Cymbal" | "Hihat") {
            continue;
        }
        let rel = format!("GraphicsV2/{name}.png");
        let Some((w, h)) = read_png_size(lib_dir, &rel) else {
            continue;
        };
        let frames = animation_frames(&kind, w, h).max(1);
        if !has_top_stem(lib_dir, &rel, h, frames) {
            continue;
        }
        let raw_top = y + origin_y;
        // The cymbal sprite is drawn at x + origin_x; its centre in the full
        // background is x + origin_x + width/2.
        let center = x + origin_x + i64::from(w / 2);
        let from = raw_top.saturating_sub(18).max(0) as usize;
        let to = raw_top.saturating_sub(9).max(0) as usize;
        let mut found = false;
        'rows: for yy in from..=to.min(bh.saturating_sub(1)) {
            let x0 = (center - 8).max(0) as usize;
            let x1 = (center + 8).min(bw as i64 - 1).max(0) as usize;
            for xx in x0..=x1 {
                let i = (yy * bw + xx) * 4;
                let (r, g, b) = (rgba[i], rgba[i + 1], rgba[i + 2]);
                let sum = u16::from(r) + u16::from(g) + u16::from(b);
                let spread = r.max(g).max(b) - r.min(g).min(b);
                if sum > 330 && spread < 70 {
                    found = true;
                    break 'rows;
                }
            }
        }
        if found {
            hits += 1;
            if hits >= 2 {
                return true;
            }
        }
    }
    false
}

/// Converts EZDrummer 2's flat layout lines into the `KitLayout` model.
///
/// Each position line is `"Name" x y z hit_x hit_y [AnimOnTop] [SelectionOnTop]`
/// in `GraphicsV2/Background.png` pixels, where `x y` is the sprite's top-left
/// and `hit_x hit_y` is its click point within one frame. The layout model
/// stores positions relative to the background centre, so the sprite frame's
/// own size (from `GraphicsV2/<Name>.png`) is added here.
fn parse_legacy_v2(
    bytes: &[u8],
    lib_dir: &Path,
    v3_kinds: &HashMap<String, String>,
) -> Option<KitLayout> {
    let (bg_w, bg_h) = read_png_size(lib_dir, "GraphicsV2/Background.png").unwrap_or((1100, 800));
    let (origin_x, origin_y) = background_content_bbox(lib_dir)
        .map_or((0i64, 0i64), |(x0, y0, _, _)| {
            (i64::from(x0), i64::from(y0))
        });
    let lift_cymbals = flat_background_needs_cymbal_lift(lib_dir, bytes, v3_kinds, origin_y);
    let mut layout = KitLayout {
        legacy_v2: true,
        ..KitLayout::default()
    };
    let mut rects: Vec<(i64, i64, i64, i64)> = Vec::new();
    for line in legacy_text(bytes).lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if !line.starts_with('"') {
            continue;
        }
        let Some(end) = line.get(1..)?.find('"') else {
            continue;
        };
        let name = &line[1..1 + end];
        let rest = line.get(2 + end..).unwrap_or("").trim();
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        if tokens.len() < 5 {
            continue;
        }
        let nums: Option<Vec<i64>> = tokens
            .iter()
            .take(5)
            .map(|t| t.parse::<i64>().ok())
            .collect();
        let Some(nums) = nums else { continue };
        let (x, y, z) = (nums[0], nums[1], nums[2]);
        let kind = v3_kinds
            .get(&name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_else(|| legacy_kind(name));
        let rel = format!("GraphicsV2/{name}.png");
        let Some((w, h)) = read_png_size(lib_dir, &rel) else {
            continue;
        };
        let frames = animation_frames(&kind, w, h).max(1);
        let frame_h = u64::from(h / frames).max(1);
        let hit_flash_offset =
            flat_hit_flash_offset(lib_dir, name, &kind, u32::try_from(frame_h).unwrap_or(h));
        // When the pack's background wingnut protrudes above the cymbal
        // frames (Pop Punk), lift cymbals with a built-in top felt/nut so it
        // covers the wingnut; packs whose artwork is already aligned (Hard
        // Rock) stay put. A china with a wide top row has no top stem anyway.
        let lift = if lift_cymbals
            && matches!(kind.as_str(), "Cymbal" | "Hihat")
            && has_top_stem(lib_dir, &rel, h, frames)
        {
            -24i64
        } else {
            0
        };
        let cx = (x + origin_x) as f64 + f64::from(w) / 2.0 - f64::from(bg_w) / 2.0;
        let cy = (y + origin_y + lift) as f64 + frame_h as f64 / 2.0 - f64::from(bg_h) / 2.0;
        let drum = LayoutDrum {
            id: name.to_owned(),
            alt: 0,
            background: None,
            stand: None,
            animations: vec![name.to_owned()],
            state_animation: None,
            background_z: None,
            stand_z: None,
            stand_coords: None,
            animation_coords: [0, 0],
            state_anim_coords: [0, 0],
            prop_butt_coords: [0, 0],
            animation_speed: [0, 0],
            edge_detection: EdgeDetection::default(),
            crop_small_image: None,
            arts: Vec::new(),
        };
        let x0 = x + origin_x;
        let y0 = y + origin_y + lift;
        rects.push((x0, y0, x0 + i64::from(w), y0 + frame_h as i64));
        layout.positions.push(LayoutPosition {
            name: name.to_owned(),
            index: i32::try_from(layout.positions.len()).unwrap_or(0),
            kind,
            coords: [cx.round() as i32, cy.round() as i32],
            stand_coords: [0, 0],
            angle: 2,
            // EZDrummer 2's z value grows away from the viewer (0 drums in
            // front, 700 cymbals behind); KONTRA's z grows towards the viewer.
            background_z: 1000i32.saturating_sub(i32::try_from(z).unwrap_or(0)),
            stand_z: -1,
            pos_color_correction: [0, 0, 0],
            stand_color_correction: [0, 0, 0],
            brightness: [0, 0],
            opacity: 100,
            hit_flash_offset,
            drums: vec![drum],
        });
    }
    // Some flat packs draw the hi-hat overlapping a rack tom but give the
    // hi-hat a cymbal z value, which puts the tom in front of it (Pop Punk).
    // Where their frames overlap, the hi-hat is physically in front.
    let promote: Vec<(usize, i32)> = layout
        .positions
        .iter()
        .enumerate()
        .filter(|(_, p)| p.kind.eq_ignore_ascii_case("Hihat"))
        .filter_map(|(hi, hats)| {
            let (hx0, hy0, hx1, hy1) = *rects.get(hi)?;
            let top_tom = layout
                .positions
                .iter()
                .zip(&rects)
                .filter(|(p, _)| p.kind == "Tom" && p.background_z >= hats.background_z)
                .filter(|(_, r)| {
                    let (x0, y0, x1, y1) = **r;
                    x0 < hx1 && x1 > hx0 && y0 < hy1 && y1 > hy0
                })
                .map(|(p, _)| p.background_z)
                .max()?;
            Some((hi, top_tom.saturating_add(1)))
        })
        .collect();
    for (i, z) in promote {
        layout.positions[i].background_z = z;
    }
    (!layout.positions.is_empty()).then_some(layout)
}

/// EZX2's flat cymbal hit PNG is authored over the cymbal's settled pose,
/// while its first main frame can be a few pixels away (Hard Rock's Crash1
/// lifts about 9 px). Align such full-cymbal overlays to the displayed first
/// frame by alpha centroid; small sub-pixel padding differences stay at zero.
fn flat_hit_flash_offset(lib_dir: &Path, name: &str, kind: &str, frame_h: u32) -> [i32; 2] {
    if !kind.eq_ignore_ascii_case("Cymbal") {
        return [0, 0];
    }
    let main = read_asset_bytes(lib_dir, &format!("GraphicsV2/{name}.png"));
    let hit = read_asset_bytes(lib_dir, &format!("GraphicsV2/{name}-hilite.png"));
    let (Some(main), Some(hit)) = (main, hit) else {
        return [0, 0];
    };
    let Some((mw, mh, mr)) = decode_png_rgba(&main) else {
        return [0, 0];
    };
    let Some((hw, hh, hr)) = decode_png_rgba(&hit) else {
        return [0, 0];
    };
    if mw != hw || mh < hh || hh == 0 {
        return [0, 0];
    }
    // The hit PNG is exactly one frame high; prefer it over an inferred
    // animation frame count when the main strip is a clean multiple.
    let frame_h = if mh.is_multiple_of(hh) { hh } else { frame_h };
    let rows = frame_h.max(1).min(mh);
    let centroid = |w: u32, rows: u32, pixels: &[u8]| -> Option<(f64, f64)> {
        let (mut sx, mut sy, mut n) = (0.0f64, 0.0f64, 0u64);
        for y in 0..rows.min(mh) {
            for x in 0..w {
                let i = ((y * w + x) * 4 + 3) as usize;
                if pixels.get(i).is_some_and(|&a| a >= 32) {
                    sx += f64::from(x);
                    sy += f64::from(y);
                    n += 1;
                }
            }
        }
        (n > 0).then(|| (sx / n as f64, sy / n as f64))
    };
    let (Some((mx, my)), Some((hx, hy))) = (
        centroid(mw, rows, &mr),
        centroid(hw, hh.min(mh), &hr),
    ) else {
        return [0, 0];
    };
    let dx = (mx - hx).round() as i32;
    let dy = (my - hy).round() as i32;
    if dx.abs() < 3 && dy.abs() < 3 {
        [0, 0]
    } else {
        [dx, dy]
    }
}

fn decode_png_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (color, _) = reader.output_color_type();
    if reader.info().bit_depth != png::BitDepth::Eight {
        return None;
    }
    let mut raw = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut raw).ok()?;
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 {
        return None;
    }
    let pixels = w.checked_mul(h)? as usize;
    let mut out = Vec::with_capacity(pixels.checked_mul(4)?);
    match color {
        png::ColorType::Rgba => out.extend_from_slice(&raw[..pixels * 4]),
        png::ColorType::Rgb => {
            for p in raw[..pixels * 3].chunks_exact(3) {
                out.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for p in raw[..pixels * 2].chunks_exact(2) {
                out.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &p in &raw[..pixels] {
                out.extend_from_slice(&[p, p, p, 255]);
            }
        }
        png::ColorType::Indexed => return None,
    }
    Some((w, h, out))
}

fn blit_frame(
    canvas: &mut [u8],
    cw: usize,
    ch: usize,
    src: &[u8],
    sw: usize,
    sh: usize,
    ox: i64,
    oy: i64,
) {
    for sy in 0..sh {
        let dy = oy + sy as i64;
        if dy < 0 || dy >= ch as i64 {
            continue;
        }
        for sx in 0..sw {
            let dx = ox + sx as i64;
            if dx < 0 || dx >= cw as i64 {
                continue;
            }
            let si = (sy * sw + sx) * 4;
            let sa = u32::from(src[si + 3]);
            if sa == 0 {
                continue;
            }
            let di = (dy as usize * cw + dx as usize) * 4;
            if sa == 255 {
                canvas[di..di + 4].copy_from_slice(&src[si..si + 4]);
            } else {
                let inv = 255 - sa;
                for k in 0..3 {
                    canvas[di + k] =
                        ((u32::from(src[si + k]) * sa + u32::from(canvas[di + k]) * inv + 127)
                            / 255) as u8;
                }
                canvas[di + 3] = 255;
            }
        }
    }
}

/// Renders a complete kit composite from an EZDrummer 2 flat `GraphicsV2`
/// layout (background plus all drum sprites in layout z-order), cropped to
/// the studio photo. Used for the library selector cover so Toontrack EZX2
/// libraries show their kit instead of the empty stand background. Returns a
/// PNG encoded in memory; no library artwork is copied or bundled.
#[must_use]
pub fn kit_cover_png(lib_dir: &Path) -> Option<Vec<u8>> {
    let layout = read_layout(lib_dir)?;
    if !layout.legacy_v2 {
        return None;
    }
    let gfx = GraphicsIndex::scan_v2(lib_dir)?;
    let bg_rel = gfx.background()?;
    let bg_bytes = read_asset_bytes(lib_dir, bg_rel)?;
    let (w, h, mut canvas) = decode_png_rgba(&bg_bytes)?;
    let (cw, ch) = (w as usize, h as usize);
    let mut positions: Vec<&LayoutPosition> = layout.positions.iter().collect();
    positions.sort_by_key(|p| p.background_z);
    for pos in positions {
        let Some(drum) = pos.drums.first() else {
            continue;
        };
        let Some(stem) = drum.animations.first() else {
            continue;
        };
        let Some(rel) = gfx.resolve(stem, pos.angle, Some(&pos.kind)) else {
            continue;
        };
        let Some(bytes) = read_asset_bytes(lib_dir, rel) else {
            continue;
        };
        let Some((sw_raw, sh_raw, rgba)) = decode_png_rgba(&bytes) else {
            continue;
        };
        let frames = animation_frames(&pos.kind, sw_raw, sh_raw).max(1);
        let frame_h = sh_raw / frames;
        if frame_h == 0 {
            continue;
        }
        let sw = sw_raw as usize;
        let sh = frame_h as usize;
        let ox = ((f64::from(w) / 2.0 + f64::from(pos.coords[0]) - f64::from(sw_raw) / 2.0).round())
            as i64;
        let oy = ((f64::from(h) / 2.0 + f64::from(pos.coords[1]) - f64::from(frame_h) / 2.0)
            .round()) as i64;
        blit_frame(&mut canvas, cw, ch, &rgba, sw, sh, ox, oy);
    }
    let (x0, y0, x1, y1) = background_content_bbox(lib_dir)?;
    let x0 = x0.min(w.saturating_sub(1)) as usize;
    let y0 = y0.min(h.saturating_sub(1)) as usize;
    let x1 = x1.min(w.saturating_sub(1)) as usize;
    let y1 = y1.min(h.saturating_sub(1)) as usize;
    let (ow, oh) = (x1.saturating_sub(x0) + 1, y1.saturating_sub(y0) + 1);
    let mut cropped = Vec::with_capacity(ow * oh * 4);
    for y in y0..=y1 {
        let start = (y * cw + x0) * 4;
        cropped.extend_from_slice(&canvas[start..start + ow * 4]);
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, u32::try_from(ow).ok()?, u32::try_from(oh).ok()?);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().ok()?;
    writer.write_image_data(&cropped).ok()?;
    drop(writer);
    Some(out)
}

/// Reads bytes of a library-relative graphics asset (`"GraphicsV3/..."`, etc.),
/// supporting both unpacked files and packed `ttfs` graphics archives.
#[must_use]
pub fn read_asset_bytes(lib_dir: &Path, lib_rel: &str) -> Option<Vec<u8>> {
    let direct = lib_dir.join(lib_rel);
    if direct.is_file() {
        return std::fs::read(direct).ok();
    }
    let norm = lib_rel.replace('\\', "/");
    let (folder, inner) = norm.split_once('/')?;
    read_ttfs_slice(&lib_dir.join(folder), inner, None)
}

/// Reads at most `max_bytes` from the start of a library-relative graphics
/// asset (loose file or packed `ttfs` archive) without reading the full file.
#[must_use]
pub fn read_asset_prefix(lib_dir: &Path, lib_rel: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let direct = lib_dir.join(lib_rel);
    if direct.is_file() {
        let f = File::open(direct).ok()?;
        let mut buf = Vec::with_capacity(max_bytes.min(4096));
        f.take(max_bytes as u64).read_to_end(&mut buf).ok()?;
        return Some(buf);
    }
    let norm = lib_rel.replace('\\', "/");
    let (folder, inner) = norm.split_once('/')?;
    read_ttfs_slice(&lib_dir.join(folder), inner, Some(max_bytes))
}

fn read_ttfs_slice(archive: &Path, member_path: &str, limit: Option<usize>) -> Option<Vec<u8>> {
    let entries = cached_ttfs_index(archive)?;
    let key = member_path.replace('\\', "/").to_ascii_lowercase();
    let &(offset, raw_size) = entries.get(&key)?;
    let full = usize::try_from(raw_size).ok()?;
    let size = limit.map_or(full, |max| full.min(max));
    let f = File::open(archive).ok()?;
    let mut buf = vec![0u8; size];
    f.read_exact_at(offset, &mut buf).ok()?;
    Some(buf)
}

/// Number of vertical frames in an animation strip PNG.
///
/// Static backgrounds/stands return `1`. For vertical animation strips
/// (`height > width * 2`), checks the position type's standard frame count
/// first (`Cymbal`: 21, `Hihat`: 9, `Kick`: 10), then falls back to the
/// divisor whose frame aspect ratio is closest to a drum/cymbal frame.
#[must_use]
pub fn animation_frames(kind: &str, width: u32, height: u32) -> u32 {
    if width == 0 || height <= width.saturating_mul(2) {
        return 1;
    }
    let preferred: &[u32] = match kind.to_ascii_lowercase().as_str() {
        "cymbal" => &[21, 20],
        "hihat" => &[9, 5],
        "kick" => &[10],
        _ => &[21, 10, 9],
    };
    for &n in preferred {
        if n > 1 && height.is_multiple_of(n) {
            return n;
        }
    }
    let mut best = (f64::INFINITY, 1u32);
    for n in 2..=32u32 {
        if !height.is_multiple_of(n) {
            continue;
        }
        let fh = f64::from(height / n);
        let aspect = f64::from(width) / fh;
        let err = (aspect - 1.5).abs();
        if err < best.0 {
            best = (err, n);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ezx2_flat_graphics_v2_layout_pairs_with_graphics_v2_assets() {
        fn png(width: u32, height: u32, content: (u32, u32, u32, u32)) -> Vec<u8> {
            let mut out = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut out, width, height);
                enc.set_color(png::ColorType::Rgb);
                enc.set_depth(png::BitDepth::Eight);
                let mut w = enc.write_header().unwrap();
                let mut pixels = vec![0u8; (width * height * 3) as usize];
                let (x0, y0, x1, y1) = content;
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let at = ((y * width + x) * 3) as usize;
                        pixels[at..at + 3].copy_from_slice(&[255, 255, 255]);
                    }
                }
                w.write_image_data(&pixels).unwrap();
            }
            out
        }
        let dir = std::env::temp_dir().join(format!("kontra-tt-layout-v2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("GraphicsV2")).unwrap();
        std::fs::create_dir_all(dir.join("GraphicsV3")).unwrap();
        // A 40x30 canvas with a 30x20 content image inset at (5, 4).
        std::fs::write(
            dir.join("GraphicsV2/Background.png"),
            png(40, 30, (5, 4, 34, 23)),
        )
        .unwrap();
        // 8x80 kicks split into 10 frames of 8x8.
        std::fs::write(dir.join("GraphicsV2/Kick.png"), png(8, 80, (0, 0, 7, 79))).unwrap();
        std::fs::write(
            dir.join("GraphicsV2/KitLayout"),
            "# EZX2\n\n\"Kick\" 10 20 30 4 5 AnimOnTop\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("GraphicsV3/KitLayout"),
            "Position \"Kick\" 0 {\nType Kick\nCoords -27 -78\nDrum Kick6 0 {\nBackground \"BlackKick\"\n}\n}\n",
        )
        .unwrap();
        let layout = read_layout(&dir).unwrap();
        assert!(layout.legacy_v2);
        assert_eq!(layout.positions.len(), 1);
        let pos = &layout.positions[0];
        assert_eq!(pos.name, "Kick");
        assert_eq!(pos.kind, "Kick");
        // Content origin (5, 4) + sprite top-left (10, 20) + half an 8x8
        // frame, minus the 40x30 canvas centre (20, 15).
        assert_eq!(pos.coords, [-1, 13]);
        assert_eq!(pos.background_z, 970);
        assert_eq!(pos.drums[0].animations, ["Kick"]);
        let gfx = GraphicsIndex::scan_v2(&dir).unwrap();
        assert_eq!(gfx.background(), Some("GraphicsV2/Background.png"));
        assert_eq!(
            gfx.resolve("Kick", 2, Some("Kick")),
            Some("GraphicsV2/Kick.png")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn flat_cymbal_hit_png_aligns_to_its_first_frame() {
        fn clear_png(width: u32, height: u32, rect: (u32, u32, u32, u32)) -> Vec<u8> {
            let mut out = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut out, width, height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                let mut w = enc.write_header().unwrap();
                let mut pixels = vec![0u8; (width * height * 4) as usize];
                let (x0, y0, x1, y1) = rect;
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let at = ((y * width + x) * 4) as usize;
                        pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
                w.write_image_data(&pixels).unwrap();
            }
            out
        }
        let dir = std::env::temp_dir().join(format!(
            "kontra-tt-hit-offset-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("GraphicsV2")).unwrap();
        // Frame 0 body sits at y=2..8; the hit overlay is the settled pose
        // 6 px lower, like Hard Rock's Crash1.
        std::fs::write(
            dir.join("GraphicsV2/Crash1.png"),
            clear_png(20, 20 * 21, (2, 2, 10, 8)),
        )
        .unwrap();
        std::fs::write(
            dir.join("GraphicsV2/Crash1-hilite.png"),
            clear_png(20, 20, (2, 8, 10, 14)),
        )
        .unwrap();
        assert_eq!(animation_frames("Cymbal", 20, 20 * 20), 20);
        assert_eq!(
            flat_hit_flash_offset(&dir, "Crash1", "Cymbal", 20),
            [0, -6]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn flat_layout_puts_overlapping_hihat_in_front_of_rack_tom() {
        fn png(width: u32, height: u32) -> Vec<u8> {
            let mut out = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut out, width, height);
                enc.set_color(png::ColorType::Rgb);
                enc.set_depth(png::BitDepth::Eight);
                let mut w = enc.write_header().unwrap();
                let pixels = vec![255u8; (width * height * 3) as usize];
                w.write_image_data(&pixels).unwrap();
            }
            out
        }
        let dir =
            std::env::temp_dir().join(format!("kontra-tt-layout-hats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("GraphicsV2")).unwrap();
        std::fs::write(dir.join("GraphicsV2/Background.png"), png(40, 30)).unwrap();
        // 10x90 hi-hat strip = 9 frames of 10x10; tom is 10x10.
        std::fs::write(dir.join("GraphicsV2/Hats.png"), png(10, 90)).unwrap();
        std::fs::write(dir.join("GraphicsV2/Tom1.png"), png(10, 10)).unwrap();
        std::fs::write(
            dir.join("GraphicsV2/KitLayout"),
            "# EZX2\n\n\"Hats\" 5 5 500 1 1\n\"Tom1\" 8 5 0 1 1\n",
        )
        .unwrap();
        let layout = read_layout(&dir).unwrap();
        let hats = layout.positions.iter().find(|p| p.name == "Hats").unwrap();
        let tom = layout.positions.iter().find(|p| p.name == "Tom1").unwrap();
        assert_eq!(tom.background_z, 1000);
        assert_eq!(hats.background_z, 1001);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_kit_layout_defaults_and_sorted_crop() {
        let src = r#"
Position "Snare" 1 {
    Type Snare
    Coords -105 18
    StandCoords 0 -40
    Angle 3
    BackgroundZ 150
    StandZ 140
    Drum 14LBB1 0 {
        Background "BlackBeauty-bg"
        Stand "SnareStand"
        CropSmallImage 250 135 65 0
        Art snareR {
            Hilite "highlight-black"
            GenerateHilite 0
            GenerateHiliteValue 40
            HiliteCoords 115 10
            HitAreaCoords 0 0
            Velocity 1
        }
    }
    Drum None -1 {
        Background "Snare-Unloaded"
        EdgeDetection 120 8
    }
}
EZXId SL-TEST
"#;
        let layout = parse(src).unwrap();
        assert!(layout.unknown.0.is_empty(), "{:?}", layout.unknown);
        assert_eq!(layout.ezx_id.as_deref(), Some("SL-TEST"));
        assert_eq!(layout.positions.len(), 1);
        let snare = &layout.positions[0];
        assert_eq!(snare.name, "Snare");
        assert_eq!(snare.coords, [-105, 18]);
        assert_eq!(snare.stand_coords, [0, -40]);
        assert_eq!(snare.angle, 3);
        let d = snare.drum("14lbb1").unwrap();
        assert_eq!(d.edge_detection, EdgeDetection::default());
        assert_eq!(d.crop_small_image, Some([65, 0, 250, 135]));
        assert_eq!(d.arts[0].pad, "snareR");
        assert_eq!(d.arts[0].hilite.as_deref(), Some("highlight-black"));
        assert_eq!(d.arts[0].hilite_coords, [115, 10]);
        let empty = snare.drum("None").unwrap();
        assert!(empty.is_empty());
        assert_eq!(
            empty.edge_detection,
            EdgeDetection {
                threshold: 120,
                step: 8
            }
        );
    }

    #[test]
    fn angle_resolution_picks_matching_perspective_suffix() {
        let index = GraphicsIndex::from_paths(
            "GraphicsV3",
            [
                "GraphicsV3/Background.png",
                "GraphicsV3/Cymbal/Sabian/CrashM_Animation_L45.png",
                "GraphicsV3/Cymbal/Sabian/CrashM_Animation_C.png",
                "GraphicsV3/Cymbal/Sabian/CrashM_Animation_R45.png",
                "GraphicsV3/Kick/1822GMS-Clear_Background_L.png",
                "GraphicsV3/Kick/1822GMS-Clear_Background_C.png",
                "GraphicsV3/Kick/1822GMS-Clear_Background_R.png",
                "GraphicsV3/Snare/BlackBeauty-bg.png",
            ],
        );
        assert_eq!(index.background(), Some("GraphicsV3/Background.png"));
        assert_eq!(
            index.resolve("Sabian/CrashM_Animation", 1, Some("Cymbal")),
            Some("GraphicsV3/Cymbal/Sabian/CrashM_Animation_L45.png")
        );
        assert_eq!(
            index.resolve("Sabian/CrashM_Animation", 2, Some("Cymbal")),
            Some("GraphicsV3/Cymbal/Sabian/CrashM_Animation_C.png")
        );
        assert_eq!(
            index.resolve("Sabian/CrashM_Animation", 3, Some("Cymbal")),
            Some("GraphicsV3/Cymbal/Sabian/CrashM_Animation_R45.png")
        );
        assert_eq!(
            index.resolve("1822GMS-Clear_Background", 3, Some("Kick")),
            Some("GraphicsV3/Kick/1822GMS-Clear_Background_R.png")
        );
        assert_eq!(
            index.resolve("BlackBeauty-bg", 3, Some("Snare")),
            Some("GraphicsV3/Snare/BlackBeauty-bg.png")
        );
    }

    #[test]
    fn stand_fallback_resolves_missing_percussion_stand_without_hijacking_valid_stands() {
        let index = GraphicsIndex::from_paths(
            "GraphicsV3",
            [
                "GraphicsV3/Stand/SnareStand.png",
                "GraphicsV3/Stand/Cowbell-Stativ.png",
                "GraphicsV3/Stand/Cowbell-Stativ_L.png",
            ],
        );
        // Exact match wins untouched.
        assert_eq!(
            index.resolve_stand("SnareStand", 3, "Snare"),
            Some("GraphicsV3/Stand/SnareStand.png")
        );
        // Missing `PercussionStand_C` falls back to `Cowbell-Stativ.png` for Cowbell.
        assert_eq!(
            index.resolve_stand("PercussionStand_C", 2, "Cowbell"),
            Some("GraphicsV3/Stand/Cowbell-Stativ.png")
        );
        // Empty stand name never invents a stand.
        assert_eq!(index.resolve_stand("", 2, "Cowbell"), None);
    }

    #[test]
    fn packed_ttfs_graphics_read_prefix_and_full_bytes_via_cached_index() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(488u32.to_be_bytes());
        png.extend(402u32.to_be_bytes());
        png.extend([8, 6, 0, 0, 0]);
        png.extend(vec![0xAA; 128]);
        let members: [(&str, &[u8]); 2] = [
            ("KitLayout", b"EZXId SL-TTFS-TEST\n"),
            ("Kick/1822GMS_R.png", &png),
        ];
        let dir = std::env::temp_dir().join(format!("kontra-layout-ttfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("GraphicsV3"), ttfs::write(&members)).unwrap();

        let gfx = GraphicsIndex::scan(&dir).expect("packed GraphicsV3 scans");
        assert_eq!(
            gfx.resolve("1822GMS", 3, Some("Kick")),
            Some("GraphicsV3/Kick/1822GMS_R.png")
        );
        assert_eq!(
            read_layout(&dir).and_then(|l| l.ezx_id),
            Some("SL-TTFS-TEST".to_owned())
        );
        let prefix = read_asset_prefix(&dir, "GraphicsV3/Kick/1822GMS_R.png", 24).unwrap();
        assert_eq!(prefix.len(), 24);
        assert_eq!(&prefix[..24], &png[..24]);
        let full = read_asset_bytes(&dir, "GraphicsV3/Kick/1822GMS_R.png").unwrap();
        assert_eq!(full, png);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_real_avatar_kit_layout_when_installed() {
        let Some(dir) = crate::format::installed_library("SL-Avatar") else {
            // silent-skip-ok: installed SL-Avatar SDX library is not in CI
            return;
        };
        let dir = dir.as_path();
        let layout = read_layout(dir).expect("Avatar KitLayout parses");
        assert!(layout.unknown.0.is_empty(), "{:?}", layout.unknown);
        assert!(!layout.positions.is_empty());
        let gfx = GraphicsIndex::scan(dir).expect("GraphicsV3 exists");
        assert!(gfx.background().is_some());
        for pos in &layout.positions {
            assert!((1..=3).contains(&pos.angle), "{} angle", pos.name);
            let loaded_drums: Vec<_> = pos.drums.iter().filter(|d| !d.is_empty()).collect();
            assert!(!loaded_drums.is_empty(), "{} has no drums", pos.name);
            for d in loaded_drums {
                let pic = d
                    .background
                    .as_deref()
                    .or_else(|| d.animations.first().map(String::as_str));
                if let Some(stem) = pic {
                    assert!(
                        gfx.resolve(stem, pos.angle, Some(&pos.kind)).is_some(),
                        "{} {} missing picture {stem} (angle {})",
                        pos.name,
                        d.id,
                        pos.angle
                    );
                }
            }
        }
    }
}
