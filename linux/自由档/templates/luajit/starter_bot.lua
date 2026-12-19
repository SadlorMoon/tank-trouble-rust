-- Minimal zero-dependency LuaJIT starter bot wired to `sdk/libtank_sim.so` via FFI.
--
-- Run:
--   luajit templates/luajit/starter_bot.lua
--
-- When freezing a bot directory, copy `starter_bot.lua`, `sim_client.lua`, `json.lua`,
-- and `libtank_sim.so` into the same folder.

local src = debug.getinfo(1, "S").source
if src:sub(1, 1) == "@" then src = src:sub(2) end
local here = src:match("^(.*)[/\\]") or "."
package.path = here .. "/?.lua;" .. here .. "/../../sdk/?.lua;sdk/?.lua;" .. package.path

local json = require("json")
local SimClient = require("sim_client").SimClient

-- Construct & warm up native DLL once at process startup so tick 0 never pays cold-load latency.
local sim = SimClient.new()
sim:rules()

local prev_fire = false

for line in io.lines() do
  if line ~= "" then
    local ok_dec, obs = pcall(json.decode, line)
    if ok_dec and type(obs) == "table" then
      if obs.type == "end" then
        break
      elseif obs.type == "tick" then
        local out = {
          round = obs.round,
          tick = obs.tick,
          forward = false,
          backward = false,
          left = false,
          right = false,
          fire = false,
          thought = "",
        }
        local me = nil
        for _, t in ipairs(obs.tanks or {}) do
          if t.id == obs.my_id then
            me = t
            break
          end
        end
        if me and me.alive then
          sim:load_obs(line)
          if me.team ~= nil and obs.tick == 0 then
            out.say = "ready"
          end
          local _inbox = obs.team_msgs or {}

          local target, best_d = nil, 1e18
          for _, t in ipairs(obs.tanks or {}) do
            if t.alive and t.id ~= obs.my_id and (me.team == nil or t.team ~= me.team) then
              local dx, dy = t.x - me.x, t.y - me.y
              local d = math.sqrt(dx * dx + dy * dy)
              if d < best_d then
                best_d = d
                target = t
              end
            end
          end

          if target then
            -- Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
            local goal_deg = (math.deg(math.atan2(target.x - me.x, -(target.y - me.y))) + 360) % 360
            local diff = ((goal_deg - me.angle + 540) % 360) - 180
            out.left = diff < -6
            out.right = diff > 6
            out.forward = math.abs(diff) < 40

            local safe_shot = false
            if math.abs(diff) < 12 and not prev_fire then
              local scale = (obs.maze and obs.maze.scale) or 64
              local rad = math.rad(me.angle)
              local muzzle = 0.28125 * scale
              local speed = 0.09 * scale
              local tr = sim:trace_bullet_hit(
                me.x + math.sin(rad) * muzzle,
                me.y - math.cos(rad) * muzzle,
                math.sin(rad) * speed,
                -math.cos(rad) * speed,
                obs.my_id, 60, 250
              )
              safe_shot = tr.hit_tank ~= obs.my_id
            end
            out.fire = safe_shot
            out.thought = safe_shot and "试射" or "接敌"
            prev_fire = safe_shot
          else
            prev_fire = false
          end
        else
          prev_fire = false
        end
        io.write(json.encode(out) .. "\n")
        io.flush()
      end
    end
  end
end
