--!strict
-- Runs the Windows x64 renderer directly from the installed plugin directory.

local M = {}

export type Rendered = { dir: string, meta: { [string]: any } }

local RENDER_TIMEOUT_MS = 5 * 60 * 1000

-- Tern exposes its OS, but not its CPU. Windows supplies the process architecture.
M.supported = tern.runtime.os == "windows" and string.upper(tern.getenv("PROCESSOR_ARCHITECTURE") or "") == "AMD64"

-- The last non-empty lines of a process's stderr, for an error message.
local function tail(text: string): string
	local out = {}
	for line in string.gmatch(text, "[^\r\n]+") do
		if string.match(line, "%S") then
			table.insert(out, line)
			if #out > 4 then
				table.remove(out, 1)
			end
		end
	end
	return table.concat(out, "\n")
end

-- A launch error is returned immediately; a started process reports its result through cb.
function M.render(path: string, cb: (res: Rendered?, err: string?) -> ()): string?
	if not M.supported then
		return "Office 预览仅支持 Windows x64 版 Tern。"
	end
	local bin = tern.plugin.dir .. "\\bin\\windows\\office-preview.exe"
	if not tern.fs.exists(bin) then
		return "缺少插件自带的渲染器 bin/windows/office-preview.exe。请运行 tern plugin install github.com/hal666/tern-office-preview --force 重新安装。"
	end
	local argv = { bin, "render", path, "--cache", tern.plugin.data .. "\\cache" }
	local spawned, spawn_err = pcall(tern.process.run, argv, { timeout_ms = RENDER_TIMEOUT_MS }, function(r: ProcessResult)
		if r.timed_out then
			cb(nil, "渲染超时（超过 5 分钟）")
			return
		end
		local ok, out = pcall(tern.json.decode, r.stdout)
		if ok and type(out) == "table" then
			if r.status == 0 and out.ok == true and type(out.dir) == "string" and type(out.meta) == "table" then
				cb({ dir = out.dir, meta = out.meta }, nil)
			else
				cb(nil, if type(out.error) == "string" then out.error else "渲染失败")
			end
			return
		end
		local msg = tail(r.stderr)
		cb(nil, if msg ~= "" then msg else "渲染器异常退出（" .. tostring(r.status) .. "）")
	end)
	return if spawned then nil else "无法启动渲染器：" .. tostring(spawn_err)
end

-- A part file: `{node, images = {{file, mime}}}`.
function M.read_part(dir: string, file: string): ({ [string]: any }, { { file: string, mime: string } })
	local v = tern.json.decode(tern.fs.read(dir .. "\\" .. file .. ".json"))
	return v.node, v.images or {}
end

return M
