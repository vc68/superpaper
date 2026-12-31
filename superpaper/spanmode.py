"""Control host OS desktop background spanning mode when needed."""
import platform
import subprocess

from superpaper import desktop_detect

if platform.system() == "Windows":
    import winreg


def _gsettings_set(schema, key, value):
    """Run gsettings, falling back to PATH lookup if /usr/bin/gsettings is missing."""
    try:
        subprocess.run(["/usr/bin/gsettings", "set", schema, key, value], check=False)
    except OSError:
        try:
            subprocess.run(["gsettings", "set", schema, key, value], check=False)
        except OSError:
            pass


def set_spanmode():
    """Sets host OS desktop background to span all displays."""
    pltf = platform.system()
    if pltf == "Windows":
        # Windows wallpaper fitting style codes:
        # Fill = 10
        # Fit = 6
        # Stretch = 2
        # Tile = 0 and there is another key called "TileWallpaper" which needs value 1
        # Center = 0 (with key "TileWallpaper" = 0)
        # Span = 22

        # Both WallpaperStyle and TileWallpaper keys need to be set under HKEY_CURRENT_USER\Control Panel\Desktop
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER,
                            r'Control Panel\Desktop',
                            0, winreg.KEY_SET_VALUE) as reg_key_desktop:
            winreg.SetValueEx(reg_key_desktop, "WallpaperStyle", 0, winreg.REG_SZ, "22")
            winreg.SetValueEx(reg_key_desktop, "TileWallpaper", 0, winreg.REG_SZ, "0")
    elif pltf == "Linux":
        if desktop_detect.is_gnome_family():
            _gsettings_set("org.gnome.desktop.background", "picture-options", "spanned")
        elif desktop_detect.is_cinnamon():
            _gsettings_set("org.cinnamon.desktop.background", "picture-options", "spanned")
        elif desktop_detect.is_mate():
            _gsettings_set("org.mate.background", "picture-options", "spanned")
        elif desktop_detect.is_lxqt():
            try:
                subprocess.run(["pcmanfm", "--wallpaper-mode=stretch"], check=False)
            except OSError:
                try:
                    subprocess.run(["pcmanfm-qt", "--wallpaper-mode=stretch"], check=False)
                except OSError:
                    pass
    elif pltf == "Darwin":
        # Mac support TODO
        pass
    else:
        pass
