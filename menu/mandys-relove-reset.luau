--!strict
-- Mandy's ReLove: "Reset Hair" and "Reset Outfit" (GitHub issue #5) on the mod's own page,
-- "Mandy's RL", of VISE's menu (F4 or Insert, Extensions & Custom Menus). Goes in VODKA's
-- `scripts` folder, beside VISE's `lib`. It only puts the page there: the mod
-- (plugins/mandy-love.asi) reads what is pressed from the file VISE's menu writes, and does it once,
-- only while the mod is on and Lucia is Mandy. Nothing is drawn: the page is VISE's own.
--
-- 1.3.5: two switches, for the settings `names` and `map_letter`. They work the same way. VISE's menu
-- takes a switch's state only the first time it sees it, and keeps its own from then on: so they are put
-- in once the mod says how the settings are, and never written again.
--
-- 1.4.0: two more switches, the same way: "Training Shows" (`fitness`) and "Mandy's Animations" (`anim_own`).
-- The parts of the animations can be set in protagonist-swap.ini.

local MenuBridge = require("menu_bridge")

local bridge = MenuBridge.new()
local page = bridge:add_menu("mandys_relove", "Mandy's RL", "Mandy's ReLove: give Mandy her own look back, and choose what shows as hers.")
page:add_action(
    "reset_hair",
    "Reset Hair",
    "Mandy's own hair, brows and make-up again, in place of the salon's and the mirror's. A new visit to the salon or the mirror goes on her again."
)
page:add_action(
    "reset_outfit",
    "Reset Outfit",
    "Mandy's own outfit again, in place of the clothes she wears now. New clothes from the wardrobe or a shop, and the story's, go on her again."
)
bridge:sync(true)

-- Where the mod says how its settings are: "MNDY", at +16 the switches, at +20 the animations'.
local BOARD = 0x4D524C000000
local MARK = 0x59444E4D

-- The switches, as the mod has them (4: it says so, 1: names, 2: the letter, 8: her training shows). A
-- mod without them says 0.
local switches = false
-- The animations' (64: the mod says so, 1: on).
local anim_switches = false

local function put_switches()
    local ok, said = pcall((vise :: any).memory.read, BOARD, 32)
    if not ok or said == nil or buffer.readu32(said, 0) ~= MARK then
        return
    end
    local on = buffer.readu32(said, 16)
    if not switches and bit32.btest(on, 4) then
        switches = true
        page:add_toggle(
            "names",
            "Swap Names",
            "On: Mandy and Lucia change names in the game's texts and prompts. Off: the game's own names; only the looks change. Needs swap_places = on in the settings.",
            bit32.btest(on, 1)
        )
        page:add_toggle(
            "map_letter",
            "Mandy's M on the Map",
            "On: Mandy's M in place of Lucia's L. Off: Lucia's L stays. Needs swap_places = on in the settings.",
            bit32.btest(on, 2)
        )
        page:add_toggle(
            "fitness",
            "Training Shows",
            "On: the game's exercise shows on Mandy's body as it does on Lucia's: abs, muscle and a firmer shape as Lucia trains. Off: Mandy's body stays as it is.",
            bit32.btest(on, 8)
        )
    end
    local anim = buffer.readu32(said, 20)
    if not anim_switches and bit32.btest(anim, 64) then
        anim_switches = true
        page:add_toggle(
            "anim_own",
            "Mandy's Animations",
            "On: Mandy stands, walks, runs and sneaks with her own animations. Off: she moves as Lucia.",
            bit32.btest(anim, 1)
        )
    end
end

vise.on_tick(function(_dt: number)
    -- Put in again until VISE's menu has it (it may not be there yet at the start).
    put_switches()
    bridge:sync()
end)
