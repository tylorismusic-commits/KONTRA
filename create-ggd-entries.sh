#!/usr/bin/env bash
# Create per-kit KONTRA standalone configs and launcher entries.
# Safe to rerun; existing JSON configs are kept unless --force-config is passed.
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
force=0
kits=()
for arg in "$@"; do
  case "$arg" in
    --force-config) force=1 ;;
    modern-massive|nu-metal|aggressive-rock|pop-punk|architects|punkbass) kits+=("$arg") ;;
    *) echo "Unknown argument: $arg" >&2; exit 2 ;;
  esac
done
if [ "${#kits[@]}" -eq 0 ]; then
  kits=(modern-massive nu-metal aggressive-rock pop-punk architects punkbass)
fi
want_kit() {
  local want=$1 k
  for k in "${kits[@]}"; do [ "$k" = "$want" ] && return 0; done
  return 1
}

apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/kontra-v3"
bin_dir="$HOME/.local/bin"

if [ -z "${KONTRA_BIN:-}" ]; then
  for cand in \
    "$HOME/.local/bin/kontra" \
    "$HOME/kontra-investigation/kontra-build/KONTRA-linux-x86_64/KONTRA" \
    "$HOME/kontra-investigation/fedora/stage/KONTRA"; do
    if [ -x "$cand" ]; then KONTRA_BIN="$cand"; break; fi
  done
fi
if [ -z "${KONTRA_BIN:-}" ]; then KONTRA_BIN=$(command -v kontra || true); fi
if [ -z "${KONTRA_BIN:-}" ] || [ ! -x "$KONTRA_BIN" ]; then
  echo "ERROR: KONTRA binary not found; pass KONTRA_BIN=/path/to/KONTRA" >&2
  exit 1
fi
KONTRA_BIN=$(readlink -f -- "$KONTRA_BIN")
mkdir -p "$apps" "$config_dir" "$bin_dir"

icon="audio-x-generic"
icon_dir="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/512x512/apps"
mkdir -p "$icon_dir"
icon_src_dir="${GGD_ICON_DIR:-$HOME/Downloads/Icons}"

# Renders an icon source (PNG/WebP) to a 512 px application icon, or falls
# back to copying it when ffmpeg is unavailable. Prints the installed path.
install_icon() {
  local src=$1 dest=$2
  [ -f "$src" ] || return 1
  if command -v ffmpeg >/dev/null 2>&1 \
    && ffmpeg -loglevel error -y -i "$src" \
      -vf "scale=512:512:force_original_aspect_ratio=decrease" "$dest" >/dev/null 2>&1; then
    printf '%s\n' "$dest"
    return 0
  fi
  local ext="${src##*.}" alt
  alt="${dest%.*}.$ext"
  cp -f -- "$src" "$alt" || return 1
  printf '%s\n' "$alt"
}

for icon_src in \
  "${GGD_ICON:-}" \
  "$icon_src_dir/Kontra Icon.webp" \
  "$HOME/Pictures/GGD Thumbnail.png"; do
  [ -n "$icon_src" ] && [ -f "$icon_src" ] || continue
  if icon=$(install_icon "$icon_src" "$icon_dir/ggd-kontra.png"); then
    break
  fi
done

# The Kit Editor (Kit Maker) app has its own icon; the generic KONTRA icon is
# the fallback for custom kit launchers.
kit_maker_icon="$icon"
for icon_src in \
  "${GGD_KIT_MAKER_ICON:-}" \
  "$icon_src_dir/Kontra Kit Editor Icon.webp"; do
  [ -n "$icon_src" ] && [ -f "$icon_src" ] || continue
  if kit_maker_icon=$(install_icon "$icon_src" "$icon_dir/ggd-kontra-kit-maker.png"); then
    break
  fi
done

# Per-kit launcher icons (drop new artwork in ~/Downloads/Icons, or point
# GGD_ICON_DIR at another folder). The generic KONTRA entry keeps $icon.
kit_icon() {
  local slug=$1 file src dest
  case "$slug" in
    modern-massive) file="Modern And Massive.webp" ;;
    nu-metal) file="Nu Metal.webp" ;;
    aggressive-rock) file="Aggressive Rock.webp" ;;
    pop-punk) file="PopPunk.webp" ;;
    architects) file="Architects.webp" ;;
    punkbass) file="PunkBass.webp" ;;
    *) printf '%s\n' "$icon"; return ;;
  esac
  src="$icon_src_dir/$file"
  if [ ! -f "$src" ]; then
    printf '%s\n' "$icon"
    return
  fi
  dest="$icon_dir/ggd-$slug.png"
  if command -v ffmpeg >/dev/null 2>&1 \
    && ffmpeg -loglevel error -y -i "$src" \
      -vf "scale=512:512:force_original_aspect_ratio=decrease" "$dest" >/dev/null 2>&1; then
    printf '%s\n' "$dest"
    return
  fi
  dest="$icon_dir/ggd-$slug.webp"
  cp -f -- "$src" "$dest"
  printf '%s\n' "$dest"
}

