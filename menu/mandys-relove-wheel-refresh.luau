-- SPDX-License-Identifier: GPL-3.0-or-later
-- FortuN / Mandy's ReLove: optional one-shot-per-protagonist switch HUD portrait refresh.
-- Inspiration: Modmee Character Editor (GPLv3), its hud_portrait implementation:
-- https://github.com/Modmee/modmee-character-editor/blob/7da0ead9bf2053d22558f1c3ce97231131c076a5/source/src/orig.inc#L1070-L1200
-- Independently implemented for VISE 1.2.0; uses existing game natives only.
-- Opt-in: put this script in VISE scripts/, then play as each protagonist in free roam.
-- It makes at most one portrait request per actual played protagonist, then stops.
-- Remove after both results are logged. Waiting or loading does not consume an attempt.
-- Does not replace files, textures, models, audio, or write a save.

local LUCIA = 0xD058819F
local JASON = 0x072B3FF4
local complete = {}
local BOARD = 0x4D524C000000
local MARK = 0x59444E4D
local ZERO = "0x0000000000000000"
local elapsed, nextPoll, stableSince = 0, 0, 0
local armedAt, lastLogAt, loggedReason, lastObserved = nil, -5, nil, nil
local actor, who, key, before = nil, nil, nil, nil
local deadline, done = 0, false
local failedNative = nil

local function waitFor(reason)
    if failedNative then reason = reason .. "; native unavailable: " .. failedNative end
    if reason ~= loggedReason and elapsed - lastLogAt >= 5 then
        loggedReason, lastLogAt = reason, elapsed
        vise.log("ReLove wheel portrait: waiting (" .. reason .. ")")
    end
end

local function call(hash, signature, ...)
    failedNative = nil
    local ok, value = pcall(vise.native.call, hash, signature, ...)
    if ok then return value end
    failedNative = hash
    return nil
end

local function finish(message)
    done = true
    vise.log("ReLove wheel portrait: " .. message .. "; remove this one-shot script")
end

local function slotName(slot)
    return slot == LUCIA and "Mandy/Lucia" or "Jason"
end

local function slotResult(message)
    vise.log("ReLove wheel portrait: " .. slotName(who) .. ": " .. message)
    complete[who] = true
    actor, who, key, before, deadline = nil, nil, nil, nil, 0
    stableSince = elapsed
    if complete[LUCIA] and complete[JASON] then
        finish("both story slots processed")
    end
end

local function hasBoard()
    local ok, mark = pcall(function()
        local data = vise.memory.read(BOARD, 32)
        return data ~= nil and buffer.readu32(data, 0) == MARK
    end)
    return ok and mark == true
end

local function nonzeroTexture(value)
    return type(value) == "string" and string.lower(value) ~= ZERO and value ~= "0x0"
end

-- Fail closed: missing native, invocation error or ambiguous return blocks a request.
local function settledPed()
    if not hasBoard() then return nil, nil, "ReLove status board unavailable" end
    local slot = call("PLAYER::_GET_PLAYER_CHARACTER_HASH", "i32->u32", 0)
    if slot ~= LUCIA and slot ~= JASON then
        return nil, nil, "no supported story slot"
    end
    if call("0x5729033625EDA6F2", "->b") ~= false then return nil, nil, "cutscene" end
    if call("0xAD6886E212DF34E0", "->b") ~= false then return nil, nil, "character switching" end
    if call("0xF5B05E48C919637E", "->b") ~= false then return nil, nil, "save active/unknown" end
    if call("0x0F62045B14D3B3B1", "->b") ~= false then return nil, nil, "save queued/unknown" end
    if call("0x0430B50DC8065BD9", "->b") ~= true then return nil, nil, "screen not ready" end
    -- IS_PLAYER_CONTROL_ON is actually an interaction-ID check in 1.0.2.1 (VISE prompt_helpers).
    if call("0xB7CB1BED799F158E", "->b") ~= true then return nil, nil, "gameplay camera not ready" end
    -- Do not attempt a story headshot in the avatar game mode.
    if call("0xE77C20FCE7C8AA9F", "->b") ~= false then return nil, nil, "avatar mode" end
    local ped = call("PLAYER::GET_PLAYER_PED", "i32->h", 0)
    if not ped or not vise.native.handle_valid(ped) or
        call("ENTITY::DOES_ENTITY_EXIST", "h->b", ped) ~= true then
        return nil, nil, "no live player"
    end
    return ped, slot, "ready"
