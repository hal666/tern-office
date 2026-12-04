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

-- Direct argv only. Edit payloads go through stdin: no quoting, command-line length limit,
-- scratch files, or cell contents exposed in Windows process listings.
local function run(argv: {string}, payload: any?, cb: (reply: any?, err: string?) -> ()): string?
	if not M.supported then
		return "Office 预览仅支持 Windows x64 版 Tern。"
	end
	local bin = tern.plugin.dir .. "\\bin\\windows\\office-preview.exe"
	if not tern.fs.exists(bin) then
		return "缺少插件自带的渲染器 bin/windows/office-preview.exe。请运行 tern plugin install github.com/hal666/tern-office --force 重新安装。"
	end
	table.insert(argv, 1, bin)
	local opts = { timeout_ms = RENDER_TIMEOUT_MS, stdin = if payload ~= nil then tern.json.encode(payload) else nil }
	local spawned, spawn_err = pcall(tern.process.run, argv, opts, function(r: ProcessResult)
		if r.timed_out then
			cb(nil, "操作超时（超过 5 分钟）")
			return
		end
		local ok, out = pcall(tern.json.decode, r.stdout)
		if ok and type(out) == "table" then
			if r.status == 0 and out.ok == true then
				cb(out, nil)
			else
				cb(nil, if type(out.error) == "string" then out.error else "渲染器操作失败")
			end
			return
		end
		local msg = tail(r.stderr)
		cb(nil, if msg ~= "" then msg else "渲染器异常退出（" .. tostring(r.status) .. "）")
	end)
	return if spawned then nil else "无法启动渲染器：" .. tostring(spawn_err)
end

function M.render(path: string, cb: (res: Rendered?, err: string?) -> ()): string?
	return run({ "render", path, "--cache", tern.plugin.data .. "\\cache" }, nil, function(reply, err)
		if reply and type(reply.dir) == "string" and type(reply.meta) == "table" then
			cb({ dir = reply.dir, meta = reply.meta }, nil)
		else
			cb(nil, err or "渲染器未返回有效预览")
		end
	end)
end

local function inspect(verb: string, path: string, payload: any, cb: (string?, string?) -> ()): string?
	return run({ verb, path }, payload, function(reply, err)
		if reply and type(reply.text) == "string" then
			cb(reply.text, nil)
		else
			cb(nil, err or "无法取得原文")
		end
	end)
end

function M.inspect(path: string, revision: string, sheet: string, row: number, col: number, cb: (string?, string?) -> ()): string?
	return inspect("inspect", path, { revision = revision, sheet = sheet, row = row, col = col }, cb)
end

function M.inspect_word(path: string, revision: string, paragraph: number, cb: (string?, string?) -> ()): string?
	return inspect("inspect-word", path, { revision = revision, paragraph = paragraph }, cb)
end

local function save(verb: string, path: string, revision: string, destination: string?, changes: {any}, cb: (boolean, string?) -> ()): string?
	return run({ verb, path }, {
		revision = revision, destination = destination, changes = tern.json.array(changes),
	}, function(reply, err)
		cb(reply ~= nil, err)
	end)
end

function M.save(path: string, revision: string, destination: string?, changes: {any}, cb: (boolean, string?) -> ()): string?
	return save("save", path, revision, destination, changes, cb)
end

function M.save_word(path: string, revision: string, destination: string?, changes: {any}, cb: (boolean, string?) -> ()): string?
	return save("save-word", path, revision, destination, changes, cb)
end

-- A part file: `{node, images = {{file, mime}}}`.
function M.read_part(dir: string, file: string): ({ [string]: any }, { { file: string, mime: string } }, number)
	local bytes = tern.fs.read(dir .. "\\" .. file .. ".json")
	local v = tern.json.decode(bytes)
	return v.node, v.images or {}, #bytes
end

return M
