--!strict
local native = require("./lib/native")
local runtime = require("./lib/office-runtime")

local EXT = { doc = true, docx = true, docm = true, dotx = true, dotm = true, xls = true, xlsx = true, xlsm = true, xltx = true, xltm = true }
local OS_OPEN = "$ErrorActionPreference='Stop';$p=New-Object System.Diagnostics.ProcessStartInfo;$p.FileName=[Console]::In.ReadToEnd();$p.UseShellExecute=$true;$p.Verb='open';[void][System.Diagnostics.Process]::Start($p)"

tern.route.open(function(req)
	if not native.supported then return nil end
	local name = string.match(req.path, "([^/\\]+)$") or req.path
	if string.sub(name, 1, 2) == "~$" then return nil end
	local ext = string.match(name, "%.([%w]+)$")
	return if ext and EXT[string.lower(ext)] then { block = "tern-office.doc", args = { req.path } } else nil
end)

tern.route.link(function(link, cx)
	local prefix = runtime.viewerScheme
	if string.sub(link.url, 1, #prefix) ~= prefix then return nil end
	local mode, url = string.match(string.sub(link.url, #prefix + 1), "^(%a+)/(.*)$")
	local owner = link.pane; local pane = owner and cx.session:pane(owner)
	if not owner or tern.runtime.os ~= "windows" or cx.hosts:current().kind ~= "local" or not pane or pane.kind ~= "plugin"
		or pane.block ~= "tern-office.doc" or (mode ~= "tern" and mode ~= "browser") or not runtime.viewerUrl(url) then
		cx:toast("error", "请从本机 Office 预览窗格打开高级编辑器。")
	elseif mode == "tern" then
		cx.browser:call({ op = "open", owner = owner, url = url, show = false }):next(function(res, err, fresh)
			if not fresh then return end
			local browser = res and res.ok and res.ok.block
			if err or not browser then fresh:toast("error", "Tern 未能打开编辑器，请重新点击或使用默认浏览器。"); return end
			if not fresh.session:pane(owner) then fresh.layout:close(browser); return end
			if not fresh.layout:move_to_new_tab(browser, nil, { focus = true }) then
				fresh.layout:close(browser); fresh:toast("error", "未能打开新的编辑标签页，请重试。")
			end
		end)
	else
		local sh = (tern.getenv("SystemRoot") or "C:\\Windows") .. "\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
		local ok = pcall(tern.process.run, { sh, "-NoLogo", "-NoProfile", "-NonInteractive", "-Command", OS_OPEN }, { stdin = url, timeout_ms = 15000 }, function(r, fresh)
			if fresh and (r.status ~= 0 or r.timed_out) then fresh:toast("error", "Windows 未能打开默认浏览器，请检查默认应用设置。") end
		end)
		if not ok then cx:toast("error", "无法调用 Windows 默认浏览器。") end
	end
	return { handled = true }
end)
