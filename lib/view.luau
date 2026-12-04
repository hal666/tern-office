--!strict
-- The block's view: the rendered part in `main`, sheet tabs / pager / zoom in `dock`, and the
-- waiting and error screens.

local editor = require("./editor")
local grid = require("./grid")
local model = require("./model")
local pane = require("./pane")
local word = require("./word")

local M = {}

type State = pane.State

local ui = tern.ui

local function btn(text: string, act: string, title: string, disabled: boolean?): Node
	return ui.el("button", {
		key = string.match(act, "^[a-z][a-z%-]*$"),
		class = if disabled then "op-btn off" else "op-btn",
		text = text,
		title = title,
		attrs = if disabled then { ["aria-disabled"] = "true" } else nil,
		actions = if disabled then nil else { click = act },
	})
end

local function segment(key: string, label: string, buttons: { Node }): Node
	return ui.el("div", { key = key, class = "op-segment", aria = label, attrs = { role = "group" } }, buttons)
end

local function toggle(label: string, act: string, title: string, on: boolean): Node
	return ui.el("button", {
		key = act, class = if on then "op-btn on" else "op-btn", text = label, title = title,
		attrs = { ["aria-pressed"] = tostring(on) }, actions = { click = act },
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

local function build_outline(meta: model.Meta): Node
	local items = { ui.el("div", { key = "title", class = "op-ol-title", text = "文档目录" }) }
	for i, h in meta.outline or {} do
		local level = math.clamp(h.level or 1, 1, 6)
		table.insert(
			items,
			ui.el("button", {
				key = "o" .. i,
				class = "op-oi op-l" .. level,
				text = h.text,
				title = h.text,
				actions = { click = "heading=" .. i },
			})
		)
	end
	if #items == 1 then
		table.insert(items, ui.el("div", { class = "op-ol-empty", text = "没有标题" }))
	end
	return ui.el("div", { class = "op-ol", key = "outline", aria = "文档目录" }, items)
end

local function outline_panel(state: State, meta: model.Meta): Node
	local panel = state.outline_panel
	if not panel then panel = build_outline(meta); state.outline_panel = panel end
	local old, current = state.outline_active, state.heading
	if old ~= current then
		local items = panel.c :: { Node }
		if old then
			local props = items[old + 1].p :: any
			props.class = string.gsub(props.class, " on$", "")
		end
		if current then
			local props = items[current + 1].p :: any
			props.class ..= " on"
		end
		state.outline_active = current
	end
	return panel
end

local function document(state: State, part: pane.PartView): Node
	local node = part.node
	local p = node.p or {}
	node.p = p
	p.class = part.class .. (if state.zoom ~= 100 then " z" .. tostring(state.zoom) else "")
	p.key = state.node_key
	return node :: any
end

local function advanced_bar(state: State): Node
	local items: { Node } = {}
	if state.installFor and not state.launching then
		table.insert(items, btn("安装并打开", "advanced-install", "首次安装需联网，之后从本机启动"))
		table.insert(items, btn("取消", "advanced-cancel", "继续使用原生预览"))
	else
		local busy = state.launching or pane.launchBusy(state)
		local pending = state.journal.count > 0 or state.draft ~= nil
		table.insert(items, btn("在 Tern 中编辑", "advanced-tern", if pending then "请先保存当前修改" else "在新的 Tern 标签页中编辑", busy))
		table.insert(items, btn("在默认浏览器中编辑", "advanced-browser", if pending then "请先保存当前修改" else "使用 Windows 默认浏览器", busy))
	end
	if state.launchMessage then table.insert(items, muted(state.launchMessage)) end
	return ui.el("div", { key = "advanced", class = "op-edit-tools op-advanced" }, items)
end

local function edit_bar(state: State, part: pane.PartView): Node
	local items: { Node } = {}
	local j, draft, dest = state.journal, state.draft, state.destination
	local is_word = state.meta ~= nil and state.meta.kind == "docx"
	local ext = if is_word then ".docx" else ".xlsx"
	if pane.conflict(state) then
		table.insert(items, ui.el("span", { class = "op-edit-status", text = "原文件版本已变更；保留了 " .. j.count .. " 项未保存修改，未套用。" }))
		table.insert(items, btn("复制更改", "recover", "复制原版本的修改位置和输入值"))
		table.insert(items, btn("修改 " .. j.count .. " 项 / 审阅", "review", "审阅原版本的未保存修改"))
	elseif dest or draft then
		local f = pane.field(state)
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
		local rev = pane.revision(state)
		if not rev then
			table.insert(items, ui.el("span", { class = "op-edit-status", text = "只读" }))
		else
			local selected = state.paragraph ~= nil or (state.sel ~= nil and state.sel.kind == "cell")
			local busy = pane.editBusy(state)
			if j.count > 0 then
				table.insert(items, btn("修改 " .. j.count .. " 项 / 审阅", "review", "查看原值、新值，或放弃修改", busy))
			elseif not state.paragraph then
				local status = "已打开 · 未修改"
				if is_word then
					status = if part.word and next(part.word) then "双击段落编辑" else "本部分没有可编辑的段落"
				end
				table.insert(items, ui.el("span", { class = "op-edit-status", text = status }))
			end
			if state.saving then table.insert(items, muted("正在保存…")) end
			if state.paragraph then
				table.insert(items, ui.el("span", { class = "op-edit-label", text = word.label(state.part, state.paragraph) }))
			end
			table.insert(items, btn("编辑", "begin-edit", if is_word then "编辑所选段落（F2 或双击）" else "编辑所选单元格（F2 或双击）；直接键入可替换", not selected or busy))
			table.insert(items, btn("撤销", "undo", "撤销上次更改（Ctrl+Z）", #j.undo == 0 or busy))
			table.insert(items, btn("重做", "redo", "重做更改（Ctrl+Y）", #j.redo == 0 or busy))
			table.insert(items, btn(if (state.meta :: model.Meta).saveAsOnly then "保存为副本…" else "保存", "save-file", if (state.meta :: model.Meta).saveAsOnly then "写入新的现代格式文件，不覆盖旧格式原件" else "将更改写入当前文件（Ctrl+S）", j.count == 0 or busy))
			table.insert(items, btn("另存为…", "save-as", "写入新 " .. ext .. " 文件（F12 或 Ctrl+Shift+S）", busy))
		end
	end
	if pane.canOpenEditor(state) then table.insert(items, advanced_bar(state)) end
	return ui.el("div", { key = "edit", class = "op-edit-tools" }, items)
end

local function dock(state: State, meta: model.Meta, part: pane.PartView): Node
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
		local ix, sel = part.grid, state.sel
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
	end

	local n = #parts
	if n > 1 then
		local label = (parts[state.part] or { label = "" }).label
		local position = if meta.kind == "xlsx" then "行 " .. label .. " / 共 " .. n .. " 部分" else "部分 " .. label .. " / " .. n
		table.insert(children, segment("pager", "文档分段", {
			btn("‹", "prev", "上一部分（[ 或 p）", state.part <= 1),
			ui.el("span", { key = "pos", class = "op-pos", text = position }),
			btn("›", "next", "下一部分（] 或 n）", state.part >= n),
		}))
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
		table.insert(children, toggle("目录", "outline", "显示 / 隐藏目录（o）", state.outline))
	elseif part.grid then
		table.insert(children, toggle("十字高亮", "cross", "高亮选中单元格所在的行和列（h），开关会被记住", state.cross))
	end
	table.insert(children, segment("scale", "文档缩放", {
		btn("−", "zoom=-1", "缩小（-）", state.zoom <= model.ZOOMS[1]),
		ui.el("button", {
			key = "zoom", class = "op-btn op-zoom", text = tostring(state.zoom) .. "%",
			title = "恢复 100%（0）", actions = { click = "zoom=0" },
		}),
		btn("+", "zoom=1", "放大（+）", state.zoom >= model.ZOOMS[#model.ZOOMS]),
	}))
	table.insert(children, btn("↻", "reload", if meta.kind == "docx" then "重新加载并恢复 100% 缩放（r）" else "重新加载（r）"))

	if meta.kind == "docx" then
		local navigation = ui.el("div", { key = "nav", class = "op-word-nav" }, children)
		return ui.node("row", { role = "office.word-tools" }, { edit_bar(state, part), navigation })
	end
	return ui.col({ ui.row(children), edit_bar(state, part) })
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
		local conflict = pane.conflict(state)
		if conflict then table.insert(nodes, muted("原文件版本不一致，不能将这组修改写入当前文件。")) end
		table.insert(buttons, btn("保存修改", "review-save", "将这组修改保存到当前文件", pane.editBusy(state) or state.phase ~= "ready" or conflict))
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
		elseif pane.canOpenEditor(state) then
			result.dock = ui.col({ advanced_bar(state) })
		end
		return result
	elseif state.phase ~= "ready" or state.meta == nil or state.visible == nil then
		return waiting("正在解析 " .. state.name .. "…", state.path)
	end
	local meta = state.meta :: model.Meta
	local part = state.visible :: pane.PartView
	local doc = document(state, part)
	local show_outline = meta.kind == "docx" and state.outline
	local main = if show_outline then ui.node("col", { role = "office.outline" }, { doc }) else ui.col({ doc })
	local layer = if state.review then review_layer(state, state.review)
		elseif show_outline then ui.node("col", { role = "office.outline-nav" }, { outline_panel(state, meta) }) else nil
	return { main = main, dock = dock(state, meta, part), layer = layer }
end

function M.title(state: State): string
	return (if state.journal.count > 0 then "* " else "") .. state.name
end

return M
