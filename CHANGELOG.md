# Changelog

## v2.3.0 (fork update, 2026-12-31)

Compatibility and reliability update on top of upstream v2.2.1 (commit `9f8ad62`).

### Compatibility
- **NumPy 2.x**: replaced removed `np.float` alias in `perspective.py` with builtin `float` (fixes `AttributeError` on NumPy 1.24+, upstream issue #168).
- **Python 3.13 / Pillow 13**: verified the code base compiles and runs with Python 3.13, Pillow 13 and NumPy 2.6.
- **CLI without wxPython**: the CLI no longer imports the tray/GUI modules eagerly, and `show_message_dialog` falls back to printing when wxPython is missing or no `wx.App` exists (fixes `PyNoAppError` in CLI mode, upstream issue #168).
- **Windows DPI awareness**: CLI mode now opts into per-monitor DPI awareness before querying monitors, so resolutions/coordinates are physical pixels on scaled displays.
- **Optional pywin32**: on Windows, `wallpaper_windows.py` falls back to `SystemParametersInfoW` when `pywin32` is not installed, so CLI-only installs work.
- **pywin32 312 / system_hotkey**: newer pywin32 builds no longer export `win32con.VK_MEDIA_STOP`, which made `system_hotkey` fail at import time; the constant is now provided before import, and hotkey import failures no longer crash the tray applet.
- Windows portable build: `superpaper-win-portable-2.3.0.zip` (single-file exe built with PyInstaller, Python 3.13 + wxPython 4.4).
- Added `pywin32` as a Windows-only dependency in `requirements_cli.txt` and `setup.py`; Linux-only packages are now marked with environment markers.

### Fixes
- **CLI `--profile`** now actually starts the requested profile (the full profile path was compared against profile names; upstream issue #140).
- **Linux desktop detection**: added a shared `desktop_detect` helper; Zorin OS and other GNOME-family sessions (including `XDG_CURRENT_DESKTOP=pop:GNOME`, `ubuntu:GNOME`) are now detected, and GNOME-family handling is consistent between `spanmode` and wallpaper setting.
- **Custom set command**: `-c/--command` and the `set_command` setting now take precedence over DE detection, are parsed with `shlex` (quoted arguments work), and are no longer executed twice.
- **run-after-wp-change.py** is now invoked with the current Python interpreter (`sys.executable`) instead of `python3`, and source file arguments are passed safely.
- **Image errors**: unreadable/corrupt images now log an error and abort the change instead of raising `UnboundLocalError`.
- **Empty profiles / missing files**: empty file lists are handled gracefully instead of raising `IndexError`; `get_display_data` retries 10 times instead of looping forever when no monitor is reported.
- **Profile parsing**: values containing `=` are preserved, empty lines are skipped, and `running_profile` newline stripping actually takes effect.
- **Source checkouts**: config/temp files are no longer written into a git working tree; `%LOCALAPPDATA%\Superpaper` is used instead.
- Removed debug `print()` calls from `sp_paths` (enable with `SUPERPAPER_DEBUG=1`) and fixed the invalid escape sequence warning.
- Windows registry handle for `WallpaperStyle`/`TileWallpaper` is now closed properly; COM is uninitialized after setting the wallpaper.
- Clearer error message when the tray applet is started without wxPython.
