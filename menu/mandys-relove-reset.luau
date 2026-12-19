--!strict
-- Mandy's ReLove: "Reset Hair" and "Reset Outfit" (GitHub issue #5) on the mod's own page,
-- "Mandy's RL", of VISE's menu (F4 or Insert, Extensions & Custom Menus). Goes in VODKA's
-- `scripts` folder, beside VISE's `lib`. It only puts the page there: the mod
-- (plugins/mandy-love.asi) reads what is pressed from the file VISE's menu writes, and does it once,
-- only while the mod is on and Lucia is Mandy. Nothing is drawn: the page is VISE's own.
--
-- It also gives Mandy's own hairstyle its picture in the salon and the mirror, the one in the folder
-- `mandys-relove` beside this file. The mod says when one of the two is open; only then is the picture
-- in the game, and never while a save is loading.

local MenuBridge = require("menu_bridge")

local bridge = MenuBridge.new()
local page = bridge:add_menu("mandys_relove", "Mandy's RL", "Mandy's ReLove: give Mandy her own look back.")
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

-- Where the mod says it: "MNDY", 2, whether the picture is wanted, whether it can be given back.
-- The second: VISE 0.4.0 may leave a mark on a picture that stops the game when it is given back,
-- and the mod takes it off first.
local BOARD = 0x4D524C000000
local MARK = 0x59444E4D
local FILE = "mandys-relove/hair-default.png"
local NAME = "mandys_relove_hair"
local LOADING = { "SCRIPT::_SAVEGAME_IS_LOAD_PENDING", "DLC::GET_IS_LOADING_SCREEN_ACTIVE" }

local ours: string? = nil
local tries, wait = 0, 0

local function says(): (boolean, boolean)
    local ok, page = pcall((vise :: any).memory.read, BOARD, 16)
    if not ok or page == nil or buffer.readu32(page, 0) ~= MARK or buffer.readu32(page, 4) ~= 2 then
        return false, false
    end
    return buffer.readu32(page, 8) == 1, buffer.readu32(page, 12) == 1
end

-- A question that cannot be asked counts as loading: then there is no picture of ours.
local function save_loading(): boolean
    for _, name in ipairs(LOADING) do
        local ok, yes = pcall(vise.native.call, name, "->b")
        if not ok or yes then
            return true
        end
    end
    return false
end

local function give_back()
    local key = ours
    local _, can_go = says()
    if key ~= nil and can_go then
        ours = nil
        wait = 120
        pcall((vise :: any).gameui.picture_release, key)
        vise.log("mandys-relove: the hairstyle's picture is given back")
    end
end

local function put()
    local g = (vise :: any).gameui
    if type(g) ~= "table" or type(g.picture_load) ~= "function" or type(g.picture_release) ~= "function" then
        tries = 3
        vise.log("mandys-relove: this VISE cannot load a picture: the hairstyle has the game's")
        return
    end
    tries += 1
    wait = 120
    local ok, key, why = pcall(g.picture_load, FILE, NAME)
    if not ok or type(key) ~= "string" then
        vise.log("mandys-relove: the hairstyle's picture was not loaded: " .. tostring(if ok then why else key))
        return
    end
    ours = key
    tries = 0
    vise.log("mandys-relove: the hairstyle's picture is loaded")
end

vise.on_tick(function(_dt: number)
    -- Put in again until VISE's menu has it (it may not be there yet at the start).
    bridge:sync()

    if wait > 0 then
        wait -= 1
    end
    local want = says()
    if not want then
        tries = 0
    end
    if ours ~= nil then
        if not want or save_loading() then
            give_back()
        end
    elseif want and tries < 3 and wait == 0 and not save_loading() then
        put()
    end
end)

vise.on_unload(function()
    give_back()
end)
