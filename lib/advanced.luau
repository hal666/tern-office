--!strict
local runtime = require("./office-runtime")
local setup = require("./office-setup")
local view = require("./view")
local M = {}
local needsInstall = { EDITOR_UPDATE_REQUIRED = true, EDITOR_NOT_INSTALLED = true, ENGINE_NOT_INSTALLED = true, ENGINE_MISMATCH = true, ENGINE_INCOMPLETE = true }

local function busy(s: view.State): boolean
	return s.loading == true or s.saving == true or s.draft ~= nil or s.destination ~= nil or s.journal.count > 0
end

function M.action(s: view.State, act: string?, cx: BlockCx, window: string?, live: (view.State, number) -> boolean): boolean
	if act ~= "advanced-tern" and act ~= "advanced-browser" and act ~= "advanced-install" and act ~= "advanced-cancel" then return false end
	if s.launching then return true end
	if act == "advanced-cancel" then s.installFor, s.launchMessage = nil, nil; return true end
	local target = if act == "advanced-install" then s.installFor elseif act == "advanced-tern" then "tern" else "browser"
	local source = runtime.path(s.path)
	if not target or not view.canOpenEditor(s) then return true end
	if not source then cx:toast("error", "请先将文件保存到本机磁盘，再打开高级编辑器。"); return true end
	if busy(s) then
		cx:toast("info", "请先保存原生窗格里的修改，再打开高级编辑器。")
		return true
	end
	local selected = s.path
	local canceled = false
	local function current(): boolean
		if canceled or not live(s, cx.pane) then return false end
		if s.path == selected and not busy(s) then return true end
		canceled = true
		s.launching, s.installFor = nil, nil
		s.launchMessage = "当前文件或修改状态已变化。请先保存修改，再打开编辑器。"
		cx:render()
		return false
	end
	local function open()
		s.launching, s.installFor, s.launchMessage = true, nil, "正在打开文档…"
		runtime.run({ op = "direct-open", file = source, workspace = runtime.folder(source) }, function(result, err, code)
			if not current() then return end
			s.launching, s.launchMessage = nil, nil
			if result and runtime.viewerUrl(result.url) then
				cx:open(runtime.viewerScheme .. target .. "/" .. result.url, if window then { window = window } else nil)
			elseif code and needsInstall[code] then
				s.installFor = target
				s.launchMessage = if code == "EDITOR_UPDATE_REQUIRED" then err else "高级编辑器尚未安装或需要更新。首次安装会联网下载组件，原生预览不受影响。"
			else
				s.launchMessage = err or "编辑器未返回有效的本地地址。"
				cx:toast("error", "无法打开高级编辑器", s.launchMessage)
			end
			cx:render()
		end)
	end
	if act ~= "advanced-install" then open(); return true end
	s.launching = true
	setup.start(function(job)
		if not current() then return end
		if job.running then
			s.launchMessage = "正在安装高级编辑器… " .. (job.log[#job.log] or "")
		elseif job.ok then
			open()
		else
			s.launching = nil
			s.launchMessage = (job.error or "安装失败") .. (if #job.log > 0 then " · " .. job.log[#job.log] else "")
		end
		cx:render()
	end)
	return true
end
return M
