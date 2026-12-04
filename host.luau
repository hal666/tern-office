--!strict
-- Native Word/Excel block. Univer workspaces use a separate block and runtime.
--
-- The bundled Windows x64 renderer (run through tern.process.run) turns the file into part files of
-- view nodes in <data>/cache; the block shows one part at a time and sends the part's pictures
-- as blobs. For revisioned .docx/.xlsx files, the editor stages inspected paragraph / cell
-- text in a local journal. Only Save and Save As write a file.

local editor = require("./lib/editor")
local grid = require("./lib/grid")
local model = require("./lib/model")
local native = require("./lib/native")
local office = require("./lib/office-runtime")
local view = require("./lib/view")
local word = require("./lib/word")

-- tern.kv key of the crosshair switch, shared by every block and kept across restarts.
local CROSS_KEY = "crosshair"

type State = view.State
local panes: { [number]: State } = setmetatable({}, { __mode = "v" }) :: any
local next_gen = 0

-- Whether pane `pane` still runs this block.
local function running(state: State, pane: number): boolean
	if panes[pane] ~= state then return false end
	for _, p in tern.pane.list() do
		if p.pane == pane then
			return true
		end
	end
	return false
end

local function repaint(state: State, change: editor.Change)
	if change.paragraph ~= nil then
		local p = state.word and state.word[change.paragraph]
		if p then editor.paint(p.node, state.overlays, state.journal, change) end
	else
		local meta, ix = state.meta, state.grid
		local sheet = meta and meta.sheets and meta.sheets[state.sheet]
		if ix and sheet and sheet.name == change.sheet then
			local cell = grid.cell(ix, change.row, change.col)
			if cell and cell.r == change.row and cell.c == change.col then
				editor.paint(cell.node, state.overlays, state.journal, change)
			end
		end
	end
end

