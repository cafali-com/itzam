-- Itzam — Omarchy / Hyprland Integration (Hyprland 0.53+ Lua config)
-- Load from ~/.config/hypr/hyprland.lua:
--   require("hypr.itzam")

-- Global trigger shortcut (<1 ms Unix socket wakeup to running Itzam instance)
-- Left-hand and conflict-free across Omarchy defaults (R = Rewrite)
o.bind("SUPER + SHIFT + R", "Itzam Rewrite", "itzam --trigger")

-- Keep Itzam's floating HUD frameless, transparent, blur-free, and non-stealing
o.window({ class = "^itzam$", title = "^Itzam Overlay$" }, {
  float = true,
  pin = true,
  border_size = 0,
  no_blur = true,
  no_shadow = true,
  no_anim = true,
  no_dim = true,
  no_initial_focus = true,
  no_follow_mouse = true,
  opacity = "1.0 override 1.0 override",
  ["hyprbars:no_bar"] = true,
})
