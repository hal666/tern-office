--!strict
local editor = require("./editor")
local runtime = require("./office-runtime")
local setup = require("./office-setup")
local t = require("./office-text")
local ui = tern.ui
local M = {}

export type Item = { id: string, name: string, kind: string?, status: string?, revision: number? }
export type Form = { op: string, field: editor.Field, target: Item?, kind: string? }
export type State = {
	file: string?, root: string?, info: { units: { Item }, worktrees: { Item } }?,
	chosen: Item?, form: Form?, busy: string?, error: string?, notice: string?,
	engine: string?, fieldSeq: number, focus: string?, unitPage: number, draftPage: number,
	confirmInstall: boolean?, build: setup.Job?,
}

M.kinds = { sheet = "Sheet", doc = "Doc", slide = "Slide", base = "Base", board = "Board" }
M.exports = { sheet = "xlsx", doc = "docx", slide = "pptx", base = "xlsx" }
M.pageSize = 12
M.forms = {
	status = { t("Open workspace", "打开工作区"), t("Absolute path to an existing .univer file", "现有 .univer 文件的绝对路径"), t("Open", "打开") },
	new = { t("New workspace", "新建工作区"), t("Absolute path for a new .univer file", "新 .univer 文件的绝对路径"), t("Create file", "创建文件") },
	copy = { t("Copy workspace", "复制工作区"), t("New .univer path in this workspace folder", "当前目录中的新 .univer 文件路径"), t("Write copy", "保存副本") },
	draft = { t("Create draft", "新建草稿"), t("Draft name", "草稿名称"), t("Create draft", "创建草稿") },
	unit = { t("Create Unit in draft", "在草稿中新建单元"), t("Unit name", "单元名称"), t("Create Unit", "创建单元") },
	import = { t("Import Office file into draft", "导入 Office 文件到草稿"), t("Source .docx, .xlsx, .pptx, .csv or .tsv in this workspace folder", "当前工作区目录中的 .docx、.xlsx、.pptx、.csv 或 .tsv 源文件"), t("Import as new Unit", "导入为新单元") },
	export = { t("Export trunk Unit", "导出主干单元"), t("New Office file in this workspace folder", "当前目录中的新 Office 文件路径"), t("Write export", "导出文件") },
}

local function button(label: string, act: string, variant: string?, disabled: boolean?, selected: boolean?): Node
	return ui.node("button", { key = string.match(act, "^[^=]+"), text = label, variant = variant, disabled = disabled,
		on = selected, actions = { click = act } })
end

local function muted(text: string): Node
	return ui.text({ ui.span(text, "muted") })
end

