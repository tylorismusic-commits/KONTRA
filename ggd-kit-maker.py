#!/usr/bin/env python3
"""Create a standalone KONTRA launcher for one instrument, without a terminal.

Double-click from the application menu (KONTRA Kit Maker) or run with no
arguments for the point-and-click window.  Advanced users can call it with
``--cli`` from a script.  Only a small JSON config, a launcher wrapper and an
application-menu entry are written; library audio, samples and artwork are
never copied.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import unicodedata
from pathlib import Path

TITLE = "KONTRA Kit Maker"


class KitExists(Exception):
    """A launcher with the generated name is already installed."""

    def __init__(self, slug: str, paths: list[Path]):
        super().__init__(f"A launcher named '{slug}' already exists.")
        self.slug = slug
        self.paths = paths


def data_home() -> Path:
    return Path(os.environ.get("XDG_DATA_HOME") or (Path.home() / ".local/share"))


def config_home() -> Path:
    return Path(os.environ.get("XDG_CONFIG_HOME") or (Path.home() / ".config"))


def config_dir() -> Path:
    return config_home() / "kontra-v3"


def apps_dir() -> Path:
    return data_home() / "applications"


def icon_dir() -> Path:
    return data_home() / "icons/hicolor/512x512/apps"


def bin_dir() -> Path:
    return Path.home() / ".local/bin"


def find_kontra() -> Path | None:
    """The KONTRA executable, preferring the same copy the launchers use."""
    candidates: list[Path] = []
    env = os.environ.get("KONTRA_BIN")
    if env:
        candidates.append(Path(env).expanduser())
    candidates.extend(
        [
            bin_dir() / "kontra",
            Path.home() / "kontra-investigation/kontra-build/KONTRA-linux-x86_64/KONTRA",
            Path.home() / "kontra-investigation/fedora/stage/KONTRA",
        ]
    )
    found = shutil.which("kontra")
    if found:
        candidates.append(Path(found))
    for candidate in candidates:
        try:
            resolved = candidate.resolve()
        except OSError:
            continue
        if resolved.is_file() and os.access(resolved, os.X_OK):
            return resolved
    return None


def slugify(name: str) -> str:
    text = unicodedata.normalize("NFKD", name).encode("ascii", "ignore").decode("ascii")
    slug = re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")
    return (slug[:48].rstrip("-") or "my-kit")


def clean_text(value: str) -> str:
    return " ".join(value.replace("\r", " ").replace("\n", " ").split())


def guess_library(instrument: str | Path) -> Path | None:
    """Find the library root from a typical ``Library/Instruments/Kit.nki``."""
    p = Path(instrument).expanduser()
    try:
        p = p.resolve()
    except OSError:
        pass
    if p.parent.name.lower() in ("instruments", "instrument") and p.parent.parent.is_dir():
        return p.parent.parent
    if p.parent.is_dir():
        return p.parent
    return None


def _esc(value: str) -> str:
    return value.replace("\\", "\\\\").replace('"', '\\"').replace("\n", " ")


def desktop_quote(value: str) -> str:
    return f'"{_esc(value)}"'


def _fallback_icon() -> str:
    chosen = os.environ.get("GGD_ICON", "")
    if chosen and Path(chosen).is_file():
        return chosen
    generic = icon_dir() / "ggd-kontra.png"
    if generic.is_file():
        return str(generic)
    return "audio-x-generic"


def install_icon(slug: str, chosen: str | None) -> str:
    if not chosen:
        return _fallback_icon()
    src = Path(chosen).expanduser()
    try:
        src = src.resolve()
    except OSError:
        pass
    if not src.is_file():
        raise ValueError(f"Choose an existing image file for the icon.\n\n{src}")
    dest_dir = icon_dir()
    dest_dir.mkdir(parents=True, exist_ok=True)
    png = dest_dir / f"ggd-{slug}.png"
    ffmpeg = shutil.which("ffmpeg")
    if ffmpeg:
        result = subprocess.run(
            [
                ffmpeg,
                "-loglevel",
                "error",
                "-y",
                "-i",
                str(src),
                "-vf",
                "scale=512:512:force_original_aspect_ratio=decrease",
                str(png),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        if result.returncode == 0 and png.is_file():
            return str(png)
    suffix = src.suffix.lower()
    if suffix not in (".png", ".webp", ".jpg", ".jpeg", ".svg", ".bmp"):
        suffix = ".img"
    dest = dest_dir / f"ggd-{slug}{suffix}"
    shutil.copyfile(src, dest)
    return str(dest)


def create_kit(
    *,
    name: str,
    instrument: str,
    library: str | None,
    icon: str | None = None,
    keyboard: bool = False,
    slug: str | None = None,
    force: bool = False,
) -> dict[str, str]:
    """Write config, launcher and desktop entry for one standalone kit."""
    name = clean_text(name)
    if not name:
        raise ValueError("Enter a name for the kit.")
    if len(name) > 80:
        raise ValueError("Keep the kit name under 80 characters.")
    kontra = find_kontra()
    if kontra is None:
        raise ValueError(
            "KONTRA was not found. Install or build KONTRA first, then run "
            "create-ggd-entries.sh or setup-fedora.sh again."
        )
    instrument_path = Path(instrument).expanduser()
    try:
        instrument_path = instrument_path.resolve(strict=True)
    except OSError as error:
        raise ValueError(f"Instrument file not found:\n{instrument}") from error
    if not instrument_path.is_file():
        raise ValueError(f"Instrument file not found:\n{instrument}")
    if library is None or not clean_text(library):
        guessed = guess_library(instrument_path)
        if guessed is None:
            raise ValueError("Choose the library folder for this instrument.")
        library = str(guessed)
    library_path = Path(library).expanduser()
    try:
        library_path = library_path.resolve(strict=True)
    except OSError as error:
        raise ValueError(f"Library folder not found:\n{library}") from error
    if not library_path.is_dir():
        raise ValueError(f"Library folder not found:\n{library}")

    slug = slugify(slug or name)
    if not re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", slug):
        raise ValueError("The launcher name may use lowercase letters, digits and dashes.")

    cfg = config_dir() / f"{slug}.json"
    wrapper = bin_dir() / f"kontra-{slug}"
    desktop = apps_dir() / f"ggd-{slug}.desktop"
    existing = [path for path in (cfg, wrapper, desktop) if path.exists()]
    if existing and not force:
        raise KitExists(slug, existing)

    config_dir().mkdir(parents=True, exist_ok=True)
    bin_dir().mkdir(parents=True, exist_ok=True)
    apps_dir().mkdir(parents=True, exist_ok=True)

    chosen_icon = install_icon(slug, icon)
    config = {
        "name": name,
        "instrument": str(instrument_path),
        "library": str(library_path),
        "keyboard": bool(keyboard),
    }
    cfg.write_text(json.dumps(config, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    wrapper.write_text(
        "#!/bin/sh\n"
        f"exec {shlex.quote(str(kontra))} --single {shlex.quote(str(cfg))} \"$@\"\n",
        encoding="utf-8",
    )
    wrapper.chmod(0o755)

    desktop.write_text(
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Version=1.0\n"
        f"Name={_esc(name)}\n"
        f"Comment=Open {_esc(name)} in KONTRA standalone mode\n"
        f"Exec={desktop_quote(str(wrapper))}\n"
        f"Icon={chosen_icon}\n"
        "Terminal=false\n"
        "Categories=AudioVideo;Audio;Music;\n"
        "StartupNotify=true\n",
        encoding="utf-8",
    )

    for command in (
        ["update-desktop-database", str(apps_dir())],
        ["gtk-update-icon-cache", "-q", str(data_home() / "icons/hicolor")],
    ):
        if shutil.which(command[0]):
            try:
                subprocess.run(
                    command,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    check=False,
                    timeout=15,
                )
            except Exception:
                pass
    return {
        "name": name,
        "slug": slug,
        "config": str(cfg),
        "wrapper": str(wrapper),
        "desktop": str(desktop),
        "icon": chosen_icon,
    }


def launch(wrapper: str) -> None:
    try:
        subprocess.Popen(
            [wrapper],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
    except OSError as error:
        print(f"Could not launch {wrapper}: {error}", file=sys.stderr)


def run_cli(args: argparse.Namespace) -> int:
    if not args.name or not args.instrument:
        print("--cli needs --name and --instrument (and optionally --library)", file=sys.stderr)
        return 2
    kwargs = {
        "name": args.name,
        "instrument": args.instrument,
        "library": args.library,
        "icon": args.icon,
        "keyboard": args.keyboard,
        "slug": args.slug,
        "force": args.force,
    }
    try:
        try:
            result = create_kit(**kwargs)
        except KitExists:
            print(
                f"A launcher named '{slugify(args.slug or args.name)}' already exists. "
                "Use --force to replace it.",
                file=sys.stderr,
            )
            return 2
    except ValueError as error:
        print(f"ggd-kit-maker: {error}", file=sys.stderr)
        return 2
    print(f"Created {result['name']}")
    print(f"  Config:   {result['config']}")
    print(f"  Launcher: {result['wrapper']}")
    print(f"  Desktop:  {result['desktop']}")
    print(f"  Icon:     {result['icon']}")
    return 0


def run_gui():
    try:
        import gi

        gi.require_version("Gtk", "3.0")
        from gi.repository import Gtk
    except Exception as error:
        return run_zenity(gtk_error=error)
    _run_gtk(Gtk)
    return 0


def _run_gtk(Gtk) -> None:
    class Maker(Gtk.Window):
        def __init__(self):
            super().__init__(title=TITLE)
            self.set_default_size(640, -1)
            self.set_border_width(16)
            self._auto_library = ""
            self._result: dict[str, str] | None = None

            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
            self.add(box)

            title = Gtk.Label()
            title.set_markup("<span size='x-large' weight='bold'>KONTRA Kit Maker</span>")
            title.set_xalign(0)
            box.pack_start(title, False, False, 0)

            intro = Gtk.Label(
                label="Turn a Kontakt instrument into its own standalone KONTRA app "
                "in your Applications menu. No library files are copied."
            )
            intro.set_line_wrap(True)
            intro.set_xalign(0)
            box.pack_start(intro, False, False, 0)

            grid = Gtk.Grid(column_spacing=10, row_spacing=10)
            grid.set_column_homogeneous(False)
            box.pack_start(grid, False, False, 0)

            def label(text: str, row: int) -> None:
                item = Gtk.Label(label=text)
                item.set_xalign(0)
                grid.attach(item, 0, row, 1, 1)

            self.name = Gtk.Entry()
            self.name.set_placeholder_text("e.g. My GGD Custom Kit")
            self.name.set_hexpand(True)
            self.name.connect("changed", self._name_changed)
            label("Kit name", 0)
            grid.attach(self.name, 1, 0, 2, 1)

            self.slug_preview = Gtk.Label()
            self.slug_preview.set_xalign(0)
            self.slug_preview.set_markup("<small>Launcher: kontra-my-kit</small>")
            grid.attach(self.slug_preview, 1, 1, 2, 1)

            label("Instrument (.nki)", 2)
            self.instrument = Gtk.Entry()
            self.instrument.set_placeholder_text("Choose your Kontakt instrument file")
            self.instrument.set_hexpand(True)
            self.instrument.connect("changed", self._instrument_changed)
            grid.attach(self.instrument, 1, 2, 1, 1)
            choose = Gtk.Button(label="Choose…")
            choose.connect("clicked", self._choose_instrument)
            grid.attach(choose, 2, 2, 1, 1)

            label("Library folder", 3)
            self.library = Gtk.Entry()
            self.library.set_placeholder_text("Filled in automatically when possible")
            self.library.set_hexpand(True)
            grid.attach(self.library, 1, 3, 1, 1)
            choose_lib = Gtk.Button(label="Choose…")
            choose_lib.connect("clicked", self._choose_library)
            grid.attach(choose_lib, 2, 3, 1, 1)

            label("Icon (optional)", 4)
            self.icon = Gtk.Entry()
            self.icon.set_placeholder_text("Leave empty for the KONTRA icon")
            self.icon.set_hexpand(True)
            grid.attach(self.icon, 1, 4, 1, 1)
            choose_icon = Gtk.Button(label="Choose…")
            choose_icon.connect("clicked", self._choose_icon)
            grid.attach(choose_icon, 2, 4, 1, 1)

            self.keyboard = Gtk.CheckButton(
                label="Pin the on-screen keyboard at the bottom (great for bass kits)"
            )
            box.pack_start(self.keyboard, False, False, 0)

            self.status = Gtk.Label()
            self.status.set_xalign(0)
            self.status.set_line_wrap(True)
            box.pack_start(self.status, False, False, 0)

            buttons = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
            buttons.set_halign(Gtk.Align.END)
            quit_button = Gtk.Button(label="Quit")
            quit_button.connect("clicked", lambda *_: self.close())
            create_button = Gtk.Button(label="Create standalone launcher")
            create_button.set_receives_default(True)
            create_button.connect("clicked", self._create)
            self.name.connect("activate", lambda *_: create_button.grab_focus())
            buttons.pack_start(quit_button, False, False, 0)
            buttons.pack_start(create_button, False, False, 0)
            box.pack_start(buttons, False, False, 0)

        def _name_changed(self, entry) -> None:
            raw = clean_text(entry.get_text())
            slug = slugify(raw)
            self.slug_preview.set_markup(f"<small>Launcher: kontra-{slug}</small>")

        def _instrument_changed(self, entry) -> None:
            text = entry.get_text().strip()
            if not text:
                return
            guessed = guess_library(text)
            if guessed is None:
                return
            guessed_text = str(guessed)
            current = self.library.get_text().strip()
            if not current or current == self._auto_library:
                self.library.set_text(guessed_text)
                self._auto_library = guessed_text

        def _choose_instrument(self, *_) -> None:
            path = self._file_dialog(
                "Choose the kit instrument (.nki)",
                current=self.instrument.get_text().strip(),
                folder=False,
                filters=[("Kontakt instruments (*.nki)", "*.nki *.NKI"), ("All files", "*")],
            )
            if path:
                self.instrument.set_text(path)
                self.library.set_text("")
                self._auto_library = ""
                self._instrument_changed(self.instrument)

        def _choose_library(self, *_) -> None:
            current = self.library.get_text().strip() or self.instrument.get_text().strip()
            path = self._file_dialog("Choose the library folder", current=current, folder=True)
            if path:
                self.library.set_text(path)
                self._auto_library = path

        def _choose_icon(self, *_) -> None:
            path = self._file_dialog(
                "Choose a launcher icon",
                current=self.icon.get_text().strip(),
                folder=False,
                filters=[
                    ("Images", "*.png *.PNG *.webp *.WEBP *.jpg *.JPEG *.jpeg *.svg *.SVG"),
                    ("All files", "*"),
                ],
            )
            if path:
                self.icon.set_text(path)

        def _file_dialog(
            self,
            title: str,
            *,
            current: str = "",
            folder: bool = False,
            filters: list[tuple[str, str]] | None = None,
        ) -> str | None:
            action = (
                Gtk.FileChooserAction.SELECT_FOLDER
                if folder
                else Gtk.FileChooserAction.OPEN
            )
            dialog = Gtk.FileChooserNative.new(title, self, action, "_Select", "_Cancel")
            if current:
                candidate = Path(current).expanduser()
                try:
                    candidate = candidate.resolve()
                except OSError:
                    pass
                if candidate.is_dir():
                    dialog.set_current_folder(str(candidate))
                elif candidate.parent.is_dir():
                    dialog.set_current_folder(str(candidate.parent))
                    dialog.set_current_name(candidate.name)
            for name, pattern in filters or []:
                file_filter = Gtk.FileFilter()
                file_filter.set_name(name)
                for glob in pattern.split():
                    file_filter.add_pattern(glob)
                dialog.add_filter(file_filter)
            response = dialog.run()
            selected = dialog.get_filename() if response == Gtk.ResponseType.ACCEPT else None
            dialog.destroy()
            return selected

        def _error(self, text: str) -> None:
            dialog = Gtk.MessageDialog(
                transient_for=self,
                modal=True,
                message_type=Gtk.MessageType.ERROR,
                buttons=Gtk.ButtonsType.OK,
                text=text,
            )
            dialog.run()
            dialog.destroy()

        def _create(self, *_) -> None:
            name = clean_text(self.name.get_text())
            instrument = self.instrument.get_text().strip()
            library = self.library.get_text().strip() or None
            icon = self.icon.get_text().strip() or None
            keyboard = self.keyboard.get_active()
            if not name:
                self._error("Enter a name for the kit first.")
                self.name.grab_focus()
                return
            if not instrument:
                self._error("Choose the instrument (.nki) file first.")
                self.instrument.grab_focus()
                return
            kwargs = dict(
                name=name,
                instrument=instrument,
                library=library,
                icon=icon,
                keyboard=keyboard,
            )
            try:
                try:
                    result = create_kit(**kwargs)
                except KitExists as exists:
                    dialog = Gtk.MessageDialog(
                        transient_for=self,
                        modal=True,
                        message_type=Gtk.MessageType.QUESTION,
                        buttons=Gtk.ButtonsType.YES_NO,
                        text=f"A launcher named '{exists.slug}' already exists. Replace it?",
                    )
                    dialog.format_secondary_text(
                        "Its old config, launcher entry and icon choice will be replaced."
                    )
                    response = dialog.run()
                    dialog.destroy()
                    if response != Gtk.ResponseType.YES:
                        return
                    result = create_kit(**kwargs, force=True)
            except ValueError as error:
                self._error(str(error))
                return
            self._result = result
            self.status.set_text(f"Created {result['name']} in your Applications menu.")
            dialog = Gtk.MessageDialog(
                transient_for=self,
                modal=True,
                message_type=Gtk.MessageType.INFO,
                buttons=Gtk.ButtonsType.NONE,
                text=f"Created {result['name']}",
            )
            dialog.format_secondary_text(
                "It is now in your Applications menu as a standalone KONTRA app.\n\n"
                f"Launcher: {result['wrapper']}"
            )
            dialog.add_button("_Close", Gtk.ResponseType.CLOSE)
            dialog.add_button("_Launch now", 1)
            response = dialog.run()
            dialog.destroy()
            if response == 1:
                launch(result["wrapper"])
                self.close()

    window = Maker()
    window.connect("destroy", Gtk.main_quit)
    window.show_all()
    Gtk.main()


def _zenity(args: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["zenity", *args],
        capture_output=True,
        text=True,
        check=False,
    )


def run_zenity(gtk_error: Exception | None = None) -> int:
    if not shutil.which("zenity"):
        detail = f"\n\nGTK could not start: {gtk_error}" if gtk_error else ""
        message = (
            "KONTRA Kit Maker needs either Python GTK (python3-gobject) or "
            "zenity to show its window." + detail
        )
        print(message, file=sys.stderr)
        xmessage = shutil.which("xmessage")
        if xmessage:
            subprocess.run([xmessage, "-center", message], check=False)
        return 2
    if find_kontra() is None:
        _z_error(
            "KONTRA was not found. Install or build KONTRA first, then run "
            "create-ggd-entries.sh or setup-fedora.sh again."
        )
        return 2

    name = _z_entry("What should this kit be called?\n\nExample: My GGD Custom Kit")
    if name is None:
        return 0
    name = clean_text(name)
    if not name:
        return _z_error("Enter a name for the kit.")

    instrument = _z_pick_file(
        "Choose the kit instrument (.nki)",
        filters=["Kontakt instruments (*.nki) | *.nki *.NKI", "All files | *"],
    )
    if instrument is None:
        return 0

    guessed = guess_library(instrument)
    library: str | None = None
    if guessed and _z_question(
        f"Use this library folder?\n\n{guessed}",
        ok="Use this folder",
        cancel="Choose another",
    ):
        library = str(guessed)
    else:
        library = _z_pick_file("Choose the library folder", folder=True)
        if library is None:
            return 0

    icon: str | None = None
    if _z_question(
        "Add a custom icon for the launcher?",
        ok="Choose icon",
        cancel="Use default icon",
    ):
        icon = _z_pick_file(
            "Choose an icon image",
            filters=[
                "Images | *.png *.PNG *.webp *.WEBP *.jpg *.JPEG *.jpeg *.svg *.SVG",
                "All files | *",
            ],
        )
        if icon is None:
            icon = None

    keyboard = _z_question(
        "Pin the on-screen keyboard at the bottom of the window?\n\n"
        "This is useful for bass kits.",
        ok="Yes, pin keyboard",
        cancel="No keyboard",
    )

    summary = (
        f"Kit name: {name}\n\n"
        f"Instrument: {instrument}\n\n"
        f"Library folder: {library}\n\n"
        f"Keyboard pinned: {'yes' if keyboard else 'no'}\n"
        f"Icon: {icon or 'default'}"
    )
    if not _z_question("Create this standalone launcher?\n\n" + summary, ok="Create", cancel="Cancel"):
        return 0

    kwargs = dict(
        name=name,
        instrument=instrument,
        library=library,
        icon=icon,
        keyboard=keyboard,
    )
    try:
        try:
            result = create_kit(**kwargs)
        except KitExists as exists:
            if not _z_question(
                f"A launcher named '{exists.slug}' already exists.\n\nReplace it?",
                ok="Replace",
                cancel="Cancel",
            ):
                return 0
            result = create_kit(**kwargs, force=True)
    except ValueError as error:
        return _z_error(str(error))

    if _z_question(
        f"Created {result['name']} in your Applications menu.\n\n"
        f"Launcher: {result['wrapper']}\n\nLaunch it now?",
        ok="Launch now",
        cancel="Close",
    ):
        launch(result["wrapper"])
    return 0


def _z_error(text: str) -> int:
    _zenity(["--error", f"--title={TITLE}", "--no-markup", f"--text={text}"])
    return 0


def _z_entry(text: str) -> str | None:
    result = _zenity(["--entry", f"--title={TITLE}", "--no-markup", f"--text={text}"])
    return result.stdout.strip() if result.returncode == 0 else None


def _z_question(text: str, *, ok: str, cancel: str) -> bool:
    result = _zenity(
        [
            "--question",
            f"--title={TITLE}",
            "--no-markup",
            f"--text={text}",
            f"--ok-label={ok}",
            f"--cancel-label={cancel}",
        ]
    )
    return result.returncode == 0


def _z_pick_file(
    title: str,
    *,
    folder: bool = False,
    filters: list[str] | None = None,
) -> str | None:
    args = ["--file-selection", f"--title={TITLE} — {title}"]
    if folder:
        args.append("--directory")
    for pattern in filters or []:
        args.append(f"--file-filter={pattern}")
    result = _zenity(args)
    if result.returncode != 0:
        return None
    selected = result.stdout.strip()
    return selected or None


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Create a standalone KONTRA launcher for one instrument. "
        "Run without arguments for the point-and-click window."
    )
    parser.add_argument("--cli", action="store_true", help="create without a window")
    parser.add_argument("--name", help="standalone app name, e.g. 'My GGD Kit'")
    parser.add_argument("--instrument", help="path to the .nki instrument file")
    parser.add_argument("--library", help="library root folder (guessed from the instrument)")
    parser.add_argument("--icon", help="optional launcher image/icon")
    parser.add_argument("--keyboard", action="store_true", help="pin the on-screen keyboard")
    parser.add_argument("--slug", help="optional launcher slug (defaults to the kit name)")
    parser.add_argument("--force", action="store_true", help="replace an existing launcher")
    args = parser.parse_args()
    if args.cli:
        return run_cli(args)
    if any(
        value
        for value in (
            args.name,
            args.instrument,
            args.library,
            args.icon,
            args.keyboard,
            args.slug,
            args.force,
        )
    ):
        parser.error("Use --cli when passing creation options.")
    return run_gui()


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        raise SystemExit(130)
