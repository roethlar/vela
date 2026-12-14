-- Drive the external trigger with mpv events in a known order, including
-- timers that run before a property change has been delivered.
local trigger = ...
local events, observers = {}, {}
local props = { pause = false, ["core-idle"] = false, ["video-crop"] = "" }
local timer, attempts = nil, 0
package.loaded["mp.options"] = {
    read_options = function(options, prefix)
        assert(prefix == "vela-autocrop" and options.delay == 5)
        options.delay = 2
    end,
}
mp = {
    register_event = function(name, fn) events[name] = fn end,
    observe_property = function(name, _, fn) observers[name] = fn end,
    set_property_native = function(name, value) props[name] = value end,
    get_property_native = function(name) return props[name] end,
    get_property = function(name) return props[name] end,
    add_timeout = function(delay, fn)
        assert(delay == 2 and not timer, "expected one configured timer")
        timer = { fire = fn, kill = function() timer = nil end }
        return timer
    end,
    commandv = function(command, binding)
        assert(command == "script-binding" and binding == "autocrop/toggle_crop")
        attempts = attempts + 1
    end,
}
dofile(trigger)
assert(props["user-data/vela-autocrop/loaded"])

local function change(name, value)
    props[name] = value
    observers[name](name, value)
end

local function expire()
    assert(timer, "automatic detection never armed")
    local fire = timer.fire
    timer = nil
    fire()
end

for _, blocked in ipairs({ "pause", "core-idle" }) do
    attempts = 0
    props[blocked] = true
    events["file-loaded"]()
    events["playback-restart"]()
    assert(not timer, "started while blocked by " .. blocked)
    change(blocked, false)
    local first = assert(timer, "no timer after " .. blocked)
    change(blocked, true)
    assert(not timer, "kept counting during " .. blocked)
    change(blocked, false)
    assert(timer and timer ~= first, "did not restart delay after " .. blocked)

    props[blocked] = true -- observer notification is still queued
    expire()
    assert(attempts == 0, "spent the attempt during " .. blocked)
    change(blocked, false)
    expire()
    assert(attempts == 1, "missed the attempt after " .. blocked)
    events["playback-restart"]()
    assert(not timer, "a seek retried detection")
    events["end-file"]()
end

events["file-loaded"]()
assert(not timer, "started before playback")
change("video-crop", "960x540+160+0")
change("video-crop", "")
events["playback-restart"]()
assert(not timer, "overrode a manual crop and undo")
events["end-file"]()

events["file-loaded"]()
events["playback-restart"]()
assert(timer, "a manual crop disabled automatic detection for the next file")
events["end-file"]()
assert(not timer, "timer survived end-file")
events["playback-restart"]()
assert(not timer, "pending detection survived end-file")