local function listing(s: State, main: {Node}, items: {Item}, drafts: boolean)
	local prefix = if drafts then "draft" else "unit"
	local page = if drafts then s.draftPage else s.unitPage
	local last = math.max(1, math.ceil(#items / M.pageSize))
	table.insert(main, ui.text({ ui.span((if drafts then t("Drafts", "草稿") else t("Trunk Units", "主干单元")) .. "  ·  " .. #items, "strong") }))
	if #items == 0 then
		table.insert(main, muted(if drafts then t("No drafts. Create one to add or import Units without changing trunk.", "暂无草稿。创建草稿后即可新增或导入单元，不会修改主干。") else t("No Units on trunk yet. Merged draft Units appear here.", "主干尚无单元。草稿合并后，单元会出现在这里。")))
	else
		for i = (page - 1) * M.pageSize + 1, math.min(page * M.pageSize, #items) do
			local item = items[i]
			local meta = if drafts then (item.status or "") else (M.kinds[item.kind or ""] or item.kind or "Unit")
			if item.revision ~= nil then meta ..= "  ·  rev " .. tostring(item.revision) end
			table.insert(main, ui.node("row", { key = prefix .. i, gap = "sm" }, {
				button(if item.name ~= "" then item.name else item.id, "select-" .. prefix .. "=" .. item.id, "quiet", s.busy ~= nil or s.form ~= nil, s.chosen == item),
				ui.text({ ui.span(meta, "muted"), ui.span("  " .. item.id, "mono muted") }),
			}))
		end
		if last > 1 then
			table.insert(main, ui.row({ button(t("Previous", "上一页"), prefix .. "-prev", "quiet", page == 1), muted(page .. " / " .. last), button(t("Next", "下一页"), prefix .. "-next", "quiet", page == last) }))
		end
	end
end

function M.render(s: State, cx: BlockCx): BlockView
	local main = { ui.text({ ui.span(if s.file then runtime.basename(s.file) else t("Univer workspace", "Univer 工作区"), "strong") }) }
	local dock = {}
	if s.file then table.insert(main, ui.text({ ui.span(s.file, "path muted") })) end
	if s.info then
		listing(s, main, s.info.units, false)
		listing(s, main, s.info.worktrees, true)
	elseif not s.file then
		table.insert(main, muted(t("Open a .univer file to inspect its Units and drafts, or create an empty v3 workspace. Native Word and Excel quick previews are separate.", "打开 .univer 文件即可查看单元与草稿，也可新建空白 v3 工作区。Word 和 Excel 的原生快速预览不使用 Univer 引擎。")))
	end
	if s.busy then table.insert(main, ui.text(s.busy .. "…")) end
	if s.error then table.insert(main, ui.text({ ui.span(s.error, "error") })) end
	if s.notice then table.insert(main, ui.text({ ui.span(s.notice, "ok") })) end
	if s.engine then table.insert(main, ui.text(s.engine)) end
	if s.build and #s.build.log > 0 then
		table.insert(main, ui.text({ ui.span(t("Build log · latest lines", "构建日志 · 最近输出"), "strong") }))
		for _, line in s.build.log do table.insert(main, ui.text({ ui.span(line, "mono muted") })) end
	end
	local f = s.form
	if s.confirmInstall then
		table.insert(dock, ui.text({ ui.span(t("Build the optional Univer engine?", "是否构建可选的 Univer 引擎？"), "strong") }))
		table.insert(dock, muted(t("Requires Python 3.12+ and Node.js 22.19+. Downloads the pinned sources, pnpm and npm packages from GitHub and npm, then builds in your plugin data directory. No administrator rights or license keys are required to build.", "需要 Python 3.12+ 和 Node.js 22.19+。确认后将从 GitHub 和 npm 下载锁定版本的源码、pnpm 与依赖包，并在插件数据目录构建。构建无需管理员权限或许可证密钥。")))
		table.insert(dock, ui.text({ ui.span(runtime.setupArgs("python")[6], "path") }))
		table.insert(dock, ui.row({ button(t("Download and build", "同意下载并构建"), "workspace-install-confirm", "primary"), button(t("Cancel", "取消"), "workspace-install-cancel", "quiet") }))
	elseif f then
		local spec = M.forms[f.op]
		local label = spec[1] .. (if f.target then "  ·  " .. f.target.name else "")
		table.insert(dock, ui.text({ ui.span(label, "strong") }))
		if f.op == "unit" then
			local kinds = {}
			for _, kind in { "sheet", "doc", "slide", "base", "board" } do
				table.insert(kinds, ui.node("button", { key = kind, text = M.kinds[kind], on = kind == f.kind, disabled = s.busy ~= nil, size = "sm", actions = { click = "unit-kind=" .. kind } }))
			end
			table.insert(dock, ui.row(kinds))
		end
		table.insert(dock, ui.node("col", { key = "edit" }, { ui.node("input", { key = f.field.key, text = f.field.text, cursor = f.field.cursor, anchor = f.field.anchor,
			placeholder = spec[2], aria = spec[2], readonly = s.busy ~= nil }) }))
		table.insert(dock, ui.row({ button(spec[3], "workspace-submit", "primary", s.busy ~= nil), button(t("Cancel", "取消"), "workspace-cancel", "quiet", s.busy ~= nil) }))
	elseif s.info then
		local busy = s.busy ~= nil
		local selected = s.chosen
		if selected then table.insert(dock, ui.text({ ui.span(t("Selected: ", "已选择："), "muted"), ui.span(selected.name, "strong") })) end
		local controls = { button(if selected and selected.status then t("Review in Univer Viewer", "在 Univer Viewer 中审阅") else t("Open Univer Viewer", "打开 Univer Viewer"), "workspace-viewer", "primary", busy) }
		if selected and selected.status == "draft" then
			table.insert(controls, button(t("Add Unit…", "添加单元…"), "workspace-unit", nil, busy))
			table.insert(controls, button(t("Import file…", "导入文件…"), "workspace-import", nil, busy))
			table.insert(controls, button(t("Mark ready", "标记为待审阅"), "workspace-ready", nil, busy))
		elseif selected and selected.status == "ready" then table.insert(controls, button(t("Reopen draft", "继续编辑草稿"), "workspace-reopen", nil, busy))
		elseif selected and M.exports[selected.kind or ""] then table.insert(controls, button(t("Export .", "导出 .") .. M.exports[selected.kind :: string] .. "…", "workspace-export", nil, busy)) end
		table.insert(dock, ui.row(controls))
		table.insert(dock, ui.row({ button(t("New draft…", "新建草稿…"), "workspace-draft", nil, busy), button(t("Refresh", "刷新"), "workspace-refresh", "quiet", busy), button(t("Copy file…", "另存副本…"), "workspace-copy", "quiet", busy), button(t("Check engine", "检查引擎"), "workspace-engine", "quiet", busy) }))
	elseif not s.busy then
		table.insert(dock, ui.row({ button(t("Open .univer…", "打开 .univer…"), "workspace-open", "primary"), button(t("New .univer…", "新建 .univer…"), "workspace-new") }))
	end
	if not s.confirmInstall and not s.busy and (not s.form or s.error) then
		table.insert(dock, ui.row({ button(t("Set up engine…", "安装引擎…"), "workspace-install", "quiet"), button(t("Copy setup command", "复制安装命令"), "workspace-setup", "quiet") }))
	end
	local focus = if f and not s.busy and not s.confirmInstall then editor.field_id(f.field) else nil
	if focus ~= s.focus then s.focus = focus; cx:frame({ { "focus", focus or tern.json.null } }) end
	return { main = ui.col(main), dock = ui.col(dock) }
end

return M
