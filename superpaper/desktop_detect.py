"""Helpers for detecting the desktop environment from session variables."""

import os


def desktop_tokens():
    """Return lowercase tokens describing the current desktop session.

    Reads DESKTOP_SESSION, XDG_CURRENT_DESKTOP and XDG_SESSION_DESKTOP and
    splits them on ':' and ';' so values like "pop:GNOME" or "ubuntu:GNOME"
    yield usable tokens.
    """
    tokens = set()
    for var in ("DESKTOP_SESSION", "XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP"):
        value = os.environ.get(var, "")
        for part in value.replace(";", ":").split(":"):
            part = part.strip().lower().replace("\\", "/").rsplit("/", 1)[-1]
            if part:
                tokens.add(part)
    return tokens


def is_gnome_family():
    """Return True for GNOME and GNOME-derived desktop environments.

    Includes GNOME variants, Unity, Ubuntu, Pop!_OS, Zorin OS, Budgie,
    Pantheon and elementary OS, which all share the GNOME background
    gsettings schema.
    """
    gnome_exact = {
        "gnome", "unity", "ubuntu", "pop", "zorin", "pantheon",
        "budgie", "budgie-desktop", "elementary", "elementary-os",
    }
    for token in desktop_tokens():
        if token in gnome_exact or token.startswith("gnome-"):
            return True
    return False


def is_cinnamon():
    """Return True when running a Cinnamon session."""
    return any("cinnamon" in token for token in desktop_tokens())


def is_mate():
    """Return True when running a MATE session."""
    return any(token == "mate" or token.startswith("mate-") for token in desktop_tokens())


def is_kde():
    """Return True when running a KDE Plasma session."""
    for token in desktop_tokens():
        if "plasma" in token or token.startswith("kde"):
            return True
    if os.environ.get("KDE_FULL_SESSION") == "true":
        return True
    return False


def is_xfce():
    """Return True when running an XFCE session."""
    xfce_sessions = {"xfce", "xubuntu", "ubuntustudio"}
    return any(token in xfce_sessions or token.startswith("xfce") for token in desktop_tokens())


def is_lxqt():
    """Return True when running LXQt or Lubuntu's LXQt session."""
    return any(token == "lubuntu" or "lxqt" in token for token in desktop_tokens())
