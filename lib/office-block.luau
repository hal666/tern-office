--!strict
local runtime = require("./office-runtime")
local view = require("./office-view")
local editor = require("./editor")
local setup = require("./office-setup")
local t = require("./office-text")
local M = {}

type State = view.State
type Item = view.Item
local panes: { [number]: State } = setmetatable({}, { __mode = "v" }) :: any
local imports = { xlsx = true, csv = true, tsv = true, docx = true, pptx = true }

local function form(s: State, op: string, text: string?, target: Item?)
	s.fieldSeq += 1
	s.error, s.notice = nil, nil
	s.form = { op = op, field = editor.field("field" .. s.fieldSeq, text or ""), target = target, kind = if op == "unit" then "sheet" else nil }
end

local function live(s: State, cx: BlockCx): boolean
	if panes[cx.pane] == s then
		for _, pane in tern.pane.list() do if pane.pane == cx.pane then return true end end
	end
	return false
end

local function request(s: State, cx: BlockCx, req: { [string]: any }, label: string, done: (any) -> ())
	s.busy, s.error, s.notice = label, nil, nil
	runtime.run(req, function(result, err)
		if not live(s, cx) then return end
		s.busy = nil
		if not result then s.error = err else done(result) end
		cx:render()
	end)
end

local function byId(items: {Item}, id: string?): Item?
	if id then for _, item in items do if item.id == id then return item end end end
	return nil
end

