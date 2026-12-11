local awful = require("awful")
local gears = require("gears")

root.keys(gears.table.join(root.keys(),
    awful.key({ "Mod4" }, "d", function() awful.spawn("rofi -show drun") end),
    awful.key({ "Mod4" }, "F1", function() awful.spawn("furros-academy") end)
))
