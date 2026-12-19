-- Lightweight zero-dependency JSON encoder/decoder for LuaJIT / Lua 5.1+ (MIT License).
local json = { _version = "1.0" }
json.null = {}

local escape_char_map = {
  ["\\"] = "\\\\", ["\""] = "\\\"", ["\b"] = "\\b",
  ["\f"] = "\\f", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t",
}

local function escape_char(c)
  return escape_char_map[c] or string.format("\\u%04x", c:byte())
end

local encode

local function encode_string(s)
  return '"' .. s:gsub('[%z\1-\31\\"]', escape_char) .. '"'
end

local function encode_table(val, stack)
  if val == json.null then return "null" end
  stack = stack or {}
  if stack[val] then error("circular reference in json.encode") end
  stack[val] = true
  local res = {}
  local is_array = false
  local n = 0
  for k, _ in pairs(val) do
    if type(k) == "number" and k >= 1 and math.floor(k) == k then
      if k > n then n = k end
      is_array = true
    else
      is_array = false
      break
    end
  end
  if is_array then
    for i = 1, n do
      res[i] = encode(val[i], stack)
    end
    stack[val] = nil
    return "[" .. table.concat(res, ",") .. "]"
  else
    local i = 0
    for k, v in pairs(val) do
      if type(k) ~= "string" then k = tostring(k) end
      i = i + 1
      res[i] = encode_string(k) .. ":" .. encode(v, stack)
    end
    stack[val] = nil
    return "{" .. table.concat(res, ",") .. "}"
  end
end

encode = function(val, stack)
  local t = type(val)
  if t == "nil" then return "null"
  elseif t == "boolean" then return val and "true" or "false"
  elseif t == "number" then
    if val ~= val or val <= -math.huge or val >= math.huge then return "null" end
    return string.format("%.14g", val)
  elseif t == "string" then return encode_string(val)
  elseif t == "table" then return encode_table(val, stack)
  else error("unsupported json type: " .. t) end
end

json.encode = encode

-- Decoder
local function skip_ws(str, idx)
  local _, e = str:find("^[ \t\r\n]*", idx)
  return (e or idx - 1) + 1
end

local parse_value

local function parse_string(str, idx)
  idx = idx + 1 -- skip opening quote
  local out = {}
  local i = idx
  local len = #str
  while i <= len do
    local c = str:sub(i, i)
    if c == '"' then
      return table.concat(out), i + 1
    elseif c == "\\" then
      local nxt = str:sub(i + 1, i + 1)
      if nxt == '"' or nxt == "\\" or nxt == "/" then out[#out + 1] = nxt; i = i + 2
      elseif nxt == "b" then out[#out + 1] = "\b"; i = i + 2
      elseif nxt == "f" then out[#out + 1] = "\f"; i = i + 2
      elseif nxt == "n" then out[#out + 1] = "\n"; i = i + 2
      elseif nxt == "r" then out[#out + 1] = "\r"; i = i + 2
      elseif nxt == "t" then out[#out + 1] = "\t"; i = i + 2
      elseif nxt == "u" then
        local hex = str:sub(i + 2, i + 5)
        local cp = tonumber(hex, 16) or 63
        if cp < 0x80 then
          out[#out + 1] = string.char(cp)
        elseif cp < 0x800 then
          out[#out + 1] = string.char(0xC0 + math.floor(cp / 64), 0x80 + (cp % 64))
        else
          out[#out + 1] = string.char(
            0xE0 + math.floor(cp / 4096),
            0x80 + (math.floor(cp / 64) % 64),
            0x80 + (cp % 64)
          )
        end
        i = i + 6
      else
        out[#out + 1] = nxt; i = i + 2
      end
    else
      local next_special = str:find('[\\"]', i)
      if not next_special then error("unterminated json string") end
      out[#out + 1] = str:sub(i, next_special - 1)
      i = next_special
    end
  end
  error("unterminated json string")
end

local function parse_number(str, idx)
  local s, e = str:find("^-?%d+%.?%d*[eE]?[+-]?%d*", idx)
  if not s then error("invalid json number at " .. idx) end
  local num = tonumber(str:sub(s, e))
  if not num then error("invalid json number: " .. str:sub(s, e)) end
  return num, e + 1
end

local function parse_array(str, idx)
  idx = skip_ws(str, idx + 1)
  local arr = {}
  if str:sub(idx, idx) == "]" then return arr, idx + 1 end
  local n = 0
  while true do
    local v
    v, idx = parse_value(str, idx)
    n = n + 1
    arr[n] = v
    idx = skip_ws(str, idx)
    local c = str:sub(idx, idx)
    if c == "]" then return arr, idx + 1
    elseif c == "," then idx = skip_ws(str, idx + 1)
    else error("expected ',' or ']' at " .. idx) end
  end
end

local function parse_object(str, idx)
  idx = skip_ws(str, idx + 1)
  local obj = {}
  if str:sub(idx, idx) == "}" then return obj, idx + 1 end
  while true do
    if str:sub(idx, idx) ~= '"' then error("expected string key at " .. idx) end
    local k, v
    k, idx = parse_string(str, idx)
    idx = skip_ws(str, idx)
    if str:sub(idx, idx) ~= ":" then error("expected ':' at " .. idx) end
    idx = skip_ws(str, idx + 1)
    v, idx = parse_value(str, idx)
    obj[k] = v
    idx = skip_ws(str, idx)
    local c = str:sub(idx, idx)
    if c == "}" then return obj, idx + 1
    elseif c == "," then idx = skip_ws(str, idx + 1)
    else error("expected ',' or '}' at " .. idx) end
  end
end

parse_value = function(str, idx)
  idx = skip_ws(str, idx)
  local c = str:sub(idx, idx)
  if c == '"' then return parse_string(str, idx)
  elseif c == "{" then return parse_object(str, idx)
  elseif c == "[" then return parse_array(str, idx)
  elseif c == "t" and str:sub(idx, idx + 3) == "true" then return true, idx + 4
  elseif c == "f" and str:sub(idx, idx + 4) == "false" then return false, idx + 5
  elseif c == "n" and str:sub(idx, idx + 3) == "null" then return nil, idx + 4
  else return parse_number(str, idx) end
end

function json.decode(str)
  local v = parse_value(str, 1)
  return v
end

return json