end

vise.log("ReLove wheel portrait: armed; play as Mandy and Jason separately in free roam")
vise.on_tick(function(dt)
    if done then return end
    -- Use VISE's documented monotonic clock, even across loading pauses.
    local okClock, ms = pcall(vise.perf.now_ms)
    if not okClock or type(ms) ~= "number" or ms < 0 or ms ~= ms then
        finish("monotonic clock unavailable"); return
    end
    if armedAt == nil then
        armedAt = ms
        vise.log("ReLove wheel portrait: first tick received")
    end
    elapsed = math.max(0, (ms - armedAt) / 1000)
    if lastObserved and elapsed - lastObserved > 0.75 and not key then
        actor, who, stableSince = nil, nil, elapsed
    end
    lastObserved = elapsed
    if elapsed < nextPoll then return end
    nextPoll = elapsed + 0.25
    if not vise.native.available() then
        failedNative = nil
        waitFor("native invoker unavailable")
        return
    end

    failedNative = nil
    local ped, slot, reason = settledPed()
    if key then
        -- A request has already been accepted. Do not retry or render another ped.
        -- Keep checking the accepted slot while it remains stable. Never request
        -- another actor until this operation has finished or timed out.
        if ped == actor and slot == who then
            local now = call("0x85F32F00ECA27047", "u32->u64", key)
            if nonzeroTexture(now) and now ~= before then
                slotResult("fresh switch portrait confirmed"); return
            end
        end
        if elapsed >= deadline then
            slotResult("no fresh texture confirmed within 32 seconds")
        end
        return
    end

    if not ped then waitFor(reason); actor, who, stableSince = nil, nil, elapsed; return end
    if complete[slot] then
        waitFor("switch to the other story character")
        actor, who, stableSince = nil, nil, elapsed
        return
    end
    if ped ~= actor or slot ~= who then
        actor, who, stableSince = ped, slot, elapsed
        waitFor("real " .. slotName(slot) .. " actor settling")
        return
    end
    if elapsed - stableSince < 5 then return end

    if call("0xECEBA71714785DB6", "u32->b", 0xE5D3FEB6) ~= true then
        waitFor("portrait preset unavailable"); return
    end
    local candidate = call("0x45651669594B90BA", "u32->u32", slot)
    if type(candidate) ~= "number" or candidate == 0 or candidate == 0xffffffff then
        waitFor("story portrait key unavailable"); return
    end
    local old = call("0x85F32F00ECA27047", "u32->u64", candidate)
    local textureStatus = if type(old) ~= "string" then "unavailable"
        elseif nonzeroTexture(old) then "nonzero" else "zero"
    -- Query both readiness values even if the existing texture is missing.
    -- Report only categories, never the texture handle/pointer itself.
    local studio = call("0xD63B41849A1396D8", "->b")
    local studioStatus = if studio == true then "true"
        elseif studio == false then "false" else "unavailable"
    if textureStatus ~= "nonzero" or studio ~= true then
        waitFor("original texture=" .. textureStatus .. "; studio ready=" .. studioStatus)
        return
    end
    local checkedPed, checkedSlot = settledPed()
    if checkedPed ~= ped or checkedSlot ~= slot then actor, who, stableSince = nil, nil, elapsed; return end
    -- The documented native takes u32 portrait key, 16-byte ped handle, i32 option.
    if call("0x07F7AC553636FE1F", "u32,h,i32->b", candidate, ped, 0) ~= true then
        slotResult("game declined portrait request"); return
    end
    key, before, deadline = candidate, old, elapsed + 32
    vise.log("ReLove wheel portrait: request accepted for actual " .. slotName(slot) .. " player")
end)
