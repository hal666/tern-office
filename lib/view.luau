--!strict
local edit, grid, model, preview = require("./edit"), require("./grid"), require("./model"), require("./preview")
local M, ui = {}, tern.ui

local function btn(text: string, act: string, title: string, disabled: boolean?): Node
	return ui.el("button", { key = if string.find(act, "=", 1, true) then nil else act, class = if disabled then "op-btn off" else "op-btn", text = text, title = title, attrs = if disabled then { ["aria-disabled"] = "true" } else nil, actions = if disabled then nil else { click = act } })
end
local function seg(k: string, label: string, btns: { Node }): Node return ui.el("div", { key = k, class = "op-segment", aria = label, attrs = { role = "group" } }, btns) end
local function toggle(label: string, act: string, title: string, on: boolean): Node return ui.el("button", { key = act, class = if on then "op-btn on" else "op-btn", text = label, title = title, attrs = { ["aria-pressed"] = tostring(on) }, actions = { click = act } }) end
local function muted(text: string): Node return ui.text({ ui.span(text, "muted") }) end

local function outline_panel(s: any, meta: any): Node
	local panel = s.outline_panel
	if not panel then
		local items = { ui.el("div", { key = "title", class = "op-ol-title", text = "文档目录" }) }
		for i, h in meta.outline or {} do table.insert(items, ui.el("button", { key = "o" .. i, class = "op-oi op-l" .. math.clamp(h.level or 1, 1, 6), text = h.text, title = h.text, actions = { click = "heading=" .. i } })) end
		if #items == 1 then table.insert(items, ui.el("div", { class = "op-ol-empty", text = "没有标题" })) end
		panel = ui.el("div", { class = "op-ol", key = "outline", aria = "文档目录" }, items); s.outline_panel = panel
	end
	local old, cur = s.outline_active, s.heading
	if old ~= cur then
		local items = panel.c :: { Node }
		if old then local p = items[old + 1].p :: any; if string.sub(p.class, -3) == " on" then p.class = string.sub(p.class, 1, -4) end end
		if cur then (items[cur + 1].p :: any).class ..= " on" end
		s.outline_active = cur
	end
	return panel
end
local function advanced_bar(s: any): Node
	local items: { Node }
	if s.installFor and not s.launching then items = { btn("安装并打开", "advanced-install", "首次安装需联网，之后从本机启动"), btn("取消", "advanced-cancel", "继续使用原生预览") }
	else
		local pend = s.journal.count > 0 or s.draft ~= nil; local busy = s.launching or s.loading or s.saving or s.destination ~= nil or pend
		items = { btn("在 Tern 中编辑", "advanced-tern", if pend then "请先保存当前修改" else "在新的 Tern 标签页中编辑", busy), btn("在默认浏览器中编辑", "advanced-browser", if pend then "请先保存当前修改" else "使用 Windows 默认浏览器", busy) }
	end
	if s.launchMessage then table.insert(items, muted(s.launchMessage)) end
	return ui.el("div", { key = "advanced", class = "op-edit-tools op-advanced" }, items)
