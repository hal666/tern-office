--!strict
-- The host CLI is the filesystem authority (including real paths, SQLite and exclusive outputs).
-- These checks give early feedback and never derive the operation's root from an output path.
local M = {}
local t = require("./office-text")

M.kind = "tern-office.workspace"
M.viewerScheme = "tern-tern-office:viewer/"

local function ordinary(path: string): string
	path = string.gsub(path, "/", "\\")
	if string.sub(path, 1, 4) == "\\\\?\\" and string.match(string.sub(path, 5), "^%a:\\") then
		return string.sub(path, 5)
	end
	return path
end

function M.basename(path: string): string
	return string.match(path, "[^\\/]+$") or path
end

function M.folder(file: string): string
	local dir = string.match(file, "^(.*)\\[^\\]+$") :: string
	return if #dir == 2 then dir .. "\\" else dir
end

function M.ext(path: string): string
	return string.lower(string.match(M.basename(path), "^.+%.([%w]+)$") or "")
end

-- Without a scope, only explicit local drive paths are accepted. The extended drive prefix is
-- how Tern passes canonical Windows paths. No UNC, device namespace, ADS or path traversal.
function M.path(input: any, root: string?): (string?, string?)
	if type(input) ~= "string" or input == "" then return nil, t("Enter a local file path.", "请输入本机文件路径。") end
	local path = ordinary(input)
	if not string.match(path, "^%a:\\") then
		if not root or string.match(path, "^[\\]") or string.find(path, ":", 1, true) then
			return nil, t("Use an absolute local Windows path, for example C:\\Work\\Plan.univer.", "请输入本机 Windows 绝对路径，例如 C:\\工作\\计划.univer。")
		end
		path = root .. (if string.sub(root, -1) == "\\" then "" else "\\") .. path
	end
	local rest = string.sub(path, 4)
	if rest == "" or string.sub(path, -1) == "\\" or string.find(rest, "[<>:\"|?*%c]") or string.find(rest, "\\\\", 1, true) or string.sub(rest, 1, 1) == "\\" then
		return nil, t("Enter a regular file path, not a directory, device or stream.", "请输入普通文件路径，而非目录、设备或数据流。")
	end
	for part in string.gmatch(rest, "[^\\]+") do
		if string.find(part, "[%. ]$") then return nil, t("A path component cannot end with a dot or space.", "路径中的名称不能以点或空格结尾。") end
	end
	if root then
		local prefix = string.lower(root) .. (if string.sub(root, -1) == "\\" then "" else "\\")
		if string.sub(string.lower(path), 1, #prefix) ~= prefix then
			return nil, t("Choose a file inside the open workspace folder: ", "请选择当前工作区目录内的文件：") .. root
		end
	end
	return path, nil
end

-- Never forward an arbitrary provider URL to a browser or accept credentials in its authority.
function M.viewerUrl(url: any): boolean
	if type(url) ~= "string" then return false end
	local host, port, token = string.match(url, "^http://([0-9a-f]+)%.localhost:(%d+)/launch/([%w_%-]+)$")
	local n = tonumber(port)
	return host ~= nil and #host == 32 and #token == 43 and n ~= nil and n >= 1 and n <= 65535
end

function M.setupArgs(python: string): {string}
	return { python, "-B", "-u", ordinary(tern.plugin.dir .. "\\scripts\\univer\\build.py"), "--out", ordinary(tern.plugin.data .. "\\engine") }
end

function M.setupCommand(): string
	local function quote(path: string): string
		return "'" .. string.gsub(ordinary(path), "'", "''") .. "'"
	end
	local args = M.setupArgs("python")
	return "python -B -u " .. quote(args[4]) .. " --out " .. quote(args[6])
end

function M.run(request: { [string]: any }, cb: (any?, string?) -> ())
	if tern.runtime.os ~= "windows" then cb(nil, t("This workspace requires Windows and Node.js 22.19 or newer.", "工作区需要 Windows 和 Node.js 22.19 或更高版本。")); return end
	request.dataDir = ordinary(tern.plugin.data)
	local ok = pcall(tern.process.run, { "node", "runtime/cli.mjs" }, {
		stdin = tern.json.encode(request), timeout_ms = 120000,
	}, function(r: ProcessResult)
		if r.timed_out then cb(nil, t("Office timed out. Refresh the overview before retrying a write.", "操作超时。请先刷新工作区再重试写入。")); return end
		local parsed, value = pcall(tern.json.decode, r.stdout)
		if not parsed or type(value) ~= "table" then
			cb(nil, t("The Office runtime did not return a response. Check the plugin installation and Node.js 22.19+ on Tern’s PATH.", "Office 运行时没有返回结果。请检查插件安装，并确认 Tern 的 PATH 中存在 Node.js 22.19+。"))
		elseif r.status == 0 and value.ok == true then cb(value, nil)
		else cb(nil, if type(value.error) == "string" then value.error else t("The Office runtime rejected this operation.", "Office 运行时拒绝了此操作。")) end
	end)
	if not ok then cb(nil, t("Could not start Node.js. Install Node.js 22.19+ on Tern’s PATH and restart Tern.", "无法启动 Node.js。请安装 Node.js 22.19+ 并加入 PATH，然后重启 Tern。")) end
end

return M
