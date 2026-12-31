"""Define paths used by Superpaper."""

import os
import platform
import shutil
import sys

# Set path to binary / script
if getattr(sys, 'frozen', False):
    PATH = os.path.dirname(os.path.dirname(os.path.realpath(sys.executable)))
else:
    PATH = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))

# Set SUPERPAPER_DEBUG=1 to print resolved paths during startup.
_DEBUG = bool(os.environ.get("SUPERPAPER_DEBUG"))


def _localappdata_path(*parts):
    """Return a path under %LOCALAPPDATA%\\Superpaper, with a home fallback."""
    base = os.getenv("LOCALAPPDATA")
    if not base:
        base = os.path.join(os.path.expanduser("~"), "AppData", "Local")
    return os.path.join(base, "Superpaper", *parts)


def setup_config_path():
    """Sets up config path for settings and profiles.

    On Linux systems use XDG_CONFIG_HOME standard, i.e.
    $HOME/.config/superpaper by default.
    Snap package uses SNAP_USER_DATA.
    On Windows and Mac use executable portable path for now.
    """
    if platform.system() == "Linux":
        if os.environ.get("SNAP_USER_DATA"):
            config_path = os.environ.get("SNAP_USER_DATA")
            os.makedirs(config_path, exist_ok=True)
            return config_path
        else:
            config_path = xdg_path_setup("XDG_CONFIG_HOME",
                                        os.path.join(os.path.expanduser("~"),
                                                    ".config")
                                        )
            return config_path
    elif platform.system() == "Windows":
        # Windows and Mac default to the old portable config behavior
        config_path = PATH
        # and test if it is writable:
        if not test_full_write_access(config_path) or test_git_path(PATH):
            # if it is not writable, use %LOCALAPPDATA%\Superpaper
            config_path = _localappdata_path()
            os.makedirs(config_path, exist_ok=True)
        return config_path
    else:
        # Mac & other default to the old portable config behavior
        config_path = PATH
        return config_path


def setup_cache_path():
    """Sets up temp wallpaper path.

    On Linux systems use XDG_CACHE_HOME standard. Snap package uses SNAP_USER_COMMON.
    On Windows and Mac use executable portable path (PATH/temp) for now.
    """
    if platform.system() == "Linux":
        if os.environ.get("SNAP_USER_COMMON"):
            common_path = os.environ.get("SNAP_USER_COMMON")
            temp_path = os.path.join(common_path, "temp")
            os.makedirs(temp_path, exist_ok=True)
            return temp_path
        else:
            cache_path = xdg_path_setup("XDG_CACHE_HOME",
                                        os.path.join(os.path.expanduser("~"),
                                                    ".cache")
                                        )
            temp_path = os.path.join(cache_path, "temp")
            return temp_path
    elif platform.system() == "Windows":
        # Windows and Mac default to the old portable temp behavior
        parent_path = PATH
        temp_path = os.path.join(parent_path, "temp")
        # and test if it is writable:
        if not test_full_write_access(parent_path) or test_git_path(PATH):
            # if it is not writable, use %LOCALAPPDATA%\Superpaper\temp
            temp_path = _localappdata_path("temp")
            os.makedirs(temp_path, exist_ok=True)
        return temp_path
    else:
        # Mac & other keep the old portable config behavior for now.
        temp_path = os.path.join(PATH, "temp")
        return temp_path


def xdg_path_setup(xdg_var, fallback_path):
    """Sets up superpaper folders in the appropriate XDG paths:

    XDG_CONFIG_HOME, or fallback ~/.config/superpaper
    XDG_CACHE_HOME, or fallback ~/.cache/superpaper
    """
    xdg_home = os.environ.get(xdg_var)
    if xdg_home and os.path.isdir(xdg_home):
        xdg_path = os.path.join(xdg_home, "superpaper")
    else:
        xdg_path = os.path.join(fallback_path, "superpaper")
    # Check that the path exists and otherwise make it.
    os.makedirs(xdg_path, exist_ok=True)
    return xdg_path


def test_full_write_access(path):
    try:
        testdir = os.path.join(path, "test_write_access")
        os.mkdir(testdir)
        os.rmdir(testdir)
        return True
    except OSError:
        # There is no access to create folders in path:
        return False


def test_git_path(path):
    """Return True when running from a source checkout.

    Avoids writing profiles and temp files into a git working tree.
    """
    normalized = path.replace("\\", "/").lower()
    if "github/superpaper" in normalized:
        return True
    if os.path.isdir(os.path.join(path, ".git")):
        return True
    return False


# Derivative paths
CONFIG_PATH = setup_config_path()   # Save profiles and settings here.
TEMP_PATH = setup_cache_path()     # Save adjusted wallpapers in here.
os.makedirs(TEMP_PATH, exist_ok=True)
PROFILES_PATH = os.path.join(CONFIG_PATH, "profiles")
if not os.path.isdir(PROFILES_PATH):
    # Profiles folder didn't exist, so create it and copy example
    # profiles in there assuming it's a first time run.
    os.makedirs(PROFILES_PATH, exist_ok=True)
    example_src = os.path.join(PATH, "superpaper/profiles")
    if os.path.isdir(example_src):
        for example_file in os.listdir(example_src):
            shutil.copy(os.path.join(example_src, example_file), PROFILES_PATH)

if _DEBUG:
    print("Superpaper PATH:", PATH)
    print("Superpaper CONFIG_PATH:", CONFIG_PATH)
    print("Superpaper PROFILES_PATH:", PROFILES_PATH)
    print("Superpaper TEMP_PATH:", TEMP_PATH)
