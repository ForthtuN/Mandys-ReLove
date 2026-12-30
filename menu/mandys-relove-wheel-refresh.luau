-- SPDX-License-Identifier: GPL-3.0-or-later
-- FortuN / Mandy's ReLove: optional one-shot switch HUD portrait refresh.
-- Inspiration: Modmee Character Editor (GPLv3), its hud_portrait implementation:
-- https://github.com/Modmee/modmee-character-editor/blob/7da0ead9bf2053d22558f1c3ce97231131c076a5/source/src/orig.inc#L1070-L1200
-- Independently implemented for VISE 1.2.0; uses existing game natives only.
-- Opt-in: put this script in VISE scripts/ while playing as Mandy (Lucia story slot).
-- Remove the script after it logs success/failure; it only runs once per script load.
-- Does not replace files, textures, models, audio, or write a save.

local LUCIA = 0xD058819F
local BOARD = 0x4D524C000000
local MARK = 0x59444E4D
local ZERO = "0x0000000000000000"
local elapsed, nextPoll, stableSince = 0, 0, 0
local armedAt, lastLogAt, loggedReason, lastObserved = nil, -5, nil, nil
local actor, key, before = nil, nil, nil
local deadline, done = 0, false
local lastReason = "waiting for VISE"
local failedNative = nil

local function waitFor(reason)
    if failedNative then reason = reason .. "; native unavailable: " .. failedNative end
    lastReason = reason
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
    if not hasBoard() then return nil, "ReLove status board unavailable" end
    if call("PLAYER::_GET_PLAYER_CHARACTER_HASH", "i32->u32", 0) ~= LUCIA then
        return nil, "not Lucia story slot"
    end
    if call("0x5729033625EDA6F2", "->b") ~= false then return nil, "cutscene" end
    if call("0xAD6886E212DF34E0", "->b") ~= false then return nil, "character switching" end
    if call("0xF5B05E48C919637E", "->b") ~= false then return nil, "save active/unknown" end
    if call("0x0F62045B14D3B3B1", "->b") ~= false then return nil, "save queued/unknown" end
    if call("0x0430B50DC8065BD9", "->b") ~= true then return nil, "screen not ready" end
    if call("PLAYER::IS_PLAYER_CONTROL_ON", "i32->b", 0) ~= true then return nil, "player control unavailable" end
    -- Do not attempt a story headshot in the avatar game mode.
    if call("0xE77C20FCE7C8AA9F", "->b") ~= false then return nil, "avatar mode" end
    local ped = call("PLAYER::GET_PLAYER_PED", "i32->h", 0)
    if not ped or not vise.native.handle_valid(ped) or
        call("ENTITY::DOES_ENTITY_EXIST", "h->b", ped) ~= true then
        return nil, "no live player"
    end
    return ped, "ready"
end

vise.log("ReLove wheel portrait: one-shot armed; stay as Mandy in free roam")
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
        actor, stableSince = nil, elapsed
    end
    lastObserved = elapsed
    if elapsed < nextPoll then return end
    nextPoll = elapsed + 0.25
    if elapsed > 180 then finish("timed out (" .. lastReason .. ")"); return end
    if not vise.native.available() then
        failedNative = nil
        waitFor("native invoker unavailable")
        return
    end

    failedNative = nil
    local ped, reason = settledPed()
    lastReason = reason
    if key then
        -- A request has already been accepted. Do not retry or render another ped.
        if ped ~= actor then finish("actor changed or became busy after request"); return end
        local now = call("0x85F32F00ECA27047", "u32->u64", key)
        if nonzeroTexture(now) and now ~= before then
            finish("fresh switch portrait confirmed")
        elseif elapsed >= deadline then
            finish("no fresh texture returned")
        end
        return
    end

    if not ped then waitFor(reason); actor = nil; stableSince = elapsed; return end
    if ped ~= actor then actor = ped; stableSince = elapsed; waitFor("real Lucia actor settling"); return end
    if elapsed - stableSince < 5 then return end

    if call("0xECEBA71714785DB6", "u32->b", 0xE5D3FEB6) ~= true then
        waitFor("portrait preset unavailable"); return
    end
    local candidate = call("0x45651669594B90BA", "u32->u32", LUCIA)
    if type(candidate) ~= "number" or candidate == 0 or candidate == 0xffffffff then
        waitFor("story portrait key unavailable"); return
    end
    local old = call("0x85F32F00ECA27047", "u32->u64", candidate)
    if not nonzeroTexture(old) or call("0xD63B41849A1396D8", "->b") ~= true then
        waitFor("portrait studio or original texture not ready"); return
    end
    if settledPed() ~= ped then actor = nil; stableSince = elapsed; return end
    -- The documented native takes u32 portrait key, 16-byte ped handle, i32 option.
    if call("0x07F7AC553636FE1F", "u32,h,i32->b", candidate, ped, 0) ~= true then
        finish("game declined portrait request"); return
    end
    key, before, deadline = candidate, old, elapsed + 32
    vise.log("ReLove wheel portrait: request accepted for actual Lucia-slot player")
end)