end
local function edit_bar(s: any): Node
	local items: { Node }, j, draft, dest = {}, s.journal, s.draft, s.destination
	local is_word = s.meta ~= nil and s.meta.kind == "docx"; local ext = if is_word then ".docx" else ".xlsx"
	local busy, rev = s.loading or s.saving, preview.revision(s)
	local selected = s.paragraph ~= nil or (s.sel ~= nil and s.sel.kind == "cell")
	local conflict = preview.conflict(s)
	local function status(text: string)
		table.insert(items, ui.el("span", { class = "op-edit-status", text = text }))
	end
	if conflict then
		items = { ui.el("span", { class = "op-edit-status", text = "原文件版本已变更；保留了 " .. j.count .. " 项未保存修改，未套用。" }), btn("复制更改", "recover", "复制原版本的修改位置和输入值"), btn("修改 " .. j.count .. " 项 / 审阅", "review", "审阅原版本的未保存修改") }
	elseif dest or draft then
		local f, label = dest or draft.field, if dest then "另存为" else "编辑中 · " .. edit.address(draft.target)
		table.insert(items, ui.el("span", { class = "op-edit-label", text = label }))
		if f then
			table.insert(items, ui.node(if f.multiline then "editor" else "input", { key = f.key, text = f.text, cursor = f.cursor, anchor = f.anchor, grow = 1, variant = "field", maxLines = if f.multiline then 6 else nil, aria = if dest then "新 " .. ext .. " 文件的完整路径" else label .. " 的原始输入", placeholder = if dest then "输入未使用的 " .. ext .. " 路径" elseif f.multiline then "输入段落文字" else "输入值" }))
			if f.multiline then table.insert(items, muted("Enter 确定 · Shift+Enter 段内换行")) end
			if not dest and not f.multiline then table.insert(items, muted("Enter 下移 · Tab 右移 · Esc 取消")) end
			table.insert(items, btn(if dest then "写入新文件" else "确定", "apply", if dest then "另存为，不覆盖已有文件" else "确认输入（Enter）", s.saving))
		else table.insert(items, ui.el("span", { class = "op-edit-status", text = "正在读取原始值…" })) end
		table.insert(items, btn("取消", "cancel", "取消输入（Esc）", s.saving))
	else
		local reason = edit.selection_reason(s)
		if j.count > 0 then status("有未保存草稿 · " .. j.count .. " 项") end
		if reason then status("只读") end
		if rev then table.insert(items, btn("编辑", "begin-edit", if is_word then "编辑所选段落（F2 或双击）" else "编辑所选单元格（F2 或双击）；直接键入可替换", busy or not selected or reason ~= nil)) end
		if selected then table.insert(items, btn("复制", "copy-selection", "复制选中的文本（Ctrl+C）", busy)) end
		if s.save_notice then status(s.save_notice) end
	end
	if rev and not conflict and not dest then
		local history = if draft then draft.field else j
		local locked = busy or history == nil
		table.insert(items, btn("撤销", "undo", "撤销（Ctrl+Z）", locked or #history.undo == 0))
		table.insert(items, btn("重做", "redo", "重做（Ctrl+Y）", locked or #history.redo == 0))
		if j.count > 0 then table.insert(items, btn("修改 " .. j.count .. " 项 / 审阅", "review", "查看原值、新值，或放弃修改", locked)) end
		local pending = j.count > 0 or (draft and draft.field and draft.field.text ~= draft.original)
		table.insert(items, btn(if s.meta.saveAsOnly then "保存为副本…" else "保存", "save-file", if s.meta.saveAsOnly then "保存为新格式副本，不覆盖原件（Ctrl+S）" else "将更改写入当前文件（Ctrl+S）", locked or not pending))
		table.insert(items, btn("另存为…", "save-as", "写入新 " .. ext .. " 文件（F12 或 Ctrl+Shift+S）", locked))
	end
	if s.saving then status("正在保存…") end
	table.insert(items, toggle("编辑说明", "edit-help", "查看或收起本窗格的编辑范围和快捷键", s.edit_help == true))
	if preview.can_open_editor(s) then table.insert(items, advanced_bar(s)) end
	if s.edit_help then
		local reason = edit.selection_reason(s)
		if reason then table.insert(items, ui.el("div", { class = "op-edit-help", text = reason })) end
		local scope = if is_word then "可修改正文、标题和表格里的普通段落。Enter 确认，Shift+Enter 在段内换行；页眉、域和修订内容只读。"
			else "可修改已有范围内普通单元格的值。Enter 下移，Tab 右移，Shift 反向。行高列宽只影响当前窗格，不写回文件；公式不在窗格内重算。"
		table.insert(items, ui.el("div", { key = "instructions", class = "op-edit-help", text = scope .. " 双击或 F2 编辑，Esc 取消。Ctrl+C 复制，Ctrl+Z / Ctrl+Y 撤销或重做。Ctrl+S 保存；Ctrl+Shift+S 或 F12 另存为新文件，不覆盖已有文件。" }))
	end
	return ui.el("div", { key = "edit", class = "op-edit-tools" }, items)
end
-- Both strips stay in the native dock event region; CSS places them on either
-- side of the scrolling document without changing editor focus or reveal IDs.
local function controls(children: { Node }): Node
	return ui.node("col", { role = "office.controls" }, children)
end
local function dock(s: any, meta: any, part: any): Node
	local c = s.dock_cache
	if not s.draft and not s.destination and c and c.meta == meta and c.part == part and c.sheet == s.sheet and c.part_i == s.part and c.zoom == s.zoom and c.outline == s.outline and c.cross == s.cross and c.sel == s.sel and c.para == s.paragraph and c.j == s.journal and c.jver == s.jver and c.saving == s.saving and c.loading == s.loading and c.launching == s.launching and c.installFor == s.installFor and c.launchMsg == s.launchMessage and c.path == s.path then return c.node end
	local parts, children: { Node } = model.parts(meta, s.sheet), {}
	if meta.kind == "xlsx" then
		local tc = s.tabs_cache
		if not tc or tc.meta ~= meta or tc.sheet ~= s.sheet then
			local items = {}; for _, i in model.tabs(meta) do local sh = meta.sheets[i]; table.insert(items, { id = tostring(i), label = sh.name .. (if sh.state == "hidden" then "（隐藏）" else "") }) end
			tc = { meta = meta, sheet = s.sheet, node = ui.node("tabs", { key = "tabs", items = items, active = tostring(s.sheet), grow = 1 }) }; s.tabs_cache = tc
		end
		table.insert(children, tc.node)
		local ix, sel, info = part.grid, s.sel, ""
		if ix and sel then
			if sel.kind == "cell" then local cell = grid.cell(ix, sel.r, sel.c); if cell then info = grid.address(cell.r, cell.c) .. "  " .. string.gsub(grid.text(cell), "%s+", " ") end
			elseif sel.kind == "row" then info = "第 " .. sel.r .. " 行" else info = grid.address(1, sel.c):gsub("%d+$", "") .. " 列" end
		end
		table.insert(children, ui.el("span", { key = "cell", class = "op-cell", text = info, title = info }))
	end
	local n = #parts
	if n > 1 then
		local lbl = (parts[s.part] or { label = "" }).label
		table.insert(children, seg("pager", "文档分段", { btn("‹", "prev", "上一部分（[ 或 p）", s.part <= 1), ui.el("span", { key = "pos", class = "op-pos", text = if meta.kind == "xlsx" then "行 " .. lbl .. " / 共 " .. n .. " 部分" else "部分 " .. lbl .. " / " .. n }), btn("›", "next", "下一部分（] 或 n）", s.part >= n) }))
	end
	local notes = {}; for _, note in meta.notes or {} do table.insert(notes, note) end
	if meta.kind == "xlsx" and meta.sheets and meta.sheets[s.sheet] then for _, note in meta.sheets[s.sheet].notes or {} do table.insert(notes, note) end end
	if #notes > 0 then local b = ui.badge(#notes .. " 条提示", "warning"); b.p = b.p or {}; (b.p :: any).title, (b.p :: any).key = table.concat(notes, "\n"), "notes"; table.insert(children, b) end
	if meta.kind == "docx" then table.insert(children, toggle("目录", "outline", "显示 / 隐藏目录（o）", s.outline))
	elseif part.grid then table.insert(children, toggle("十字高亮", "cross", "高亮选中单元格所在的行和列（h），开关会被记住", s.cross)) end
	table.insert(children, seg("scale", "文档缩放", { btn("−", "zoom=-1", "缩小（-）", s.zoom <= model.ZOOMS[1]), ui.el("button", { key = "zoom", class = "op-btn op-zoom", text = tostring(s.zoom) .. "%", title = "恢复 100%（0）", actions = { click = "zoom=0" } }), btn("+", "zoom=1", "放大（+）", s.zoom >= model.ZOOMS[#model.ZOOMS]) }))
	table.insert(children, btn("↻", "reload", if meta.kind == "docx" then "重新加载并恢复 100% 缩放（r）" else "重新加载（r）"))
	local node = controls({ edit_bar(s), ui.el("div", { key = "nav", class = "op-nav", aria = "文档导航" }, children) })
	if not s.draft and not s.destination then
		s.dock_cache = { meta = meta, part = part, sheet = s.sheet, part_i = s.part, zoom = s.zoom, outline = s.outline, cross = s.cross, sel = s.sel, para = s.paragraph, j = s.journal, jver = s.jver, saving = s.saving, loading = s.loading, launching = s.launching, installFor = s.installFor, launchMsg = s.launchMessage, path = s.path, node = node }
	end
	return node
end
local function review_layer(s: any, r: any): Node
	local nodes: { Node }, pages, first = {}, math.ceil(#r.items / edit.PAGE), (r.page - 1) * edit.PAGE + 1
	for i = first, math.min(first + edit.PAGE - 1, #r.items) do
		local c = r.items[i]; local addr = edit.address(c, true)
		table.insert(nodes, ui.el("div", { key = "change" .. i, class = "op-review-change" }, { ui.el("span", { class = "op-review-address", text = addr, title = addr }), ui.el("span", { class = "op-review-value", text = if c.original == "" then "（空）" else c.original, title = "原值：" .. c.original }), ui.el("span", { class = "op-review-arrow", text = "→" }), ui.el("span", { class = "op-review-value", text = if c.text == "" then "（空）" else c.text, title = "新值：" .. c.text }) }))
	end
	local buttons: { Node } = {}
	if r.confirming then
		table.insert(nodes, muted("确认放弃全部 " .. #r.items .. " 项修改？此操作不可撤销，不会改写磁盘上的文件。"))
		buttons = { btn("保留修改", "review-cancel-discard", "取消放弃"), btn("确认放弃全部修改", "review-confirm-discard", "只清除本地草稿") }
	else
		if pages > 1 then buttons = { btn("上一页", "review-prev", "上一页", r.page == 1), muted(r.page .. " / " .. pages), btn("下一页", "review-next", "下一页", r.page == pages) } end
		local conflict = preview.conflict(s); if conflict then table.insert(nodes, muted("原文件版本不一致，不能将这组修改写入当前文件。")) end
		table.insert(buttons, btn("保存修改", "review-save", "将这组修改保存到当前文件", s.loading or s.saving or s.phase ~= "ready" or conflict))
		table.insert(buttons, btn("放弃全部修改", "review-discard", "放弃前需要确认", s.saving))
		table.insert(buttons, btn("返回", "review-close", "关闭审阅，保留修改（Esc）", s.saving))
	end
	table.insert(nodes, ui.el("div", { key = "actions", class = "op-edit-tools" }, buttons))
	return ui.col({ ui.node("overlay", { key = "review", size = "lg", modal = true, head = "审阅未保存修改 · " .. #r.items }, nodes) })
end
function M.render(s: any): { [string]: Node }
	if s.phase == "ready" and s.meta and s.visible then
		local meta, part = s.meta, s.visible; local doc = part.node; local p = doc.p or {}; doc.p = p
		p.class = if s.zoom == 100 then part.class else part.class .. " z" .. tostring(s.zoom); p.key = s.node_key
		local dk, show_ol = dock(s, meta, part), meta.kind == "docx" and s.outline
		local panel = if not s.review and show_ol then outline_panel(s, meta) else nil
		return { main = if show_ol then ui.node("col", { role = "office.outline" }, { doc }) else ui.col({ doc }), dock = dk, layer = if s.review then review_layer(s, s.review) elseif panel then ui.node("col", { role = "office.outline-nav" }, { panel }) else nil }
	elseif s.phase == "error" then
		local lines = {}; for line in string.gmatch(s.error or "未知错误", "[^\n]+") do table.insert(lines, ui.text({ ui.span(line) })) end
		local card = ui.card({ ui.span("无法预览 " .. s.name, "error") }, { ui.lines(lines), muted("r 重试") }); card.p = card.p or {}; (card.p :: any).tone = "error"
		local res: { [string]: Node } = { main = ui.col({ ui.el("div", { class = "op-wait" }, { card }) }) }
		if s.journal.count > 0 then
			res.dock = controls({ ui.el("div", { class = "op-edit-tools" }, { btn("修改 " .. s.journal.count .. " 项 / 审阅", "review", "查看保留的修改") }) })
			if s.review then res.layer = review_layer(s, s.review) end
		elseif preview.can_open_editor(s) then res.dock = controls({ advanced_bar(s) }) end
		return res
	end
	return { main = ui.col({ ui.el("div", { class = "op-wait" }, { ui.node("spinner", { style = "dots", label = { ui.span("正在解析 " .. s.name .. "…") } }), muted(s.path) }) }) }
end
function M.title(s: any): string return (if s.journal.count > 0 then "* " else "") .. s.name end
return M
