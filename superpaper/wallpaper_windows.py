import ctypes
from typing import List

user32 = ctypes.windll.user32

try:
    import pythoncom
    import pywintypes
    import win32gui
    from win32com.shell import shell, shellcon
    _HAS_PYWIN32 = True
except ImportError:
    # pywin32 is optional: fall back to SystemParametersInfoW for setting
    # the wallpaper so that CLI-only installs keep working.
    _HAS_PYWIN32 = False


def enable_dpi_awareness():
    """Make the current process DPI aware.

    Without this, monitor resolutions and coordinates reported on Windows
    with display scaling enabled are virtualized, which breaks multi-monitor
    wallpaper spanning.
    """
    try:
        # DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 == -4
        if user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)):
            return
    except Exception:
        pass
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)  # PROCESS_PER_MONITOR_DPI_AWARE
        return
    except Exception:
        pass
    try:
        user32.SetProcessDPIAware()
    except Exception:
        pass


def _make_filter(class_name: str, title: str):
    """https://docs.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumwindows"""

    def enum_windows(handle: int, h_list: list):
        if not (class_name or title):
            h_list.append(handle)
        if class_name and class_name not in win32gui.GetClassName(handle):
            return True  # continue enumeration
        if title and title not in win32gui.GetWindowText(handle):
            return True  # continue enumeration
        h_list.append(handle)

    return enum_windows


def find_window_handles(parent: int = None, window_class: str = None, title: str = None) -> List[int]:
    if not _HAS_PYWIN32:
        return []
    cb = _make_filter(window_class, title)
    try:
        handle_list = []
        if parent:
            win32gui.EnumChildWindows(parent, cb, handle_list)
        else:
            win32gui.EnumWindows(cb, handle_list)
        return handle_list
    except pywintypes.error:
        return []


def force_refresh_syspar():
    user32.UpdatePerUserSystemParameters(1)


def enable_activedesktop():
    """https://stackoverflow.com/a/16351170"""
    try:
        progman = find_window_handles(window_class='Progman')[0]
        cryptic_params = (0x52c, 0, 0, 0, 500, None)
        user32.SendMessageTimeoutW(progman, *cryptic_params)
    except IndexError as e:
        raise WindowsError('Cannot enable Active Desktop') from e


def _set_wallpaper_spi(image_path: str):
    """Set wallpaper with SystemParametersInfoW (no pywin32 dependency)."""
    spi_setdeskwallpaper = 20
    spif_update_ini_file = 1
    spif_send_change = 2
    res = user32.SystemParametersInfoW(
        spi_setdeskwallpaper,
        0,
        ctypes.c_wchar_p(str(image_path)),
        spif_update_ini_file | spif_send_change)
    return res


def set_wallpaper_win(image_path: str, use_activedesktop: bool = True):
    if not _HAS_PYWIN32:
        _set_wallpaper_spi(image_path)
        force_refresh_syspar()
        return
    if use_activedesktop:
        enable_activedesktop()
    pythoncom.CoInitialize()
    try:
        iad = pythoncom.CoCreateInstance(shell.CLSID_ActiveDesktop,
                                         None,
                                         pythoncom.CLSCTX_INPROC_SERVER,
                                         shell.IID_IActiveDesktop)
        iad.SetWallpaper(str(image_path), 0)
        iad.ApplyChanges(shellcon.AD_APPLY_ALL)
    finally:
        pythoncom.CoUninitialize()
    force_refresh_syspar()