docs="$HOME/.wine/drive_c/users/Public/Documents"

write_kit() {
  local slug=$1 name=$2 instrument=$3 library=$4 keyboard=${5:-false} cfg wrapper desktop icon_file
  icon_file=$(kit_icon "$slug")
  cfg="$config_dir/$slug.json"
  if [ "$force" -eq 1 ] || [ ! -e "$cfg" ]; then
    cat > "$cfg" <<JSON
{
  "name": "$name",
  "instrument": "$instrument",
  "library": "$library",
  "keyboard": $keyboard
}
JSON
  fi
  wrapper="$bin_dir/kontra-$slug"
  cat > "$wrapper" <<EOF
#!/bin/sh
exec "$KONTRA_BIN" --single "$cfg" "\$@"
EOF
  chmod +x "$wrapper"
  desktop="$apps/ggd-$slug.desktop"
  cat > "$desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=$name
Comment=Open $name in KONTRA single-library mode
Exec=$wrapper
Icon=$icon_file
Terminal=false
Categories=AudioVideo;Audio;Music;
StartupNotify=true
EOF
  echo "wrote $desktop"
  if [ -f "$cfg" ]; then
    local inst
    inst=$(sed -n 's/.*"instrument"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$cfg" | head -n1)
    if [ -n "$inst" ] && [ ! -e "$inst" ]; then
      echo "WARNING: instrument for $name does not exist: $inst" >&2
      echo "         Edit $cfg before launching this kit." >&2
    fi
  fi
}

if want_kit modern-massive; then
  write_kit \
    modern-massive "GGD Modern & Massive" \
    "$docs/GGD Modern and Massive/Instruments/Modern & Massive Drums.nki" \
    "$docs/GGD Modern and Massive"
fi
if want_kit nu-metal; then
  write_kit \
    nu-metal "GGD Nu Metal" \
    "$docs/One Kit Wonder - Nu Metal/Instruments/One Kit Wonder - Nu Metal.nki" \
    "$docs/One Kit Wonder - Nu Metal"
fi
if want_kit aggressive-rock; then
  write_kit \
    aggressive-rock "GGD Aggressive Rock" \
    "$docs/One Kit Wonder - Aggressive Rock/Instruments/One Kit Wonder - Aggressive Rock.nki" \
    "$docs/One Kit Wonder - Aggressive Rock"
fi
if want_kit pop-punk; then
  write_kit \
    pop-punk "GGD Pop Punk" \
    "$docs/One Kit Wonder - Pop Punk/Instruments/One Kit Wonder - Pop Punk.nki" \
    "$docs/One Kit Wonder - Pop Punk"
fi
if want_kit architects; then
  write_kit \
    architects "GGD Architects" \
    "$docs/One Kit Wonder - Architects/Instruments/One Kit Wonder - Architects.nki" \
    "$docs/One Kit Wonder - Architects"
fi
if want_kit punkbass; then
  write_kit \
    punkbass "PunkBass" \
    "$docs/PunkBass/Instruments/PunkBass.nki" \
    "$docs/PunkBass" true
fi
cat > "$apps/kontra.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=KONTRA
Comment=KONTRA sampler and browser
Exec=$KONTRA_BIN
Icon=$icon
Terminal=false
Categories=AudioVideo;Audio;Music;
StartupNotify=true
EOF
echo "wrote $apps/kontra.desktop"

# Install the point-and-click kit maker as a normal application-menu entry.
kit_maker_src="$script_dir/ggd-kit-maker.py"
if [ -f "$kit_maker_src" ]; then
  kit_maker_dir="${XDG_DATA_HOME:-$HOME/.local/share}/kontra-kit-maker"
  mkdir -p "$kit_maker_dir"
  cp -f -- "$kit_maker_src" "$kit_maker_dir/ggd-kit-maker.py"
  chmod +x "$kit_maker_dir/ggd-kit-maker.py"
  kit_maker_bin="$bin_dir/kontra-make-kit"
  cat > "$kit_maker_bin" <<EOF
#!/bin/sh
export KONTRA_BIN="\${KONTRA_BIN:-$KONTRA_BIN}"
export GGD_ICON="\${GGD_ICON:-$icon}"
export GGD_ICON_DIR="\${GGD_ICON_DIR:-$icon_src_dir}"
exec python3 "$kit_maker_dir/ggd-kit-maker.py" "\$@"
EOF
  chmod +x "$kit_maker_bin"
  cat > "$apps/kontra-kit-maker.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=KONTRA Kit Maker
Comment=Create your own standalone KONTRA kit launcher (no terminal needed)
Exec=$kit_maker_bin
Icon=$kit_maker_icon
Terminal=false
Categories=AudioVideo;Audio;
StartupNotify=true
EOF
  echo "wrote $apps/kontra-kit-maker.desktop"
fi

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$apps" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$icon" ]; then
  gtk-update-icon-cache -q "$(dirname -- "$(dirname -- "$icon")")" >/dev/null 2>&1 || true
fi
