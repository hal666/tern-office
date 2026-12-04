--!strict
-- The block's view: the rendered part in `main`, sheet tabs / pager / zoom in `dock`, and the
-- waiting and error screens.

local editor = require("./editor")
local grid = require("./grid")
local model = require("./model")
local word = require("./word")

local M = {}

export type State = {
	path: string,
	name: string,
	phase: "render" | "ready" | "error",
	error: string?,
	dir: string?,
	meta: model.Meta?,
	sheet: number,
	part: number,
	zoom: number,
	outline: boolean,
	node: { [string]: any }?,
	node_class: string,
	node_key: string,
	blobs: { [string]: string },
	gen: number,
	grid: grid.Index?, -- sheet parts: the cells by row / column, for selection
	sel: grid.Sel?,
	word: word.Index?,
	paragraph: word.Paragraph?,
	cross: boolean, -- crosshair over the active cell's row and column
	journal: editor.Journal,
	overlays: editor.Overlays,
	draft: editor.Draft?,
	destination: editor.Field?,
	field_seq: number,
	focus_id: string?,
	saving: boolean,
	loading: boolean,
	launching: boolean?,
	installFor: string?,
	launchMessage: string?,
	review: editor.Review?,
}

local ui = tern.ui

local function btn(text: string, act: string, title: string, disabled: boolean?): Node
	return ui.el("button", {
		key = string.match(act, "^[a-z][a-z%-]*$"),
		class = if disabled then "op-btn off" else "op-btn",
		text = text,
		title = title,
		actions = if disabled then nil else { click = act },
	})
end

local function muted(text: string): Node
	return ui.text({ ui.span(text, "muted") })
end

local function waiting(label: string, detail: string): { [string]: Node }
	return {
		main = ui.col({
			ui.el("div", { class = "op-wait" }, {
				ui.node("spinner", { style = "dots", label = { ui.span(label) } }),
				muted(detail),
			}),
		}),
	}
end

local function failed(state: State): { [string]: Node }
	local lines = {}
	for line in string.gmatch(state.error or "未知错误", "[^\n]+") do
		table.insert(lines, ui.text({ ui.span(line) }))
	end
	local card = ui.card({ ui.span("无法预览 " .. state.name, "error") }, {
		ui.lines(lines),
		muted("r 重试"),
	})
	card.p = card.p or {}
	;(card.p :: any).tone = "error"
	return { main = ui.col({ ui.el("div", { class = "op-wait" }, { card }) }) }
end

local function outline_panel(meta: model.Meta, part: number): Node
	local items = {}
	for i, h in meta.outline or {} do
		local level = math.clamp(h.level or 1, 1, 6)
		local current = (h.part + 1) == part
		table.insert(
			items,
			ui.el("div", {
				key = "o" .. i,
				class = "op-oi op-l" .. level .. (if current then " on" else ""),
				text = h.text,
				title = h.text,
				actions = { click = "goto=" .. tostring(h.part + 1) },
			})
		)
	end
	if #items == 0 then
		table.insert(items, ui.el("div", { class = "op-oi op-l1", text = "（没有标题）" }))
	end
	return ui.el("div", { class = "op-ol", key = "outline" }, items)
end

local function document(state: State): Node
	local node = state.node :: { [string]: any }
	local p = node.p or {}
	node.p = p
	p.class = state.node_class .. (if state.zoom ~= 100 then " z" .. tostring(state.zoom) else "")
	p.key = state.node_key
	return node :: any
end

function M.field(state: State): editor.Field?
	return state.destination or (state.draft and state.draft.field)
end

function M.revision(state: State): string?
	local meta = state.meta
	if not meta or (meta.kind ~= "xlsx" and meta.kind ~= "docx") or meta.readonlyReason then return nil end
	local ext = string.lower(string.match(state.path, "%.([%w]+)$") or "")
	return if ext == meta.kind or (ext == "doc" and meta.kind == "docx") or (ext == "xls" and meta.kind == "xlsx") then meta.revision else nil
end

function M.conflict(state: State): boolean
	return state.journal.count > 0 and state.journal.revision ~= M.revision(state)
