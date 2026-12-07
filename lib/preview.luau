--!strict
local grid, grid_size, handle, model, native = require("./grid"), require("./grid_size"), require("./size_handle"), require("./model"), require("./native")
local M, next_gen, panes = { CROSS_KEY = "crosshair" }, 0, setmetatable({}, { __mode = "v" }) :: any

local function ext_of(s: any): string
	if s.ext_path ~= s.path then s.ext_path, s.ext = s.path, string.lower(string.match(s.path, "%.([%w]+)$") or "") end
	return s.ext
end
function M.journal(saved: any?): any return saved or { revision = nil, entries = {}, count = 0, undo = {}, redo = {} } end
function M.entry_key(t: any): string return if t.paragraph ~= nil then "wp" .. t.paragraph else t.sheet .. ":" .. t.row .. ":" .. t.col end
function M.word_label(part: number, p: any): string return "第 " .. part .. " 部分 · 第 " .. p.ordinal .. " 段" end
function M.word_mark(prev: any?, sel: any?)
	if prev == sel then return end; if prev then prev.node.p.class = prev.class end; if sel then sel.node.p.class = (sel.class or "") .. " op-word-selected" end
end
function M.new(paneId: number, args: { string }, saved: any?): any
	local path = (saved and saved.path) or args[1] or ""
	local s: any = {
		path = path, name = if path ~= "" then model.basename(path) else "Office 预览", phase = "render",
		sheet = (saved and saved.sheet) or 0, part = (saved and saved.part) or 1, zoom = (saved and saved.zoom) or 100,
		layout = if saved then saved.layout else nil, outline = (saved and saved.outline) or false, node_key = "p",
		blobs = {}, gen = 0, cross = select(2, pcall(tern.kv.get, M.CROSS_KEY)) == true,
		journal = M.journal(saved and saved.journal), jver = 0, field_seq = 0, saving = false, loading = false, word_cache = {},
	}
	panes[paneId] = s; return s
end
function M.running(s: any, paneId: number): boolean
	if panes[paneId] ~= s then return false end
	for _, p in tern.pane.list() do if p.pane == paneId then return true end end; return false
