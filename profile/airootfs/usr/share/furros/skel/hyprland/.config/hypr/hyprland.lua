-- FurrOS · Hyprland
local mod = "SUPER"
local config = os.getenv("XDG_CONFIG_HOME") or (os.getenv("HOME") .. "/.config")
local keyboard = config .. "/furros/keyboard-hypr.lua"

hl.monitor({ output = "", mode = "preferred", position = "auto", scale = 1 })
hl.config({
    general = { gaps_in = 5, gaps_out = 12, border_size = 2, layout = "dwindle" },
    decoration = { rounding = 10 },
    misc = { disable_hyprland_logo = true, disable_splash_rendering = true },
})

local layout = io.open(keyboard, "r")
if layout then
    layout:close()
    dofile(keyboard)
end

hl.on("hyprland.start", function()
    hl.exec_cmd("furros-wallpaper")
    hl.exec_cmd("waybar")
    hl.exec_cmd("mako")
    hl.exec_cmd("nm-applet --indicator")
    hl.exec_cmd("/usr/lib/polkit-kde-authentication-agent-1")
    hl.exec_cmd("furros-firstrun")
end)

hl.bind(mod .. " + Return", hl.dsp.exec_cmd("kitty"))
hl.bind(mod .. " + D", hl.dsp.exec_cmd("wofi --show drun"))
hl.bind(mod .. " + Space", hl.dsp.exec_cmd("wofi --show drun"))
hl.bind(mod .. " + E", hl.dsp.exec_cmd("thunar"))
hl.bind(mod .. " + L", hl.dsp.exec_cmd("hyprlock"))
hl.bind(mod .. " + F1", hl.dsp.exec_cmd("furros-academy"))
hl.bind(mod .. " + Q", hl.dsp.window.close({}))
hl.bind(mod .. " + Left", hl.dsp.focus({ direction = "left" }))
hl.bind(mod .. " + Right", hl.dsp.focus({ direction = "right" }))
hl.bind(mod .. " + Up", hl.dsp.focus({ direction = "up" }))
hl.bind(mod .. " + Down", hl.dsp.focus({ direction = "down" }))
hl.bind(mod .. " + Shift + M", hl.dsp.exit())

for number = 1, 9 do
    local workspace = tostring(number)
    hl.bind(mod .. " + " .. workspace, hl.dsp.focus({ workspace = workspace }))
    hl.bind(mod .. " + Shift + " .. workspace, hl.dsp.window.move({ workspace = workspace }))
end