local function overview(s: State, cx: BlockCx, op: string, file: string, notice: string?, draftId: string?)
	local root = runtime.folder(file)
	local old = s.chosen
	-- Never leave stale rows actionable after a failed refresh.
	s.info, s.chosen = nil, nil
	request(s, cx, { op = op, workspace = root, file = file }, if op == "new" then t("Creating workspace", "正在创建工作区") else t("Reading workspace", "正在读取工作区"), function(r)
		if r.version ~= 3 or type(r.units) ~= "table" or type(r.worktrees) ~= "table" then s.error = t("The runtime returned no v3 workspace overview.", "运行时未返回 v3 工作区概览。"); return end
		s.file, s.root, s.info, s.form, s.notice = file, root, { units = r.units, worktrees = r.worktrees }, nil, notice
		s.chosen = if draftId then byId(r.worktrees, draftId) elseif old then byId(if old.status then r.worktrees else r.units, old.id) else nil
		s.draftPage = math.clamp(s.draftPage, 1, math.max(1, math.ceil(#r.worktrees / view.pageSize)))
		s.unitPage = math.clamp(s.unitPage, 1, math.max(1, math.ceil(#r.units / view.pageSize)))
	end)
end

local function tool(s: State, cx: BlockCx, name: string, args: { [string]: any }, label: string, done: (any) -> ())
	request(s, cx, { op = "tool", workspace = s.root, file = s.file, tool = name, args = args }, label, done)
end

local function submit(s: State, cx: BlockCx)
	local f = s.form
	if not f or s.busy then return end
	local op, text = f.op, f.field.text
	if op == "draft" or op == "unit" then
		if not string.find(text, "%S") then s.error = t("Enter a name.", "请输入名称。"); return end
		if op == "draft" then
			tool(s, cx, "worktree", { action = "create", name = text }, t("Creating draft", "正在创建草稿"), function(r)
				overview(s, cx, "status", s.file :: string, t("Draft created. Add a Unit or import an Office file into it.", "草稿已创建。可以新增单元，或将 Office 文件导入草稿。"), r.result and r.result.worktreeId)
				s.form = nil
			end)
		elseif f.target and f.target.status == "draft" then
			tool(s, cx, "unit", { action = "create", worktreeId = f.target.id, kind = f.kind, name = text }, t("Creating Unit", "正在创建单元"), function()
				s.form = nil
				overview(s, cx, "status", s.file :: string, t("Unit added to the draft, not trunk. Open the draft in Univer Viewer to edit or review.", "单元已添加到草稿，主干未变。请在 Univer Viewer 中打开草稿以编辑或审阅。"))
			end)
		end
		return
	end
	local path, err = runtime.path(text, if op == "new" or op == "status" then nil else s.root)
	if not path then s.error = err; return end
	local ext = runtime.ext(path)
	if op == "import" then
		local target = f.target
		if not target or target.status ~= "draft" then return end
		if not imports[ext] then s.error = t("Import a .docx, .xlsx, .pptx, .csv or .tsv file.", "请选择 .docx、.xlsx、.pptx、.csv 或 .tsv 源文件。"); return end
		if not tern.fs.exists(path) then s.error = t("Import source does not exist: ", "源文件不存在：") .. path; return end
		local basename = runtime.basename(path)
		tool(s, cx, "import", { source = path, name = string.sub(basename, 1, #basename - #ext - 1), worktreeId = target.id }, t("Importing into draft", "正在导入草稿"), function()
			s.form = nil
			overview(s, cx, "status", s.file :: string, string.format(t("Imported %s into draft “%s”. Review it in Univer Viewer; the source was not replaced.", "已将 %s 导入草稿「%s」，源文件未被替换。可在 Univer Viewer 中审阅。"), basename, target.name))
		end)
	elseif op == "export" then
		local target = f.target
		if not target then return end
		local expected = view.exports[target.kind or ""]
		if ext ~= expected then s.error = string.format(t("Choose a new .%s file for this Unit.", "请选择新的 .%s 文件作为导出目标。"), tostring(expected)); return end
		if tern.fs.exists(path) then s.error = t("That export already exists. Choose a new filename.", "导出目标已存在，请使用新的文件名。"); return end
		tool(s, cx, "export", { output = path, unitId = target.id }, t("Exporting trunk Unit", "正在导出主干单元"), function()
			s.form, s.notice = nil, string.format(t("Exported %s to %s", "已将 %s 导出至 %s"), target.name, path)
		end)
	elseif ext ~= "univer" then s.error = t("The workspace filename must end in .univer.", "工作区文件名必须以 .univer 结尾。")
	elseif op == "new" or op == "status" then overview(s, cx, op, path, if op == "new" then t("Empty v3 workspace created.", "已创建空白 v3 工作区。") else nil)
	elseif op == "copy" then
		request(s, cx, { op = "copy", workspace = s.root, file = s.file, output = path }, t("Copying workspace", "正在复制工作区"), function()
			s.form, s.notice = nil, string.format(t("Copied to %s. This pane still shows the original.", "副本已保存至 %s。此窗格仍显示原始文件。"), path)
		end)
	end
end

local function action(s: State, act: string?, value: any, cx: BlockCx, window: string?)
	if act == "workspace-setup" then
		cx:copy(runtime.setupCommand()); cx:toast("success", t("Engine build command copied", "已复制引擎安装命令"), t("Paste into PowerShell to download the pinned packages and build. No command was run.", "可粘贴到 PowerShell 中下载依赖并构建。当前尚未执行任何命令。")); return
	end
	if s.busy then return end
	if s.confirmInstall then
		if act == "workspace-install-cancel" then s.confirmInstall = nil
		elseif act == "workspace-install-confirm" then
			s.confirmInstall, s.error, s.notice, s.engine = nil, nil, nil, nil
			local label = t("Building Univer engine", "正在构建 Univer 引擎")
			cx:status("working", { msg = label })
			setup.start(function(job)
				if not live(s, cx) then return end
				s.build, s.busy = job, if job.running then label else nil
				if not job.running then
					s.error = job.error
					s.notice = if job.ok then t("Engine built. Open a workspace and check its engine or launch Univer Viewer.", "引擎已构建。请打开工作区，检查引擎或启动 Univer Viewer。") else nil
					cx:status(if job.ok then "done" else "error", { msg = s.notice or s.error })
				end
				cx:render()
			end)
		end
		return
	end
	if act == "workspace-install" and (not s.form or s.error) then s.confirmInstall = true; return end
	if s.form then
		if act == "workspace-submit" then submit(s, cx)
		elseif act == "workspace-cancel" then s.form, s.error = nil, nil
		elseif act == "unit-kind" and s.form.op == "unit" and view.kinds[value] then s.form.kind = value end
		return
	end
	local info, file, chosen = s.info, s.file, s.chosen
	if not info or not file then
		if act == "workspace-open" then form(s, "status", s.file) elseif act == "workspace-new" then form(s, "new") end
		return
	end
	if act == "select-unit" or act == "select-draft" then
		local selected = byId(if act == "select-unit" then info.units else info.worktrees, value)
		if selected then s.chosen = if s.chosen == selected then nil else selected end
	elseif act == "unit-prev" or act == "unit-next" then s.unitPage = math.clamp(s.unitPage + (if act == "unit-prev" then -1 else 1), 1, math.max(1, math.ceil(#info.units / view.pageSize)))
	elseif act == "draft-prev" or act == "draft-next" then s.draftPage = math.clamp(s.draftPage + (if act == "draft-prev" then -1 else 1), 1, math.max(1, math.ceil(#info.worktrees / view.pageSize)))
	elseif act == "workspace-refresh" then overview(s, cx, "status", file)
	elseif act == "workspace-copy" then form(s, "copy", string.sub(file, 1, -8) .. "-copy.univer")
	elseif act == "workspace-draft" then form(s, "draft")
	elseif act == "workspace-import" and chosen and chosen.status == "draft" then form(s, "import", nil, chosen)
	elseif act == "workspace-unit" and chosen and chosen.status == "draft" then form(s, "unit", nil, chosen)
	elseif act == "workspace-export" and chosen and view.exports[chosen.kind or ""] then form(s, "export", string.sub(file, 1, -8) .. "-export." .. view.exports[chosen.kind :: string], chosen)
	elseif chosen and ((act == "workspace-ready" and chosen.status == "draft") or (act == "workspace-reopen" and chosen.status == "ready")) then
		local transition = if act == "workspace-ready" then "ready" else "reopen"
		tool(s, cx, "worktree", { action = transition, worktreeId = chosen.id }, t("Updating draft state", "正在更新草稿状态"), function()
			overview(s, cx, "status", file, if transition == "ready" then t("Ready for review. Open the draft in Univer Viewer to compare and decide.", "已标记为待审阅。请在 Univer Viewer 中比较修改并决定是否合并。") else t("Draft reopened.", "已重新打开草稿，可继续编辑。"))
		end)
	elseif act == "workspace-engine" then
		s.engine = nil
		request(s, cx, { op = "engine-status", workspace = s.root, file = file }, t("Checking Viewer engine", "正在检查 Viewer 引擎"), function(r)
			s.engine = if r.available then t("Viewer engine is available.", "Viewer 引擎可用。") else t("Viewer engine unavailable: ", "Viewer 引擎不可用：") .. (r.reason or t("check your installation", "请检查安装"))
		end)
	elseif act == "workspace-viewer" then
		request(s, cx, { op = "open", workspace = s.root, file = file, worktreeId = if chosen and chosen.status then chosen.id else nil,
			unitId = if chosen and chosen.kind then chosen.id else nil }, t("Starting Univer Viewer", "正在启动 Univer Viewer"), function(r)
			if not runtime.viewerUrl(r.url) then s.error = t("The runtime returned an invalid local Viewer launch address.", "运行时未返回有效的本机 Viewer 启动地址。"); return end
			cx:open(runtime.viewerScheme .. r.url, if window ~= nil then { window = window } else nil)
		end)
	end
end

function M.install()
	local block: BlockDef<State> = {
		font = "sans", features = { "edit", "undo" },
		init = function(cx, args, saved)
			local s: State = { fieldSeq = 0, unitPage = 1, draftPage = 1 }
			panes[cx.pane] = s
			-- Restore is an inspection, never a replay of new/copy/import/export or open.
			local input = (saved and saved.file) or args[1]
			if input == "--new" then form(s, "new")
			elseif input == "--open" then form(s, "status")
			elseif input then form(s, "status", input); submit(s, cx) end
			return s
		end,
		title = function(s) return if s.file then runtime.basename(s.file) else t("Univer workspace", "Univer 工作区") end,
		view = view.render,
		save = function(s) return { file = s.file } end,
		key = function(s, k, cx)
			if s.busy then return false end
			if s.confirmInstall then
				if k.name ~= "escape" then return false end
				s.confirmInstall = nil; return true
			end
			if s.form then
				if k.name == "escape" then action(s, "workspace-cancel", nil, cx)
				elseif k.name == "enter" then submit(s, cx)
				else return editor.type_key(s.form.field, k, cx) end
			elseif not k.meta and not k.ctrl and not k.alt and k.name == "r" and s.info then action(s, "workspace-refresh", nil, cx)
			else return false end
			return true
		end,
		event = function(s, ev, cx)
			if ev.ev == "action" then action(s, ev.act, ev.value, cx, ev.window)
			elseif s.form and not s.busy and not s.confirmInstall and ev.id == editor.field_id(s.form.field) then
				if ev.ev == "focus" then cx:frame({ { "focus", ev.id } })
				elseif ev.ev == "undo" then editor.field_history(s.form.field, false)
				elseif ev.ev == "edit" then editor.native(s.form.field, ev, cx) end
			end
		end,
	}
	tern.block.define("workspace", block)
end

return M