end
function M.save(s: any)
	return { path = s.path, sheet = s.sheet, part = s.part, zoom = s.zoom, layout = s.layout, outline = s.outline, journal = if s.journal.count > 0 or #s.journal.redo > 0 then s.journal else nil }
end
function M.revision(s: any): string?
	local m = s.meta; if not m or (m.kind ~= "xlsx" and m.kind ~= "docx") or m.readonlyReason then return nil end
	local ext = ext_of(s)
	return if ext == m.kind or (ext == "doc" and m.kind == "docx") or (ext == "xls" and m.kind == "xlsx") then m.revision else nil
end
function M.conflict(s: any): boolean return s.journal.count > 0 and s.journal.revision ~= M.revision(s) end
function M.can_open_editor(s: any): boolean local e = ext_of(s); return e == "doc" or e == "docx" or e == "xls" or e == "xlsx" end
function M.editable_revision(s: any): string?
	if s.phase ~= "ready" or s.loading or s.saving then return nil end
	local rev = M.revision(s); return if s.journal.count > 0 and s.journal.revision ~= rev then nil else rev
end
local function word_index(root: any): { [number]: any }
	local by_offset, ordinal = {}, 0
	local function walk(node: any)
		local p = node.p
		if p and p.tag == "p" then
			ordinal += 1; local k = p.key
			if type(k) == "string" and p.actions and p.actions.click == "word-select" and string.byte(k, 1) == 119 and string.byte(k, 2) == 112 and not string.find(k, "[^0-9]", 3) then
				local off = tonumber(string.sub(k, 3)); if off then by_offset[off] = { node = node, offset = off, ordinal = ordinal, class = p.class } end
			end
			return
		end
		if node.c then for i = 1, #node.c do walk(node.c[i]) end end
	end
	walk(root); return by_offset
end
local function paint_node(node: any, overlays: any, j: any, target: any)
	local k = node.p.key; local change, old = j.entries[M.entry_key(target)], overlays[k]
	if change then
		if old then node.c[#node.c].p.text = change.text
		else
			overlays[k] = { text = node.p.text, title = node.p.title, children = node.c }
			local val = tern.ui.el("span", { key = "draft", class = if target.paragraph ~= nil then "op-word-value" else "op-dirty-value", text = change.text })
			if target.paragraph ~= nil then
				local out = {}
				for _, c in node.c or {} do local cls = c.p and c.p.class; if not cls or not (string.match(cls, "^lbl%f[%W]") or string.match(cls, "^in%f[%W]")) then break end; table.insert(out, c) end
				table.insert(out, val); node.c = out
			else node.c = { val } end
		end
		node.p.text = nil; if target.paragraph == nil then node.p.title = change.text end
	elseif old then node.p.text, node.p.title, node.c, overlays[k] = old.text, old.title, old.children, nil end
end
local function paint(v: any, j: any, c: any)
	if c.paragraph ~= nil then local p = v.word and v.word[c.paragraph]; if p then paint_node(p.node, v.overlays, j, c) end
	elseif v.grid and v.sheet == c.sheet then
		local cell = grid.cell(v.grid, c.row, c.col)
		if cell and cell.r == c.row and cell.c == c.col then paint_node(cell.node, v.overlays, j, c); grid.spill_edit(v.grid, cell.r, cell.c) end
	end
end
function M.repaint(s: any, c: any) if s.visible then paint(s.visible, s.journal, c) end; if s.previous then paint(s.previous, s.journal, c) end end
local function read_view(s: any, cx: BlockCx, dir: string, meta: any, part: any): (any?, string?)
	local ok, node, images, size = pcall(native.read_part, dir, part.file); if not ok then return nil, "读取渲染结果失败：" .. tostring(node) end
	local reusable = size <= 1048576
	if #images > 0 then
		local by_file: { [string]: string } = {}
		for _, img in images do
			local full = dir .. "\\" .. string.gsub(img.file, "/", "\\"); local blob = s.blobs[full]
			if blob == nil then local rok, bytes = pcall(tern.fs.read, full); if rok then blob = cx:blob(bytes, img.mime); s.blobs[full] = blob else reusable = false end end
			by_file[img.file] = blob
		end
		model.attach(node, by_file)
	end
	local ix, sheet = if meta.kind == "xlsx" then grid.index(node) else nil, meta.sheets and meta.sheets[s.sheet]
	if ix and sheet then grid_size.mount(ix, s.layout and s.layout.sheets[sheet.name]) end
	local v = { part = part, node = node, class = (node.p and node.p.class) or "opv", sheet = sheet and sheet.name, grid = ix, word = if meta.kind == "docx" and M.revision(s) ~= nil then word_index(node) else nil, overlays = {}, reusable = reusable }
	if (v.grid or v.word) and s.journal.count > 0 and not M.conflict(s) then for _, c in s.journal.entries do paint(v, s.journal, c) end end
	return v, nil
end
local function load_part(s: any, cx: BlockCx)
	s.heading = nil; if not s.meta or not s.dir then return end
	local parts = model.parts(s.meta, s.sheet); s.part = model.clamp(s.part, 1, #parts); local part = parts[s.part]
	if not part then s.phase, s.error = "error", "文档没有可显示的内容"; return end
	local v = if s.previous and s.previous.part == part then s.previous else nil; s.previous = nil
	if not v then local fresh, err = read_view(s, cx, s.dir, s.meta, part); if not fresh then s.phase, s.error = "error", err; return end; v = fresh end
	if s.visible and s.visible.reusable then M.word_mark(s.paragraph, nil); s.previous = s.visible end
	s.visible, s.paragraph, s.node_key = v, nil, "s" .. s.sheet .. "-" .. part.file .. (if v.word or v.grid then "-v" .. s.gen else "")
	if v.grid then if s.sel and s.sel.kind == "cell" and not grid.cell(v.grid, s.sel.r, s.sel.c) then s.sel = nil end; grid.mark(v.grid, s.sel, s.cross) end
	s.phase, s.error = "ready", nil
end
local function is_tab(meta: any, sheet: number): boolean local sh = meta.sheets and meta.sheets[sheet]; return sh ~= nil and sh.state ~= "veryHidden" end
function M.render(s: any, cx: BlockCx, reset_word_zoom: boolean?)
	if s.path == "" then s.phase, s.error = "error", "没有指定文件：从文件面板选择「Open with Office 预览」，或在终端运行 tern open 文件.docx"; return end
	next_gen += 1; local gen = next_gen; s.gen, s.loading, s.heading = gen, true, nil; if s.phase ~= "ready" then s.phase = "render" end
	local err = native.render(s.path, function(res, rerr)
		if gen ~= s.gen or not M.running(s, cx.pane) then return end; s.loading = false
		if not res then s.phase, s.error = "error", rerr
		else
			if s.dir ~= res.dir or (s.meta and s.meta.revision ~= res.meta.revision) then table.clear(s.blobs) end
			s.visible, s.previous, s.dir, s.meta = nil, nil, res.dir, res.meta
			s.locate_heading, s.outline_panel, s.outline_active, s.dock_cache, s.tabs_cache = nil, nil, nil, nil, nil
			table.clear(s.word_cache)
			if s.layout then local src = s.meta.revision or res.dir; if s.meta.kind ~= "xlsx" or (s.layout.source and s.layout.source ~= src) then s.layout = nil else s.layout.source = src end end
			if reset_word_zoom and s.meta.kind == "docx" then s.zoom = 100 end
			local rev = M.revision(s); if s.journal.revision ~= rev and s.journal.count == 0 then s.journal = M.journal(nil); s.journal.revision = rev; s.jver += 1 end
			if s.meta.kind ~= "xlsx" then s.sheet = 1 elseif not is_tab(s.meta, s.sheet) then s.sheet, s.part = model.first_sheet(s.meta), 1 end
			load_part(s, cx)
		end
		cx:render()
	end)
	if err then s.loading, s.phase, s.error = false, "error", err end
end
local function go_part(s: any, cx: BlockCx, n: number): boolean
	if not s.meta or s.phase ~= "ready" then return false end
	local t = model.clamp(n, 1, #model.parts(s.meta, s.sheet)); if t == s.part then return false end
	s.part = t; load_part(s, cx); return true
end
function M.resize_axis(s: any, ev: UiEvent)
	local v, id = s.visible, ev.id; if s.phase ~= "ready" or s.loading or not v or not v.grid or not v.sheet or not id then return end
	local pre = "main." .. s.node_key .. "."; if string.sub(id, 1, #pre) ~= pre then return end
	local kind, digits = string.match(id, "%.([hr])(%d+)%.size$"); if not kind then return end
	local n, col = tonumber(digits) :: number, kind == "h"; local head = (if col then v.grid.col_head else v.grid.row_head)[n]; if not head then return end
	local axis = if col then "col" else "row"; local cur = grid_size.pixels(head, axis); local px = handle.pixels(axis, ev.value, cur)
	if not px or px == cur then return end
	local layout = s.layout or { source = s.meta.revision or s.dir, sheets = {} }; s.layout = layout
	local sizes = layout.sheets[v.sheet] or { cols = {}, rows = {} }; layout.sheets[v.sheet] = sizes
	;(if col then sizes.cols else sizes.rows)[digits] = px
	grid_size.apply(v.grid, sizes, axis, n)
	if s.previous and s.previous.grid and s.previous.sheet == v.sheet then grid_size.apply(s.previous.grid, sizes, axis, n) end
end
function M.go_sheet(s: any, cx: BlockCx, sheet: number): boolean
	if not s.meta or s.phase ~= "ready" or s.meta.kind ~= "xlsx" or sheet == s.sheet or not is_tab(s.meta, sheet) then return false end
	s.sheet, s.part, s.sel = sheet, 1, nil; load_part(s, cx); return true
end
function M.choose(s: any, sel: any?): boolean s.sel = sel; if s.visible and s.visible.grid then grid.mark(s.visible.grid, sel, s.cross) end; return true end
function M.move(s: any, cx: BlockCx, dr: number, dc: number): boolean
	local ix = s.visible and s.visible.grid; if not ix then return false end
	local nxt, edge = grid.move(ix, s.sel, dr, dc); if edge == 0 then return M.choose(s, nxt) end
	local cur = s.sel; local active = grid.cell(ix, cur.r, cur.c); local last = if active then active.r2 else cur.r
	if not go_part(s, cx, s.part + edge) then return false end
	local nix = s.visible and s.visible.grid; if not nix or #nix.rows == 0 then return true end
	local row = nix.rows[#nix.rows]; if edge > 0 then for _, r in nix.rows do if r > last then row = r; break end end end
	local t = grid.cell(nix, row, cur.c) or grid.cell(nix, row, nix.cols[1])
	return M.choose(s, if t then { kind = "cell", r = t.r, c = t.c } else nil)
end
local function copy_cell(s: any, cx: BlockCx): boolean
	local ix, sel = s.visible and s.visible.grid, s.sel
	local cell = if ix and sel and sel.kind == "cell" then grid.cell(ix, sel.r, sel.c) else nil; if not cell then return false end
	cx:copy(grid.text(cell)); cx:toast("success", "已复制 " .. grid.address(cell.r, cell.c)); return true
end
function M.toggle_cross(s: any): boolean s.cross = not s.cross; pcall(tern.kv.set, M.CROSS_KEY, s.cross); return M.choose(s, s.sel) end
local function zoom(s: any, dir: number): boolean local z = if dir == 0 then 100 else model.zoom_step(s.zoom, dir); if z == s.zoom then return false end; s.zoom = z; return true end
function M.key(s: any, k: Key, cx: BlockCx): boolean
	local name = k.name
	if (k.ctrl or k.meta) and not k.alt and not k.shift and name == "c" then return copy_cell(s, cx) end
	if k.meta or k.ctrl then return false end
	local ch = if type(k.text) == "string" and #k.text == 1 and string.byte(k.text) > 32 then k.text else name
	local meta, ix = s.meta, s.visible and s.visible.grid
	if ix and (name == "up" or name == "down" or name == "left" or name == "right") then return M.move(s, cx, if name == "down" then 1 elseif name == "up" then -1 else 0, if name == "right" then 1 elseif name == "left" then -1 else 0)
	elseif name == "escape" then if s.paragraph then M.word_mark(s.paragraph, nil); s.paragraph = nil; return true end; return if s.sel then M.choose(s, nil) else false
	elseif ch == "h" and ix then return M.toggle_cross(s) elseif ch == "y" then return copy_cell(s, cx) end
	if ch == "r" then M.render(s, cx, true)
	elseif ch == "]" or ch == "n" or ch == "right" then return go_part(s, cx, s.part + 1)
	elseif ch == "[" or ch == "p" or ch == "left" then return go_part(s, cx, s.part - 1)
	elseif ch == "g" or ch == "home" then return go_part(s, cx, 1) elseif ch == "G" or ch == "end" then return go_part(s, cx, math.huge)
	elseif meta and (ch == "}" or (name == "tab" and not k.shift)) then return M.go_sheet(s, cx, model.step_sheet(meta, s.sheet, 1))
	elseif meta and (ch == "{" or (name == "tab" and k.shift)) then return M.go_sheet(s, cx, model.step_sheet(meta, s.sheet, -1))
	elseif ch == "+" or ch == "=" then return zoom(s, 1) elseif ch == "-" or ch == "_" then return zoom(s, -1) elseif ch == "0" then return zoom(s, 0)
	elseif ch == "o" and meta and meta.kind == "docx" then s.outline = not s.outline
	else return false end; return true
end
function M.action(s: any, ev: UiEvent, cx: BlockCx)
	local act, v = ev.act, ev.value
	if act == "heading" then
		local idx, ol = tonumber(v), s.meta and s.meta.outline; local h = idx and ol and ol[idx]; if not idx or not h or s.phase ~= "ready" then return end
		if h.part + 1 ~= s.part then go_part(s, cx, h.part + 1) end; if s.phase ~= "ready" or not s.visible then return end
		local locate = s.locate_heading; if not locate then locate = model.heading_locator(ol); s.locate_heading = locate end
		local path = locate(s.visible.node, idx); if not path then return end
		if s.paragraph then M.word_mark(s.paragraph, nil); s.paragraph = nil end
		s.heading = idx; cx:frame({ { "reveal", "main." .. s.node_key .. "." .. path, "start" } })
	elseif act == "prev" then go_part(s, cx, s.part - 1) elseif act == "next" then go_part(s, cx, s.part + 1)
	elseif act == "zoom" then zoom(s, tonumber(v) or 0) elseif act == "outline" then s.outline = not s.outline elseif act == "reload" then M.render(s, cx, true) end
end
return M
