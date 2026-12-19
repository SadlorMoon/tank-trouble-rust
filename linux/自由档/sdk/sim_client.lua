-- Zero-dependency LuaJIT FFI client for the Pure-4399 zero-cheat simulator (`tank_sim.dll`).
-- Copy `sim_client.lua`, `json.lua`, and `tank_sim.dll` beside your LuaJIT bot.
local ffi = require("ffi")
local json = require("json")

ffi.cdef[[
  uint32_t sim_abi_version(void);
  const uint8_t* sim_out_ptr(void);
  uint32_t sim_out_len(void);
  uint32_t sim_rules_json(void);
  uint32_t sim_load_obs(const uint8_t* ptr, size_t len);
  uint32_t sim_save_slot(uint32_t slot);
  uint32_t sim_restore_slot(uint32_t slot);
  uint32_t sim_step(const uint8_t* ptr, size_t len);
  uint32_t sim_step_n(const uint8_t* ptr, size_t len, uint32_t ticks);
  uint32_t sim_state_json(void);
  uint32_t sim_trace_bullet(double x, double y, double vx, double vy, int32_t owner, uint32_t max_ticks);
  uint32_t sim_trace_bullet_aged(double x, double y, double vx, double vy, int32_t owner, uint32_t max_ticks, uint32_t ticks_left);
  uint32_t sim_trace_bullet_hit(double x, double y, double vx, double vy, int32_t owner, uint32_t max_ticks);
  uint32_t sim_trace_bullet_aged_hit(double x, double y, double vx, double vy, int32_t owner, uint32_t max_ticks, uint32_t ticks_left);
  uint32_t sim_probe(const uint8_t* ptr, size_t len, uint32_t stride, uint32_t ticks, int32_t watch);
]]

local function default_lib_name()
  if ffi.os == "Windows" then return "tank_sim.dll"
  elseif ffi.os == "OSX" then return "libtank_sim.dylib"
  else return "libtank_sim.so" end
end

local function script_dir()
  local src = debug.getinfo(1, "S").source
  if src:sub(1, 1) == "@" then src = src:sub(2) end
  return src:match("^(.*)[/\\]") or "."
end

local SimClient = {}
SimClient.__index = SimClient

function SimClient.new(explicit_path)
  local name = default_lib_name()
  local dir = script_dir()
  local candidates = {}
  if explicit_path and explicit_path ~= "" then
    candidates[1] = explicit_path
  else
    candidates = {
      dir .. "/" .. name,
      name,
      "sdk/" .. name,
      dir .. "/../sdk/" .. name,
      dir .. "/../../sdk/" .. name,
    }
  end
  local lib, loaded_path
  for _, p in ipairs(candidates) do
    local ok, handle = pcall(ffi.load, p)
    if ok and handle then
      lib = handle
      loaded_path = p
      break
    end
  end
  if not lib then
    error("SimClient: failed to load " .. name .. " (copy " .. name .. " beside bot.lua or into sdk/)")
  end
  return setmetatable({ lib = lib, loaded_path = loaded_path }, SimClient)
end

function SimClient:_read_out_str()
  local n = tonumber(self.lib.sim_out_len())
  if n <= 0 then return "{}" end
  local ptr = self.lib.sim_out_ptr()
  if ptr == nil then return "{}" end
  return ffi.string(ptr, n)
end

function SimClient:_read_out()
  return json.decode(self:_read_out_str())
end

function SimClient:abi_version()
  return tonumber(self.lib.sim_abi_version())
end

function SimClient:rules()
  self.lib.sim_rules_json()
  return self:_read_out()
end

function SimClient:load_obs(obs)
  local raw = type(obs) == "string" and obs or json.encode(obs)
  local ok = tonumber(self.lib.sim_load_obs(raw, #raw))
  local out = self:_read_out()
  if ok ~= 1 then
    error("sim_load_obs failed: " .. tostring(out and out.error or "unknown"))
  end
  return out
end

function SimClient:save_slot(slot)
  return tonumber(self.lib.sim_save_slot(slot)) == 1
end

function SimClient:restore_slot(slot)
  return tonumber(self.lib.sim_restore_slot(slot)) == 1
end

-- IMPORTANT: keys[i] (1-based in Lua) controls obs.tanks[i] (list index, NOT tank.id).
function SimClient:step(keys)
  local n = #keys
  local buf = ffi.new("uint8_t[?]", n)
  for i = 1, n do buf[i - 1] = bit.band(keys[i], 0x1F) end
  self.lib.sim_step(buf, n)
  return self:_read_out()
end

function SimClient:step_n(keys, ticks)
  local n = #keys
  local buf = ffi.new("uint8_t[?]", n)
  for i = 1, n do buf[i - 1] = bit.band(keys[i], 0x1F) end
  self.lib.sim_step_n(buf, n, ticks)
  return self:_read_out()
end

function SimClient:state()
  self.lib.sim_state_json()
  return self:_read_out()
end

function SimClient:trace_bullet(x, y, vx, vy, owner, max_ticks, ticks_left)
  owner = owner == nil and -1 or owner
  max_ticks = max_ticks or 120
  ticks_left = ticks_left or 250
  if ticks_left == 250 then
    self.lib.sim_trace_bullet(x, y, vx, vy, owner, max_ticks)
  else
    self.lib.sim_trace_bullet_aged(x, y, vx, vy, owner, max_ticks, ticks_left)
  end
  return self:_read_out()
end

-- Fast scalar-only variant: omits `points`, ideal for multi-angle sweeps.
function SimClient:trace_bullet_hit(x, y, vx, vy, owner, max_ticks, ticks_left)
  owner = owner == nil and -1 or owner
  max_ticks = max_ticks or 120
  ticks_left = ticks_left or 250
  if ticks_left == 250 then
    self.lib.sim_trace_bullet_hit(x, y, vx, vy, owner, max_ticks)
  else
    self.lib.sim_trace_bullet_aged_hit(x, y, vx, vy, owner, max_ticks, ticks_left)
  end
  return self:_read_out()
end

-- plans[p][t][tank_idx] (1-based Lua tables, indexed by obs.tanks order, NOT tank.id; watch is tank.id).
function SimClient:probe(plans, watch)
  watch = watch == nil and -1 or watch
  local num_plans = #plans
  if num_plans == 0 or #plans[1] == 0 then
    error("probe needs at least one non-empty plan")
  end
  local ticks = #plans[1]
  local stride = 1
  for p = 1, num_plans do
    for t = 1, ticks do
      if #plans[p][t] > stride then stride = #plans[p][t] end
    end
  end
  local total = num_plans * ticks * stride
  local buf = ffi.new("uint8_t[?]", total)
  local idx = 0
  for p = 1, num_plans do
    for t = 1, ticks do
      local row = plans[p][t]
      for j = 1, stride do
        buf[idx] = bit.band(row[j] or 0, 0x1F)
        idx = idx + 1
      end
    end
  end
  self.lib.sim_probe(buf, total, stride, ticks, watch)
  local out = self:_read_out()
  if not out.ok then error("sim_probe failed: " .. tostring(out.error)) end
  return out.results
end

return { SimClient = SimClient }