-- Loads the current part's nodes and sends its pictures; on failure shows the error.
local function load_part(state: State, cx: BlockCx)
	local meta = state.meta
	local dir = state.dir
	if meta == nil or dir == nil then
		return
	end
	local parts = model.parts(meta, state.sheet)
	state.part = model.clamp(state.part, 1, #parts)
	local part = parts[state.part]
	if part == nil then
		state.phase, state.error = "error", "文档没有可显示的内容"
		return
	end
	local ok, node, images = pcall(native.read_part, dir, part.file)
	if not ok then
		state.phase, state.error = "error", "读取渲染结果失败：" .. tostring(node)
		return
	end
	local pictures = images :: { { file: string, mime: string } }
	if #pictures > 0 then
		local by_file: { [string]: string } = {}
		for _, img in pictures do
			local full = dir .. "\\" .. string.gsub(img.file, "/", "\\")
			local blob = state.blobs[full]
			if blob == nil then
				local read_ok, bytes = pcall(tern.fs.read, full)
				if read_ok then
					blob = cx:blob(bytes, img.mime)
					state.blobs[full] = blob
				end
			end
			by_file[img.file] = blob
		end
		model.attach(node, by_file)
	end
	local p = node.p or {}
	node.p = p
	state.node_class = p.class or "opv"
	state.node_key = "s" .. state.sheet .. "-" .. part.file
	state.node = node
	state.grid = if meta.kind == "xlsx" then grid.index(node) else nil
	local word_part = meta.kind == "docx" and view.revision(state) ~= nil
	state.word = if word_part then word.index(node) else nil
	state.paragraph = nil
	if word_part then state.node_key ..= "-v" .. state.gen end
	table.clear(state.overlays)
	if (state.grid or state.word) and not view.conflict(state) then
		for _, change in state.journal.entries do repaint(state, change) end
	end
	if state.grid then
		local sel = state.sel
		if sel and sel.kind == "cell" and not grid.cell(state.grid, sel.r, sel.c) then state.sel = nil end
		grid.mark(state.grid :: grid.Index, state.sel, state.cross)
	end
	state.phase, state.error = "ready", nil
end

-- Whether `sheet` is one of the workbook's tabs.
local function is_tab(meta: model.Meta, sheet: number): boolean
	for _, i in model.tabs(meta) do
		if i == sheet then
			return true
		end
	end
	return false
end

-- Renders the file and shows the current part. While a reload runs, the old part stays up.
local function render(state: State, cx: BlockCx)
	if state.path == "" then
		state.phase, state.error = "error", "没有指定文件：从文件面板选择「Open with Office 预览」，或在终端运行 tern open 文件.docx"
		return
	end
	next_gen += 1
	local gen = next_gen
	state.gen = gen
	state.loading = true
	if state.phase ~= "ready" then
		state.phase = "render"
	end
	local launch_error = native.render(state.path, function(res, err)
		if gen ~= state.gen or not running(state, cx.pane) then
			return
		end
		state.loading = false
		if res == nil then
			state.phase, state.error = "error", err
		else
			state.dir, state.meta = res.dir, res.meta :: any
			local meta = state.meta :: model.Meta
			local rev = view.revision(state)
			if state.journal.revision ~= rev and state.journal.count == 0 then
				state.journal = editor.journal(nil)
				state.journal.revision = rev
			end
			if meta.kind ~= "xlsx" then
				state.sheet = 1
			elseif not is_tab(meta, state.sheet) then
				state.sheet, state.part = model.first_sheet(meta), 1
			end
			load_part(state, cx)
		end
		cx:render()
	end)
	if launch_error then
		state.loading = false
		state.phase, state.error = "error", launch_error
	end
end

local function go_part(state: State, cx: BlockCx, n: number): boolean
	local meta = state.meta
	if meta == nil or state.phase ~= "ready" then
		return false
	end
	local count = #model.parts(meta, state.sheet)
	local target = model.clamp(n, 1, count)
	if target == state.part then
		return false
	end
	state.part = target
	load_part(state, cx)
	return true
end

local function go_sheet(state: State, cx: BlockCx, sheet: number): boolean
	local meta = state.meta
	if meta == nil or state.phase ~= "ready" or meta.kind ~= "xlsx" or sheet == state.sheet or not is_tab(meta, sheet) then
		return false
	end
	state.sheet, state.part, state.sel = sheet, 1, nil
	load_part(state, cx)
	return true
end

-- Selects `sel` (nil clears) and re-marks the sheet.
local function choose(state: State, sel: grid.Sel?): boolean
	state.sel = sel
	local ix = state.grid
	if ix then
		grid.mark(ix, sel, state.cross)
	end
	return true
end

-- Moves the selection one cell; past the part's first / last row it continues in the
-- previous / next part, in the same column.
local function move(state: State, cx: BlockCx, dr: number, dc: number): boolean
	local ix = state.grid
	if ix == nil then
		return false
	end
	local nxt, edge = grid.move(ix, state.sel, dr, dc)
	if edge == 0 then
		return choose(state, nxt)
	end
	local cur = state.sel :: grid.Sel
	local active = grid.cell(ix, cur.r, cur.c)
	local last = if active then active.r2 else cur.r
	if not go_part(state, cx, state.part + edge) then
		return false
	end
	local nix = state.grid
	if nix == nil or #nix.rows == 0 then
		return true
	end
	-- Frozen rows repeat at the top of every part; continue below them going down.
	local row = nix.rows[#nix.rows]
	if edge > 0 then
		for _, r in nix.rows do
			if r > last then
				row = r
				break
			end
		end
	end
	local target = grid.cell(nix, row, cur.c) or grid.cell(nix, row, nix.cols[1])
	return choose(state, if target then { kind = "cell", r = target.r, c = target.c } else nil)
end

-- Copies the selected cell's text.
local function copy(state: State, cx: BlockCx): boolean
	local ix, sel = state.grid, state.sel
	if ix == nil or sel == nil or sel.kind ~= "cell" then
		return false
	end
	local cell = grid.cell(ix, sel.r, sel.c)
	if cell == nil then
		return false
	end
	cx:copy(grid.text(cell))
	cx:toast("success", "已复制 " .. grid.address(cell.r, cell.c))
	return true
end

local function toggle_cross(state: State): boolean
	state.cross = not state.cross
	pcall(tern.kv.set, CROSS_KEY, state.cross)
	return choose(state, state.sel)
end

local function zoom(state: State, dir: number): boolean
	local z = if dir == 0 then 100 else model.zoom_step(state.zoom, dir)
	if z == state.zoom then
		return false
	end
	state.zoom = z
	return true
end

local function editable(state: State): boolean
	return state.phase == "ready" and not state.loading and not state.saving
		and view.revision(state) ~= nil and not view.conflict(state)
end

local function new_field(state: State, text: string, multiline: boolean?): editor.Field
	state.field_seq += 1
	return editor.field("input" .. state.gen .. "-" .. state.field_seq, text, multiline)
end

-- Commit against the inspected address and baseline, never the current selection.
local function finish(state: State, cx: BlockCx): boolean
	local d = state.draft
	if not d then return true end
	if not d.field then
		-- An empty F2 inspection may be abandoned by a click. Don't lose typed input.
		if d.seed ~= nil or #d.queue > 0 then
			cx:toast("info", "正在读取原文，请稍候，或按 Esc 取消输入。")
			return false
		end
	else
		local text = d.field.text
		if d.target.paragraph == nil and text ~= d.original and string.sub(text, 1, 1) == "=" then
			cx:toast("error", "轻编辑不支持输入公式。请修改输入，或按 Esc 取消。")
			return false
		end
		local change = editor.change(d.target, d.original :: string, text)
		if editor.commit(state.journal, change) then repaint(state, change) end
	end
	state.draft = nil
	return true
end

local function history(state: State, redo: boolean): boolean
	if not editable(state) then return false end
	local change = editor.history(state.journal, redo)
	if not change then return false end
	repaint(state, change)
	return true
end

local handle_key: (State, Key, BlockCx) -> boolean

local function begin_edit(state: State, cx: BlockCx, seed: string?, clear: boolean?): boolean
	local rev = view.revision(state)
	if not editable(state) or not rev then return false end
	local target: editor.Target
	if state.paragraph then
		local p = state.paragraph
		target = { paragraph = p.offset, label = word.label(state.part, p) }
	else
		local ix, sel = state.grid, state.sel
		if not ix or not sel or sel.kind ~= "cell" then return false end
		local cell = grid.cell(ix, sel.r, sel.c)
		if not cell or (seed and not editor.single(seed, cx)) then return false end
		local sheet = ((state.meta :: model.Meta).sheets :: { model.Sheet })[state.sheet].name
		target = { sheet = sheet, row = cell.r, col = cell.c }
	end
	local d: editor.Draft = { target = target, seed = seed, queue = {}, original = nil, field = nil }
	state.draft = d
	local gen = state.gen
	local function inspected(raw: string?, err: string?)
		if state.draft ~= d or state.gen ~= gen or not running(state, cx.pane) then return end
		if raw == nil then
			state.draft = nil
			cx:toast("error", "无法编辑 " .. editor.address(target), err)
		else
			local pending = editor.get(state.journal, target)
			d.original = raw
			d.field = new_field(state, seed or (pending and pending.text) or raw, target.paragraph ~= nil)
			if clear then finish(state, cx) end
			-- Includes fast Enter/Tab, so following keys go to the right cell even if
			-- that starts a second asynchronous inspection.
			for _, k in d.queue do handle_key(state, k, cx) end
			table.clear(d.queue)
		end
		cx:render()
	end
	local launch_error = if target.paragraph ~= nil then native.inspect_word(state.path, rev, target.paragraph, inspected)
		else native.inspect(state.path, rev, target.sheet, target.row, target.col, inspected)
	if launch_error then
		state.draft = nil
		cx:toast("error", launch_error)
	end
	return true
end

local function save_file(state: State, cx: BlockCx, destination: string?): boolean
	local rev = view.revision(state)
	if not editable(state) or not rev or not finish(state, cx) then return false end
	if destination then
		local ext = "." .. (state.meta :: model.Meta).kind
		if not string.match(destination, "%S") or string.lower(string.sub(destination, -5)) ~= ext then
			cx:toast("error", "请输入新的 " .. ext .. " 文件路径；不会覆盖已有文件。")
			return true
		end
	elseif state.journal.count == 0 then
		cx:toast("info", "没有需要保存的更改。")
		return true
	end
	local gen = state.gen
	state.saving = true
	local save = if (state.meta :: model.Meta).kind == "docx" then native.save_word else native.save
	local launch_error = save(state.path, rev, destination, editor.payload(state.journal), function(ok, err)
		if state.gen ~= gen or not running(state, cx.pane) then return end
		state.saving = false
		if ok then
			if destination then state.path, state.name = destination, model.basename(destination) end
			state.journal, state.destination, state.review = editor.journal(nil), nil, nil
			state.phase, state.meta, state.grid, state.node = "render", nil, nil, nil
			state.word, state.paragraph = nil, nil
			table.clear(state.blobs)
			cx:toast("success", "已保存 " .. state.name)
			render(state, cx)
		else
			cx:toast("error", "保存失败，更改已保留", err)
		end
		cx:render()
	end)
	if launch_error then
		state.saving = false
		cx:toast("error", "保存失败，更改已保留", launch_error)
	end
	return true
end

local function save_as(state: State, cx: BlockCx): boolean
	if not editable(state) or not finish(state, cx) then return false end
	state.destination = new_field(state, string.sub(state.path, 1, -6) .. " - 副本." .. (state.meta :: model.Meta).kind)
	return true
end

local function review_action(state: State, act: string?, cx: BlockCx)
	local r = state.review
	if not r then return end
	if r.confirming then
		if act == "review-cancel-discard" or act == "review-close" then
			r.confirming = false
		elseif act == "review-confirm-discard" then
			state.journal = editor.journal(nil)
			state.journal.revision = view.revision(state)
			for _, change in r.items do repaint(state, change) end
			state.review = nil
			cx:toast("info", "已放弃全部修改，磁盘文件未变更。")
		end
	elseif act == "review-close" then state.review = nil
	elseif act == "review-next" then r.page = math.min(r.page + 1, math.ceil(#r.items / editor.PAGE))
	elseif act == "review-prev" then r.page = math.max(1, r.page - 1)
	elseif act == "review-discard" then r.confirming = true
	elseif act == "review-save" then save_file(state, cx, nil)
	end
end

-- Return nil only when a key belongs to the preview, not the active editor.
local function edit_key(state: State, k: Key, cx: BlockCx): boolean?
	local d, dest, name = state.draft, state.destination, k.name
	-- Desktop Tern reports its platform primary shortcut as `meta` even on Windows.
	local primary = (k.ctrl or k.meta) and not k.alt
	if state.saving then return false end
	if state.review then
		if name == "escape" then review_action(state, "review-close", cx)
		elseif not state.review.confirming and not k.alt and (name == "f12" or (primary and name == "s")) then
			if k.shift or name == "f12" then
				if save_as(state, cx) then state.review = nil end
			else save_file(state, cx, nil) end
		else return false end
		return true
	end
	if state.phase ~= "ready" then return nil end
	if (d or dest) and name == "escape" then
		state.draft, state.destination = nil, nil
		return true
	end
	if d and not d.field then
		table.insert(d.queue, k)
		return true
	end
	if dest then
		if name == "enter" or (primary and name == "s") then return save_file(state, cx, dest.text) end
		return editor.type_key(dest, k, cx)
	end
	if not view.revision(state) or view.conflict(state) then return nil end
	if (primary and name == "s") or (not k.alt and name == "f12") then
		if k.shift or name == "f12" then return save_as(state, cx) end
		return save_file(state, cx, nil)
	end
	if d and d.field then
		if d.target.paragraph ~= nil then
			if name == "enter" and not k.shift then return finish(state, cx) end
			return editor.type_key(d.field, k, cx)
		end
		if name == "enter" or name == "tab" then
			if finish(state, cx) then
				local delta = if k.shift then -1 else 1
				move(state, cx, if name == "enter" then delta else 0, if name == "tab" then delta else 0)
			end
			return true
		end
		return editor.type_key(d.field, k, cx)
	end
	if primary and (name == "z" or name == "y") then
		return history(state, name == "y" or k.shift == true)
	end
	if state.paragraph and name == "f2" and not k.ctrl and not k.meta and not k.alt then return begin_edit(state, cx, nil) end
	local sel = state.sel
	if not sel or sel.kind ~= "cell" or k.ctrl or k.meta or k.alt then return nil end
	if name == "f2" then return begin_edit(state, cx, nil) end
	if name == "delete" then return begin_edit(state, cx, "", true) end
	if name == "enter" or name == "tab" then
		local delta = if k.shift then -1 else 1
		return move(state, cx, if name == "enter" then delta else 0, if name == "tab" then delta else 0)
	end
	if k.text and k.text ~= "" and (name == "paste" or not string.find(k.text, "[%c]")) then
		return begin_edit(state, cx, k.text)
	end
	return nil
end

local doc: BlockDef<State> = {
	features = { "edit", "undo" },
	init = function(cx, args, saved)
		local path = (saved and saved.path) or args[1]
		local state: State = {
			path = path or "",
			name = if path then model.basename(path) else "Office 预览",
			phase = "render",
			error = nil,
			dir = nil,
			meta = nil,
			sheet = (saved and saved.sheet) or 0, -- 0: the workbook's active sheet
			part = (saved and saved.part) or 1,
			zoom = (saved and saved.zoom) or 100,
			outline = (saved and saved.outline) or false,
			node = nil,
			node_class = "opv",
			node_key = "p",
			blobs = {},
			gen = 0,
			grid = nil,
			sel = nil,
			word = nil, paragraph = nil,
			cross = select(2, pcall(tern.kv.get, CROSS_KEY)) == true,
			journal = editor.journal(saved and saved.journal),
			overlays = {}, draft = nil, destination = nil, field_seq = 0, focus_id = nil,
			saving = false, loading = false, review = nil,
		}
		panes[cx.pane] = state
		render(state, cx)
		return state
	end,

	title = function(state)
		return view.title(state)
	end,

	view = function(state, cx)
		local result = view.render(state)
		local f = view.field(state)
		local id = if f then editor.field_id(f) else nil
		if id ~= state.focus_id then
			state.focus_id = id
			cx:frame({ { "focus", id or tern.json.null } })
		end
		return result
	end,

	key = function(state, key, cx)
		local handled = edit_key(state, key, cx)
		if handled ~= nil then return handled end
		local name = key.name
		if (key.ctrl or key.meta) and not key.alt and not key.shift and name == "c" then
			return copy(state, cx)
		end
		if key.meta or key.ctrl then
			return false
		end
		local text = key.text
		-- Printable keys by what they type (shift+] is "}"), the rest by name.
		local ch = if type(text) == "string" and #text == 1 and string.byte(text) > 32 then text else name
		local meta = state.meta
		if state.grid and (name == "up" or name == "down" or name == "left" or name == "right") then
			local dr = if name == "down" then 1 elseif name == "up" then -1 else 0
			local dc = if name == "right" then 1 elseif name == "left" then -1 else 0
			return move(state, cx, dr, dc)
		elseif name == "escape" then
			if state.paragraph then
				word.mark(state.paragraph, nil)
				state.paragraph = nil
				return true
			end
			return if state.sel then choose(state, nil) else false
		elseif ch == "h" and state.grid then
			return toggle_cross(state)
		elseif ch == "y" then
			return copy(state, cx)
		end
		if ch == "r" then
			render(state, cx)
		elseif ch == "]" or ch == "n" or ch == "right" then
			return go_part(state, cx, state.part + 1)
		elseif ch == "[" or ch == "p" or ch == "left" then
			return go_part(state, cx, state.part - 1)
		elseif ch == "g" or ch == "home" then
			return go_part(state, cx, 1)
		elseif ch == "G" or ch == "end" then
			return go_part(state, cx, math.huge)
		elseif meta and (ch == "}" or (name == "tab" and not key.shift)) then
			return go_sheet(state, cx, model.step_sheet(meta, state.sheet, 1))
		elseif meta and (ch == "{" or (name == "tab" and key.shift)) then
			return go_sheet(state, cx, model.step_sheet(meta, state.sheet, -1))
		elseif ch == "+" or ch == "=" then
			return zoom(state, 1)
		elseif ch == "-" or ch == "_" then
			return zoom(state, -1)
		elseif ch == "0" then
			return zoom(state, 0)
		elseif ch == "o" and meta and meta.kind == "docx" then
			state.outline = not state.outline
		else
			return false
		end
		return true
	end,

	event = function(state, ev, cx)
		if state.saving then return end
		if state.review then
			if ev.ev == "action" then review_action(state, ev.act, cx) end
			return
		end
		local f = view.field(state)
		if ev.ev == "edit" or ev.ev == "focus" or ev.ev == "undo" then
			if f and ev.id == editor.field_id(f) then
				if ev.ev == "edit" then editor.native(f, ev, cx)
				elseif ev.ev == "undo" then editor.field_history(f, false)
				else cx:frame({ { "focus", ev.id } }) end
			end
			return
		end
		if ev.ev == "action" then
			if ev.act == "cancel" then
				state.draft, state.destination = nil, nil
				return
			elseif ev.act == "apply" then
				if state.destination then save_file(state, cx, state.destination.text) else finish(state, cx) end
				return
			end
		end
		if state.destination then return end
		if ev.ev == "select" and type(ev.item) == "string" then
			local i = tonumber(ev.item)
			if i and i ~= state.sheet and finish(state, cx) then
				go_sheet(state, cx, i)
			end
			return
		end
		if ev.ev ~= "action" then
			return
		end
		local act, value = ev.act, ev.value
		if act == "univer-import" then
			local source = office.path(state.path)
			if not source or not view.canImport(state) or state.draft or state.loading or state.importing or state.journal.count > 0 then return end
			state.importing = true
			local window = ev.window
			office.run({ op = "quick-import", workspace = office.folder(source), file = source }, function(result, err)
				if not running(state, cx.pane) then return end
				state.importing = false
				if result and type(result.file) == "string" and string.lower(result.file) == string.lower(source .. ".univer") then
					cx:open(result.file, if window then { window = window } else nil)
				else
					cx:toast("error", "未导入 Univer 草稿", err or "请检查工作区路径和引擎安装。")
				end
				cx:render()
			end)
			return
		end
		if act == "undo" or act == "redo" then
			if finish(state, cx) then history(state, act == "redo") end
			return
		elseif act == "save-file" then
			save_file(state, cx, nil)
			return
		elseif act == "save-as" then
			save_as(state, cx)
			return
		elseif act == "begin-edit" then
			if not state.draft then begin_edit(state, cx, nil) end
			return
		elseif act == "recover" and view.conflict(state) then
			cx:copy(tern.json.encode(editor.payload(state.journal), true))
			cx:toast("success", "已复制旧版本的更改。")
			return
		elseif act == "review" then
			if finish(state, cx) and state.journal.count > 0 then state.review = editor.review(state.journal) end
			return
		elseif act == "word-select" or act == "word-edit" then
			local ix, id = state.word, ev.id
			if not ix or not id or not editable(state) then return end
			local prefix = (if state.outline then "main.split." else "main.") .. state.node_key .. "."
			if string.sub(id, 1, #prefix) ~= prefix then return end
			local offset = string.match(id, "%.wp(%d+)$") or string.match(id, "%.wp(%d+)%.")
			local p = if offset then ix[tonumber(offset) :: number] else nil
			if not p or (state.draft and p == state.paragraph) or not finish(state, cx) then return end
			word.mark(state.paragraph, p)
			state.paragraph = p
			if act == "word-edit" then begin_edit(state, cx, nil) end
			return
		elseif act == "c" or act == "edit-cell" then
			local id = ev.id
			local prefix = "main." .. state.node_key .. "."
			if not state.grid or not id or string.sub(id, 1, #prefix) ~= prefix then return end
			local hit = grid.hit(id)
			if hit then
				local d = state.draft
				if d and d.target.paragraph == nil and hit.kind == "cell" and hit.r == d.target.row and hit.c == d.target.col then return end
				if not finish(state, cx) then return end
				choose(state, hit)
				if act == "edit-cell" then begin_edit(state, cx, nil) end
			end
			return
		elseif act == "cross" then
			toggle_cross(state)
			return
		end
		if not finish(state, cx) then return end
		if act == "prev" then
			go_part(state, cx, state.part - 1)
		elseif act == "next" then
			go_part(state, cx, state.part + 1)
		elseif act == "goto" then
			go_part(state, cx, tonumber(value) or state.part)
		elseif act == "zoom" then
			zoom(state, tonumber(value) or 0)
		elseif act == "outline" then
			state.outline = not state.outline
		elseif act == "reload" then
			render(state, cx)
		end
	end,

	save = function(state)
		return {
			path = state.path,
			sheet = state.sheet,
			part = state.part,
			zoom = state.zoom,
			outline = state.outline,
			journal = if state.journal.count > 0 or #state.journal.redo > 0 then state.journal else nil,
		}
	end,
}

handle_key = doc.key :: (State, Key, BlockCx) -> boolean
tern.block.define("doc", doc)
require("./lib/office-block").install()
