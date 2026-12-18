-- SubnauticaMapBridge v1
-- Exports the player's world position and camera yaw to a temp JSON file
-- for Subnautica Map Overlay.

local BRIDGE_VERSION = 1

-- Calibration constants (UE5 default units are cm; map uses meters).
local UNIT_SCALE = 0.01
local X_SIGN = 1.0
local Y_SIGN = 1.0
local Z_SIGN = 1.0
local YAW_OFFSET = 0.0

local POLL_INTERVAL_MS = 250
local MOVE_THRESHOLD_M = 0.5
local YAW_THRESHOLD_DEG = 3.0
local HEARTBEAT_SEC = 5

local function resolve_output_path()
    local temp = os.getenv("TEMP") or os.getenv("TMP")
    if temp and #temp > 0 then
        return temp .. "\\subnautica-map-pos.json"
    end
    local tmpdir = os.getenv("TMPDIR") or "/tmp"
    return tmpdir .. "/subnautica-map-pos.json"
end

local OUTPUT_PATH = resolve_output_path()

local last_x, last_y, last_z, last_yaw = nil, nil, nil, nil
local last_write_time = 0

local function normalize_yaw(yaw)
    if type(yaw) ~= "number" then
        return nil
    end
    local n = (yaw + YAW_OFFSET) % 360.0
    if n < 0 then
        n = n + 360.0
    end
    return n
end

local function read_player_pose()
    local pc = FindFirstOf("PlayerController")
    if not pc or not pc:IsValid() then
        return nil
    end

    local target = nil
    local ok_pawn, pawn = pcall(function() return pc.Pawn end)
    if ok_pawn and pawn and pawn:IsValid() then
        target = pawn
    end

    local ok_cam, cam = pcall(function() return pc.PlayerCameraManager end)
    if not target and ok_cam and cam and cam:IsValid() then
        local ok_vt, vt = pcall(function() return cam:GetViewTarget() end)
        if ok_vt and vt and vt:IsValid() then
            target = vt
        end
    end

    if not target then
        return nil
    end

    local ok_loc, loc = pcall(function() return target:K2_GetActorLocation() end)
    if not ok_loc or not loc then
        return nil
    end

    local x = loc.X * UNIT_SCALE * X_SIGN
    local y = loc.Y * UNIT_SCALE * Y_SIGN
    local z = loc.Z * UNIT_SCALE * Z_SIGN

    local yaw = nil
    if ok_cam and cam and cam:IsValid() then
        local ok_rot, rot = pcall(function() return cam:GetCameraRotation() end)
        if ok_rot and rot and type(rot.Yaw) == "number" then
            yaw = normalize_yaw(rot.Yaw)
        end
    end
    if yaw == nil then
        local ok_rot, rot = pcall(function() return target:K2_GetActorRotation() end)
        if ok_rot and rot and type(rot.Yaw) == "number" then
            yaw = normalize_yaw(rot.Yaw)
        end
    end

    return x, y, z, yaw
end

local function yaw_delta(a, b)
    if a == nil or b == nil then
        return a == b and 0 or 360
    end
    local diff = math.abs(a - b) % 360.0
    if diff > 180.0 then
        diff = 360.0 - diff
    end
    return diff
end

local function should_write(x, y, z, yaw, now)
    if last_x == nil then
        return true
    end
    if (now - last_write_time) >= HEARTBEAT_SEC then
        return true
    end
    if math.abs(x - last_x) >= MOVE_THRESHOLD_M
        or math.abs(y - last_y) >= MOVE_THRESHOLD_M
        or math.abs(z - last_z) >= MOVE_THRESHOLD_M
    then
        return true
    end
    if yaw_delta(yaw, last_yaw) >= YAW_THRESHOLD_DEG then
        return true
    end
    return false
end

local function write_pose(x, y, z, yaw, now)
    local yaw_json = yaw ~= nil and string.format("%.1f", yaw) or "null"
    local payload = string.format(
        '{"x":%.2f,"y":%.2f,"z":%.2f,"yaw":%s,"updatedAt":%d,"v":%d}\n',
        x, y, z, yaw_json, now, BRIDGE_VERSION
    )
    local f = io.open(OUTPUT_PATH, "w")
    if not f then
        return
    end
    f:write(payload)
    f:close()
    last_x, last_y, last_z, last_yaw = x, y, z, yaw
    last_write_time = now
end

LoopAsync(POLL_INTERVAL_MS, function()
    local ok, x, y, z, yaw = pcall(read_player_pose)
    if ok and x ~= nil then
        local now = os.time()
        if should_write(x, y, z, yaw, now) then
            pcall(write_pose, x, y, z, yaw, now)
        end
    end
    return false
end)
