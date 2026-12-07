--!strict
local M = { supported = tern.runtime.os == "windows" and string.upper(tern.getenv("PROCESSOR_ARCHITECTURE") or "") == "AMD64" }
local function tail(text: string): string
	local out = {}; for line in string.gmatch(text, "[^\r\n]+") do if string.match(line, "%S") then table.insert(out, line); if #out > 4 then table.remove(out, 1) end end end
	return table.concat(out, "\n")
end
function M.run(argv: { string }, payload: any?, cb: (any?, string?) -> ()): string?
	if not M.supported then return "Office 预览仅支持 Windows x64 版 Tern。" end
	local bin = tern.plugin.dir .. "\\bin\\windows\\office-preview.exe"
	if not tern.fs.exists(bin) then return "缺少插件自带的渲染器 bin/windows/office-preview.exe。请运行 tern plugin install github.com/hal666/tern-office --force 重新安装。" end
	table.insert(argv, 1, bin)
	local ok, err = pcall(tern.process.run, argv, { timeout_ms = 300000, stdin = if payload ~= nil then tern.json.encode(payload) else nil }, function(r: ProcessResult)
		if r.timed_out then cb(nil, "操作超时（超过 5 分钟）"); return end
		local parsed, out = pcall(tern.json.decode, r.stdout)
		if parsed and type(out) == "table" then
			if r.status == 0 and out.ok == true then cb(out, nil) else cb(nil, if type(out.error) == "string" then out.error else "渲染器操作失败") end; return
		end
		local msg = tail(r.stderr); cb(nil, if msg ~= "" then msg else "渲染器异常退出（" .. tostring(r.status) .. "）")
	end)
	return if ok then nil else "无法启动渲染器：" .. tostring(err)
end
function M.render(path: string, cb: (any?, string?) -> ()): string?
	return M.run({ "render", path, "--cache", tern.plugin.data .. "\\cache" }, nil, function(r, e)
		if r and type(r.dir) == "string" and type(r.meta) == "table" then cb({ dir = r.dir, meta = r.meta }, nil) else cb(nil, e or "渲染器未返回有效预览") end
	end)
end
function M.read_part(dir: string, file: string): (any, { any }, number)
	local bytes = tern.fs.read(dir .. "\\" .. file .. ".json"); local v = tern.json.decode(bytes); return v.node, v.images or {}, #bytes
end
return M
