import os
import subprocess

from libqtile import bar, hook, layout, widget
from libqtile.config import Group, Key, Screen
from libqtile.lazy import lazy

mod = "mod4"
groups = [Group(str(number)) for number in range(1, 10)]
keys = [
    Key([mod], "Return", lazy.spawn("alacritty")),
    Key([mod], "d", lazy.spawn("rofi -show drun")),
    Key([mod], "space", lazy.spawn("rofi -show drun")),
    Key([mod], "e", lazy.spawn("thunar")),
    Key([mod], "F1", lazy.spawn("furros-academy")),
    Key([mod], "q", lazy.window.kill()),
    Key([mod], "Left", lazy.layout.left()),
    Key([mod], "Right", lazy.layout.right()),
    Key([mod], "Up", lazy.layout.up()),
    Key([mod], "Down", lazy.layout.down()),
    Key([mod, "shift"], "e", lazy.shutdown()),
]
for group in groups:
    keys.extend([
        Key([mod], group.name, lazy.group[group.name].toscreen()),
        Key([mod, "shift"], group.name, lazy.window.togroup(group.name)),
    ])

layouts = [layout.Columns(margin=8, border_focus="#73e4e7"), layout.Max()]
keyboard_layouts = os.environ.get("FURROS_KBS", "us").split(",")
screens = [Screen(top=bar.Bar([
    widget.GroupBox(),
    widget.WindowName(),
    widget.KeyboardLayout(configured_keyboards=keyboard_layouts),
    widget.Systray(),
    widget.Clock(format="%H:%M"),
], 30, background="#211820"))]
mouse = []
wmname = "LG3D"


@hook.subscribe.startup_once
def start_desktop():
    for command in ("dunst", "furros-picom", "nm-applet", "furros-wallpaper", "furros-firstrun",
                    "/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1"):
        subprocess.Popen([command])
