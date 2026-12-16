"""Settings shared by the installer and the desktop customization app."""

import re


def terminal_settings(stock):
    """Support branding packages predating the Fastfetch preference."""
    return stock.replace('if [[ -z ${FURROS_NO_FETCH-}',
                         'if ! command grep -Fqx FASTFETCH=0 /etc/furros/settings.conf 2>/dev/null &&\n        [[ -z ${FURROS_NO_FETCH-}', 1)


def awesome_config(stock):
    """Apply FurrOS defaults over the rc.lua that ships with the installed Awesome."""
    text = re.sub(
        r"(?m)^([ \t]*)beautiful\.init\([^\n]*\)[ \t]*$",
        r'\1beautiful.init(os.getenv("HOME") .. "/.config/awesome/furros-theme.lua")',
        stock,
    )
    text = re.sub(r'(?m)^([ \t]*)terminal = "xterm"[ \t]*$', r'\1terminal = "alacritty"', text)
    return text.rstrip() + '''

awful.spawn.once("furros-firstrun")
awful.spawn.once("furros-picom")
awful.spawn.once("nm-applet")
awful.spawn.once("/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1")
awful.spawn.once("furros-wallpaper")
pcall(dofile, os.getenv("HOME") .. "/.config/awesome/furros-keys.lua")
'''
