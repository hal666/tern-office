--!strict
local runtime = require("./office-runtime")
local M, setupActive = {}, false
local needsInstall = { EDITOR_UPDATE_REQUIRED = true, EDITOR_NOT_INSTALLED = true, ENGINE_NOT_INSTALLED = true, ENGINE_MISMATCH = true, ENGINE_INCOMPLETE = true }
local ID = "import os,sys; print(os.path.abspath(sys.executable)); sys.exit(0 if hasattr(__import__('tarfile'), 'data_filter') else 1)"
local PROBES = { { "python", "-I", "-c", ID }, { "py", "-3", "-I", "-c", ID }, { "uv", "python", "find", "--no-python-downloads", "--system", ">=3.12" } }
local function msg(en: string, zh: string): string return if tern.i18n and string.sub(tern.i18n.locale(), 1, 2) ~= "zh" then en else zh end
local function busy(s: any): boolean return s.loading == true or s.saving == true or s.draft ~= nil or s.destination ~= nil or s.journal.count > 0 end

local function startSetup(changed: (any) -> ())
	local job: any = { running = true, log = {} }
	if setupActive then job.running, job.error = false, msg("An engine build is already running in another pane.", "另一个窗格正在构建引擎。"); changed(job); return end
	setupActive = true; changed(job); local timer: TimerHandle? = nil
	local function finish(ok: boolean, err: string?) if timer then timer:cancel(); timer = nil end; job.running, job.ok, job.error, setupActive = false, ok, err, false; changed(job) end
	local function line(text: string)
		if #text == 0 then return end
		if #text > 1024 then text = string.sub(text, 1, (utf8.offset(text, 0, 1025) or 1025) - 1) .. "…" end
		if #job.log >= 18 then table.remove(job.log, 1) end; table.insert(job.log, text)
		if not timer then timer = tern.timer(350, function() timer = nil; changed(job) end) end
	end
	local function probe(i: number)
		local argv = PROBES[i]
		if not argv then finish(false, msg("No suitable Python found. Install Python 3.12+ on PATH (or use py/uv with an installed interpreter), then try again.", "未找到可用的 Python。请安装 Python 3.12+ 并加入 PATH，或让 py / uv 指向已安装的解释器，然后重试。")); return end
		local ok = pcall(tern.process.run, argv, { timeout_ms = 8000 }, function(r)
			local p = if not r.timed_out and r.status == 0 then runtime.path(string.match(r.stdout, "^%s*(.-)%s*$")) else nil
			if p and runtime.ext(p) == "exe" then
				local sp = pcall(tern.process.spawn, runtime.setupArgs(p), { env = { PYTHONUTF8 = "1" }, split = "lines", stdout = line, stderr = line, exit = function(res) finish(res.status == 0, if res.status == 0 then nil else msg("Build failed, exit code ", "构建失败，退出码 ") .. tostring(res.status)) end })
				if not sp then finish(false, msg("Cannot start the Python installer. Put Python 3.12+ on PATH, restart Tern and try again.", "无法启动 Python 安装程序。请将 Python 3.12+ 加入 PATH，重启 Tern 后重试。")) end
			else probe(i + 1) end
		end)
		if not ok then probe(i + 1) end
	end
	probe(1)
end

function M.action(s: any, act: string?, cx: BlockCx, window: string?, live: (any, number) -> boolean): boolean
	if act ~= "advanced-tern" and act ~= "advanced-browser" and act ~= "advanced-install" and act ~= "advanced-cancel" then return false end
	if s.launching then return true end
	if act == "advanced-cancel" then s.installFor, s.launchMessage = nil, nil; return true end
	local target, ext = if act == "advanced-install" then s.installFor elseif act == "advanced-tern" then "tern" else "browser", runtime.ext(s.path)
	if not target or (ext ~= "doc" and ext ~= "docx" and ext ~= "xls" and ext ~= "xlsx") then return true end
	local source = runtime.path(s.path)
	if not source then cx:toast("error", "请先将文件保存到本机磁盘，再打开高级编辑器。"); return true end
	if busy(s) then cx:toast("info", "请先保存原生窗格里的修改，再打开高级编辑器。"); return true end
	local selected, canceled = s.path, false
	local function current(): boolean
		if canceled or not live(s, cx.pane) then return false end
		if s.path == selected and not busy(s) then return true end
		canceled, s.launching, s.installFor, s.launchMessage = true, nil, nil, "当前文件或修改状态已变化。请先保存修改，再打开编辑器。"
		cx:render(); return false
	end
	local function open()
		s.launching, s.installFor, s.launchMessage = true, nil, "正在打开文档…"
		runtime.run({ op = "direct-open", file = source, workspace = runtime.folder(source) }, function(res, err, code)
			if not current() then return end; s.launching, s.launchMessage = nil, nil
			if res and runtime.viewerUrl(res.url) then cx:open(runtime.viewerScheme .. target .. "/" .. res.url, if window then { window = window } else nil)
			elseif code and needsInstall[code] then s.installFor = target; s.launchMessage = if code == "EDITOR_UPDATE_REQUIRED" then err else "高级编辑器尚未安装或需要更新。首次安装会联网下载组件，原生预览不受影响。"
			else s.launchMessage = err or "编辑器未返回有效的本地地址。"; cx:toast("error", "无法打开高级编辑器", s.launchMessage) end
			cx:render()
		end)
	end
	if act ~= "advanced-install" then open(); return true end
	s.launching = true
	startSetup(function(job)
		if not current() then return end
		if job.running then s.launchMessage = "正在安装高级编辑器… " .. (job.log[#job.log] or "")
		elseif job.ok then open()
		else s.launching, s.launchMessage = nil, (job.error or "安装失败") .. (if #job.log > 0 then " · " .. job.log[#job.log] else "") end
		cx:render()
	end)
	return true
end
return M
