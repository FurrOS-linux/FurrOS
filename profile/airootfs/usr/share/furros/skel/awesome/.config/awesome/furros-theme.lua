local filesystem = require("gears.filesystem")
local theme = dofile(filesystem.get_themes_dir() .. "default/theme.lua")

theme.bg_normal = "#211820"
theme.bg_focus = "#73e4e7"
theme.fg_normal = "#f6eaf2"
theme.fg_focus = "#211820"
theme.border_focus = "#73e4e7"
theme.useless_gap = 8

return theme
