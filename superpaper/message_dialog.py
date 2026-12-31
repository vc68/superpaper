"""Error etc. info dialog.

Falls back to printing the message when wxPython is not installed or when
no wx.App has been created yet (for example in CLI mode).
"""

try:
    import wx
except ImportError:
    wx = None


def show_message_dialog(message, msg_type="Info", parent=None, style="OK"):
    """General purpose info dialog in GUI mode, print fallback in CLI mode."""
    # Type can be 'Info', 'Error', 'Question', 'Exclamation'
    if wx is None or wx.App.Get() is None:
        print("[{}] {}".format(msg_type, message))
        if style == "YES_NO":
            return False
        return None

    if style == "OK":
        dial = wx.MessageDialog(parent, message, msg_type, wx.OK|wx.STAY_ON_TOP|wx.CENTRE)
        dial.ShowModal()
        dial.Destroy()
        return None
    elif style == "YES_NO":
        dial = wx.MessageDialog(parent, message, msg_type, wx.YES_NO|wx.STAY_ON_TOP|wx.CENTRE)
        res = dial.ShowModal()
        dial.Destroy()
        if res == wx.ID_YES:
            return True
        else:
            return False
    return None
