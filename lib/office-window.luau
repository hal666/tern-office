--!strict
local runtime = require("./office-runtime")
local M = {}

-- The operating system, not Tern's web-link preference, selects the default browser.
-- Only a vetted one-time loopback URL travels on stdin; no document path or URL is shell code.
local osOpen = "$ErrorActionPreference='Stop';$p=New-Object System.Diagnostics.ProcessStartInfo;$p.FileName=[Console]::In.ReadToEnd();$p.UseShellExecute=$true;$p.Verb='open';[void][System.Diagnostics.Process]::Start($p)"

function M.install()
	tern.route.link(function(link, cx)
		local prefix = runtime.viewerScheme
		if string.sub(link.url, 1, #prefix) ~= prefix then return nil end
		local mode, url = string.match(string.sub(link.url, #prefix + 1), "^(%a+)/(.*)$")
		local pane = if link.pane then cx.session:pane(link.pane) else nil
		if tern.runtime.os ~= "windows" or cx.hosts:current().kind ~= "local" or not pane or pane.kind ~= "plugin" or pane.block ~= "tern-office.doc"
			or (mode ~= "tern" and mode ~= "browser") or not runtime.viewerUrl(url) then
			cx:toast("error", "请从本机 Office 预览窗格打开高级编辑器。")
		elseif mode == "tern" then
			cx.browser:call({ op = "open", owner = link.pane, url = url, how = "beside" }):next(function(result, err, fresh)
				if fresh and (err or not result or not result.ok) then fresh:toast("error", "Tern 未能打开编辑器，请重新点击或使用默认浏览器。") end
			end)
		else
			local shell = (tern.getenv("SystemRoot") or "C:\\Windows") .. "\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
			local ok = pcall(tern.process.run, {shell, "-NoLogo", "-NoProfile", "-NonInteractive", "-Command", osOpen}, { stdin = url, timeout_ms = 15000 }, function(r, fresh)
				if fresh and (r.status ~= 0 or r.timed_out) then fresh:toast("error", "Windows 未能打开默认浏览器，请检查默认应用设置。") end
			end)
			if not ok then cx:toast("error", "无法调用 Windows 默认浏览器。") end
		end
		return { handled = true }
	end)
end

return M
