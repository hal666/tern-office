--!strict
local M = { viewerScheme = "tern-tern-office:viewer/" }
local function ordinary(p: string): string p = string.gsub(p, "/", "\\"); return if string.sub(p, 1, 4) == "\\\\?\\" and string.match(string.sub(p, 5), "^%a:\\") then string.sub(p, 5) else p end
function M.folder(file: string): string local dir = string.match(file, "^(.*)\\[^\\]+$") :: string; return if #dir == 2 then dir .. "\\" else dir end
function M.ext(path: string): string return string.lower(string.match(path, "%.([%w]+)$") or "") end
function M.path(input: any): string?
	if type(input) ~= "string" then return nil end
	local p = ordinary(input); if not string.match(p, "^%a:\\") then return nil end
	local rest = string.sub(p, 4)
	if rest == "" or string.sub(p, -1) == "\\" or string.find(rest, "[<>:\"|?*%c]") or string.find(rest, "\\\\", 1, true) or string.sub(rest, 1, 1) == "\\" then return nil end
	for part in string.gmatch(rest, "[^\\]+") do if string.find(part, "[%. ]$") then return nil end end
	return p
end
function M.viewerUrl(url: any): boolean
	if type(url) ~= "string" then return false end
	local h, port, tok = string.match(url, "^http://([0-9a-f]+)%.localhost:(%d+)/launch/([%w_%-]+)$"); local n = tonumber(port)
	return h ~= nil and #h == 32 and #tok == 43 and n ~= nil and n >= 1 and n <= 65535
end
function M.setupArgs(python: string): { string } return { python, "-B", "-u", ordinary(tern.plugin.dir .. "\\scripts\\univer\\editor_setup.py"), "--out", ordinary(tern.plugin.data .. "\\engine") } end
function M.run(req: any, cb: (any?, string?, string?) -> ())
	if tern.runtime.os ~= "windows" then cb(nil, "高级编辑器仅支持 Windows。", nil); return end
	req.dataDir = ordinary(tern.plugin.data)
	local ok = pcall(tern.process.run, { "node", "runtime/cli.mjs" }, { stdin = tern.json.encode(req), timeout_ms = 120000 }, function(r: ProcessResult)
		if r.timed_out then cb(nil, "打开文档超时，原文件未被修改。", nil); return end
		local parsed, v = pcall(tern.json.decode, r.stdout)
		if not parsed or type(v) ~= "table" then cb(nil, "启动编辑器失败。请确认 Tern 可以找到 Node.js 22.19 或更高版本。", nil)
		elseif r.status == 0 and v.ok == true then cb(v, nil, nil)
		else cb(nil, if type(v.error) == "string" then v.error else "无法打开文档。", v.code) end
	end)
	if not ok then cb(nil, "无法启动 Node.js。请安装 Node.js 22.19+ 并加入 PATH 后重启 Tern；原生预览仍可使用。", nil) end
end
return M