end

function M.canOpenEditor(state: State): boolean
	local ext = string.lower(string.match(state.path, "%.([%w]+)$") or "")
	return ext == "doc" or ext == "docx" or ext == "xls" or ext == "xlsx"
end

local function advanced_bar(state: State): Node
	local items: { Node } = {}
	if state.installFor and not state.launching then
		table.insert(items, btn("安装并打开", "advanced-install", "首次安装需联网，之后从本机启动"))
		table.insert(items, btn("取消", "advanced-cancel", "继续使用原生预览"))
	else
		local busy = state.launching or state.saving or state.loading or state.draft ~= nil or state.destination ~= nil or state.journal.count > 0
		local tip = if state.journal.count > 0 or state.draft then "请先保存当前修改" else "直接打开当前文件，不创建工作区"
		table.insert(items, btn("在 Tern 中编辑", "advanced-tern", "本机高级编辑器 · " .. tip, busy))
		table.insert(items, btn("在默认浏览器中编辑", "advanced-browser", "使用 Windows 默认浏览器 · " .. tip, busy))
	end
	if state.launchMessage then table.insert(items, muted(state.launchMessage)) end
	return ui.el("div", { key = "advanced", class = "op-edit-tools op-advanced" }, items)
end

local function edit_bar(state: State): Node
	local items: { Node } = {}
	local j, draft, dest = state.journal, state.draft, state.destination
	local is_word = state.meta ~= nil and state.meta.kind == "docx"
	local ext = if is_word then ".docx" else ".xlsx"
	if M.conflict(state) then
		table.insert(items, ui.el("span", { class = "op-edit-status", text = "原文件版本已变更；保留了 " .. j.count .. " 项未保存修改，未套用。" }))
		table.insert(items, btn("复制更改", "recover", "复制原版本的修改位置和输入值"))
		table.insert(items, btn("修改 " .. j.count .. " 项 / 审阅", "review", "审阅原版本的未保存修改"))
	elseif dest or draft then
		local f = M.field(state)
		local label = if dest then "另存为" else editor.address((draft :: editor.Draft).target)
		table.insert(items, ui.el("span", { class = "op-edit-label", text = label }))
		if f then
			table.insert(items, ui.node(if f.multiline then "editor" else "input", {
				key = f.key, text = f.text, cursor = f.cursor, anchor = f.anchor, grow = 1,
				variant = "field", aria = if dest then "新 " .. ext .. " 文件的完整路径" else label .. " 的原始输入",
				maxLines = if f.multiline then 6 else nil,
				placeholder = if dest then "输入未使用的 " .. ext .. " 路径" elseif f.multiline then "输入段落文字" else "输入值",
			}))
			if f.multiline then table.insert(items, muted("Enter 确定 · Shift+Enter 段内换行")) end
			table.insert(items, btn(if dest then "写入新文件" else "确定", "apply", if dest then "另存为，不覆盖已有文件" else "确认输入（Enter）", state.saving))
		else
			table.insert(items, ui.el("span", { class = "op-edit-status", text = "正在读取原始值…" }))
		end
		table.insert(items, btn("取消", "cancel", "取消输入（Esc）", state.saving))
	else
		local rev = M.revision(state)
		if not rev then
			local meta = state.meta :: model.Meta
			table.insert(items, ui.el("span", { class = "op-edit-status", text = "只读 · " .. (meta.readonlyReason or "此格式仅支持预览") }))
		else
			local selected = state.paragraph ~= nil or (state.sel ~= nil and state.sel.kind == "cell")
			local busy = state.saving or state.loading
			if j.count > 0 then
				table.insert(items, btn("修改 " .. j.count .. " 项 / 审阅", "review", "查看原值、新值，或放弃修改", busy))
			else
				local status = "已打开 · 未修改"
				if is_word then
					status = if state.word and next(state.word) then "单击正文段落选择，双击编辑" else "本部分没有可编辑的段落"
				end
				table.insert(items, ui.el("span", { class = "op-edit-status", text = status }))
			end
			if state.saving then table.insert(items, muted("正在保存…")) end
			if state.paragraph then table.insert(items, muted(word.label(state.part, state.paragraph))) end
			table.insert(items, btn("编辑", "begin-edit", if is_word then "编辑所选段落（F2 或双击）" else "编辑所选单元格（F2 或双击）；直接键入可替换", not selected or busy))
			table.insert(items, btn("撤销", "undo", "撤销上次更改（Ctrl+Z）", #j.undo == 0 or busy))
			table.insert(items, btn("重做", "redo", "重做更改（Ctrl+Y）", #j.redo == 0 or busy))
			table.insert(items, btn(if (state.meta :: model.Meta).saveAsOnly then "保存为副本…" else "保存", "save-file", if (state.meta :: model.Meta).saveAsOnly then "写入新的现代格式文件，不覆盖旧格式原件" else "将更改写入当前文件（Ctrl+S）", j.count == 0 or busy))
			table.insert(items, btn("另存为…", "save-as", "写入新 " .. ext .. " 文件（F12 或 Ctrl+Shift+S）", busy))
		end
	end
	return ui.el("div", { key = "edit", class = "op-edit-tools" }, items)
end

local function dock(state: State, meta: model.Meta): Node
	local parts = model.parts(meta, state.sheet)
	local children: { Node } = {}

	if meta.kind == "xlsx" then
		local items = {}
		for _, i in model.tabs(meta) do
			local s = (meta.sheets :: { model.Sheet })[i]
			local label = s.name
			if s.state == "hidden" then
				label ..= "（隐藏）"
			end
			table.insert(items, { id = tostring(i), label = label })
		end
		table.insert(children, ui.node("tabs", { key = "tabs", items = items, active = tostring(state.sheet), grow = 1 }))
		-- The name box and formula bar, in one line: "F10  必选".
		local ix, sel = state.grid, state.sel
		local info = ""
		if ix and sel then
			if sel.kind == "cell" then
				local cell = grid.cell(ix, sel.r, sel.c)
				if cell then
					info = grid.address(cell.r, cell.c) .. "  " .. string.gsub(grid.text(cell), "%s+", " ")
				end
			elseif sel.kind == "row" then
				info = "第 " .. sel.r .. " 行"
			else
				info = grid.address(1, sel.c):gsub("%d+$", "") .. " 列"
			end
		end
		table.insert(children, ui.el("span", { key = "cell", class = "op-cell", text = info, title = info }))
	else
		table.insert(children, ui.el("div", { key = "fill", class = "op-fill" }))
	end

	local n = #parts
	if n > 1 then
		local label = (parts[state.part] or { label = "" }).label
		local what = if meta.kind == "xlsx" then "行 " .. label else "第 " .. label .. " 部分"
		table.insert(children, btn("‹", "prev", "上一部分（[ 或 p）", state.part <= 1))
		table.insert(children, ui.el("span", { key = "pos", class = "op-pos", text = what .. " / 共 " .. n .. " 部分" }))
		table.insert(children, btn("›", "next", "下一部分（] 或 n）", state.part >= n))
	end

	local notes = {}
	for _, s in meta.notes or {} do
		table.insert(notes, s)
	end
	if meta.kind == "xlsx" then
		local s = (meta.sheets or {})[state.sheet]
		for _, note in (s and s.notes) or {} do
			table.insert(notes, note)
		end
	end
	if #notes > 0 then
		local b = ui.badge(#notes .. " 条提示", "warning")
		b.p = b.p or {}
		;(b.p :: any).title = table.concat(notes, "\n")
		;(b.p :: any).key = "notes"
		table.insert(children, b)
	end

	if meta.kind == "docx" then
		table.insert(children, btn("目录", "outline", "显示 / 隐藏目录（o）"))
	elseif state.grid then
		table.insert(children, ui.el("button", {
			key = "cross",
			class = if state.cross then "op-btn on" else "op-btn",
			text = "十字高亮",
			title = "高亮选中单元格所在的行和列（h），开关会被记住",
			actions = { click = "cross" },
		}))
	end
	table.insert(children, btn("−", "zoom=-1", "缩小（-）"))
	table.insert(children, ui.el("button", {
		key = "zoom",
		class = "op-btn op-zoom",
		text = tostring(state.zoom) .. "%",
		title = "恢复 100%（0）",
		actions = { click = "zoom=0" },
	}))
	table.insert(children, btn("+", "zoom=1", "放大（+）"))
	table.insert(children, btn("↻", "reload", "重新加载（r）"))

	local rows = { ui.row(children), edit_bar(state) }
	if M.canOpenEditor(state) then table.insert(rows, advanced_bar(state)) end
	return ui.col(rows)
end

local function review_layer(state: State, review: editor.Review): Node
	local nodes: { Node } = {}
	local pages = math.ceil(#review.items / editor.PAGE)
	local first = (review.page - 1) * editor.PAGE + 1
	for i = first, math.min(first + editor.PAGE - 1, #review.items) do
		local c = review.items[i]
		local address = editor.address(c, true)
		table.insert(nodes, ui.el("div", { key = "change" .. i, class = "op-review-change" }, {
			ui.el("span", { class = "op-review-address", text = address, title = address }),
			ui.el("span", { class = "op-review-value", text = if c.original == "" then "（空）" else c.original, title = "原值：" .. c.original }),
			ui.el("span", { class = "op-review-arrow", text = "→" }),
			ui.el("span", { class = "op-review-value", text = if c.text == "" then "（空）" else c.text, title = "新值：" .. c.text }),
		}))
	end
	local buttons: { Node } = {}
	if review.confirming then
		table.insert(nodes, muted("确认放弃全部 " .. #review.items .. " 项修改？此操作不可撤销，不会改写磁盘上的文件。"))
		table.insert(buttons, btn("保留修改", "review-cancel-discard", "取消放弃"))
		table.insert(buttons, btn("确认放弃全部修改", "review-confirm-discard", "只清除本地草稿"))
	else
		if pages > 1 then
			table.insert(buttons, btn("上一页", "review-prev", "上一页", review.page == 1))
			table.insert(buttons, muted(review.page .. " / " .. pages))
			table.insert(buttons, btn("下一页", "review-next", "下一页", review.page == pages))
		end
		if M.conflict(state) then table.insert(nodes, muted("原文件版本不一致，不能将这组修改写入当前文件。")) end
		table.insert(buttons, btn("保存修改", "review-save", "将这组修改保存到当前文件", state.saving or state.loading or state.phase ~= "ready" or M.conflict(state)))
		table.insert(buttons, btn("放弃全部修改", "review-discard", "放弃前需要确认", state.saving))
		table.insert(buttons, btn("返回", "review-close", "关闭审阅，保留修改（Esc）", state.saving))
	end
	table.insert(nodes, ui.el("div", { key = "actions", class = "op-edit-tools" }, buttons))
	return ui.col({ ui.node("overlay", { key = "review", size = "lg", modal = true, head = "审阅未保存修改 · " .. #review.items }, nodes) })
end

function M.render(state: State): { [string]: Node }
	if state.phase == "error" then
		local result = failed(state)
		if state.journal.count > 0 then
			result.dock = ui.col({ btn("修改 " .. state.journal.count .. " 项 / 审阅", "review", "查看保留的修改") })
			if state.review then result.layer = review_layer(state, state.review) end
		elseif M.canOpenEditor(state) then
			result.dock = ui.col({ advanced_bar(state) })
		end
		return result
	elseif state.phase ~= "ready" or state.meta == nil or state.node == nil then
		return waiting("正在解析 " .. state.name .. "…", state.path)
	end
	local meta = state.meta :: model.Meta
	local doc = document(state)
	local body: Node = doc
	if meta.kind == "docx" and state.outline then
		body = ui.el("div", { class = "op-split", key = "split" }, { outline_panel(meta, state.part), doc })
	end
	return { main = ui.col({ body }), dock = dock(state, meta), layer = if state.review then review_layer(state, state.review) else nil }
end

function M.title(state: State): string
	return (if state.journal.count > 0 then "* " else "") .. state.name
end

return M
