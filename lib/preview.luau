--!strict
-- Page loading, navigation and hit coordinates for the visible document part.
local editor = require("./editor")
local grid = require("./grid")
local grid_size = require("./grid_size")
local model = require("./model")
local native = require("./native")
local pane = require("./pane")
local size_handle = require("./size_handle")
local word = require("./word")

type State = pane.State
local next_gen = 0

-- Keep at most one inactive part per pane. Serialized size is an admission
-- limit, not a claim about the decoded tree's heap size.
local MAX_RETAINED_PART_BYTES = 1024 * 1024

local function paint(view: pane.PartView, journal: editor.Journal, change: editor.Change)
	if change.paragraph ~= nil then
		local p = view.word and view.word[change.paragraph]
		if p then editor.paint(p.node, view.overlays, journal, change) end
	elseif view.grid and view.sheet == change.sheet then
		local cell = grid.cell(view.grid, change.row, change.col)
		if cell and cell.r == change.row and cell.c == change.col then
			editor.paint(cell.node, view.overlays, journal, change)
			grid.spill_edit(view.grid, cell.r, cell.c)
		end
	end
end

local function repaint(state: State, change: editor.Change)
	-- Undo, discard and edits to frozen rows can affect the inactive part too.
	if state.visible then paint(state.visible, state.journal, change) end
	if state.previous then paint(state.previous, state.journal, change) end
end

local function read_view(state: State, cx: BlockCx, dir: string, meta: model.Meta, part: model.Part): (pane.PartView?, string?)
	local ok, node, images, size = pcall(native.read_part, dir, part.file)
	if not ok then return nil, "读取渲染结果失败：" .. tostring(node) end
	local reusable = size <= MAX_RETAINED_PART_BYTES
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
				else
					reusable = false -- a later visit should retry the missing picture
				end
			end
			by_file[img.file] = blob
		end
		model.attach(node, by_file)
	end
	local ix = if meta.kind == "xlsx" then grid.index(node) else nil
	local sheet = meta.sheets and meta.sheets[state.sheet]
	if ix and sheet then
		grid_size.mount(ix, if state.layout then state.layout.sheets[sheet.name] else nil)
	end
	local view: pane.PartView = {
		part = part, node = node, class = (node.p and node.p.class) or "opv",
		sheet = if sheet then sheet.name else nil, grid = ix,
		word = if meta.kind == "docx" and pane.revision(state) ~= nil then word.index(node) else nil,
		overlays = {}, reusable = reusable,
	}
	if (view.grid or view.word) and state.journal.count > 0 and not pane.conflict(state) then
		for _, change in state.journal.entries do paint(view, state.journal, change) end
	end
	return view, nil
end

local function load_part(state: State, cx: BlockCx)
	state.heading = nil
	local meta, dir = state.meta, state.dir
	if not meta or not dir then return end
	local parts = model.parts(meta, state.sheet)
	state.part = model.clamp(state.part, 1, #parts)
	local part = parts[state.part]
	if not part then
		state.phase, state.error = "error", "文档没有可显示的内容"
		return
	end
	local view = if state.previous and state.previous.part == part then state.previous else nil
	state.previous = nil
	if not view then
		local fresh, err = read_view(state, cx, dir, meta, part)
		if not fresh then state.phase, state.error = "error", err; return end
		view = fresh
	end
	local old = state.visible
	if old and old.reusable then
		word.mark(state.paragraph, nil)
		state.previous = old
	end
	state.visible, state.paragraph = view, nil
	state.node_key = "s" .. state.sheet .. "-" .. part.file
	if view.word or view.grid then state.node_key ..= "-v" .. state.gen end
	if view.grid then
		local sel = state.sel
		if sel and sel.kind == "cell" and not grid.cell(view.grid, sel.r, sel.c) then state.sel = nil end
		grid.mark(view.grid, state.sel, state.cross)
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
local function render(state: State, cx: BlockCx, reset_word_zoom: boolean?)
	if state.path == "" then
		state.phase, state.error = "error", "没有指定文件：从文件面板选择「Open with Office 预览」，或在终端运行 tern open 文件.docx"
		return
	end
	next_gen += 1
	local gen = next_gen
	state.gen = gen
	state.loading = true
	state.heading = nil
	if state.phase ~= "ready" then
		state.phase = "render"
	end
	local launch_error = native.render(state.path, function(res, err)
		if gen ~= state.gen or not pane.running(state, cx.pane) then
			return
		end
		state.loading = false
		if res == nil then
			state.phase, state.error = "error", err
		else
			if state.dir ~= res.dir or (state.meta and state.meta.revision ~= res.meta.revision) then
				table.clear(state.blobs)
			end
			state.visible, state.previous = nil, nil -- even a same-directory reload must read fresh trees
			state.dir, state.meta = res.dir, res.meta :: any
			state.locate_heading, state.outline_panel, state.outline_active = nil, nil, nil
			local meta = state.meta :: model.Meta
			local layout = state.layout
			if layout then
				local source = meta.revision or res.dir
				if meta.kind ~= "xlsx" or (layout.source and layout.source ~= source) then state.layout = nil
				else layout.source = source end
			end
			if reset_word_zoom and meta.kind == "docx" then state.zoom = 100 end
			local rev = pane.revision(state)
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

local function document_prefix(state: State): string
	return "main." .. state.node_key .. "."
end

-- A native split sends its final shares on release. Update the other resident
-- part too: column widths and repeated frozen rows belong to the whole sheet.
local function resize_axis(state: State, ev: UiEvent)
	local view, id = state.visible, ev.id
	if state.phase ~= "ready" or state.loading or not view or not view.grid or not view.sheet or not id then return end
	local prefix = document_prefix(state)
	if string.find(id, prefix, 1, true) ~= 1 then return end
	local kind, digits = string.match(id, "%.([hr])(%d+)%.size$")
	if not kind then return end
	local n = tonumber(digits) :: number
	local col = kind == "h"
	local head = if col then view.grid.col_head[n] else view.grid.row_head[n]
	if not head then return end
	local axis = if col then "col" else "row"
	local current = grid_size.pixels(head, axis)
	local px = size_handle.pixels(axis, ev.value, current)
	-- Compare against the drawn track, including its workbook default. A drag
	-- inside one size step must not create a persisted override or walk either part.
	if not px or px == current then return end
	local layout = state.layout
	if not layout then
		layout = { source = (state.meta :: model.Meta).revision or state.dir, sheets = {} }
		state.layout = layout
	end
	local sizes = layout.sheets[view.sheet]
	if not sizes then sizes = { cols = {}, rows = {} }; layout.sheets[view.sheet] = sizes end
	local values = if col then sizes.cols else sizes.rows
	values[digits] = px
	grid_size.apply(view.grid, sizes, axis, n)
	local previous = state.previous
	if previous and previous.grid and previous.sheet == view.sheet then
		grid_size.apply(previous.grid, sizes, axis, n)
	end
end

local function go_heading(state: State, cx: BlockCx, index: number?)
	local outline = state.meta and state.meta.outline
	local h = index and outline and outline[index]
	if not index or not outline or not h or state.phase ~= "ready" then return end
	go_part(state, cx, h.part + 1)
	if state.phase ~= "ready" or not state.visible then return end
	local locate = state.locate_heading
	if not locate then locate = model.heading_locator(outline); state.locate_heading = locate end
	local path = locate(state.visible.node, index)
	if not path then return end
	word.mark(state.paragraph, nil)
	state.paragraph, state.heading = nil, index
	-- Tern sends queued cx requests after the handler's view diff. Even a newly
	-- loaded part exists when this frame reaches the window.
	cx:frame({ { "reveal", document_prefix(state) .. path, "start" } })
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
	local ix = state.visible and state.visible.grid
	if ix then
		grid.mark(ix, sel, state.cross)
	end
	return true
end

-- Moves the selection one cell; past the part's first / last row it continues in the
-- previous / next part, in the same column.
local function move(state: State, cx: BlockCx, dr: number, dc: number): boolean
	local ix = state.visible and state.visible.grid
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
	local nix = state.visible and state.visible.grid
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
	local ix, sel = state.visible and state.visible.grid, state.sel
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
	pcall(tern.kv.set, pane.CROSS_KEY, state.cross)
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

local function key(state: State, key: Key, cx: BlockCx): boolean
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
	local ix = state.visible and state.visible.grid
	if ix and (name == "up" or name == "down" or name == "left" or name == "right") then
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
	elseif ch == "h" and ix then
		return toggle_cross(state)
	elseif ch == "y" then
		return copy(state, cx)
	end
	if ch == "r" then
		render(state, cx, true)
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
end

local function action(state: State, ev: UiEvent, cx: BlockCx)
	local act, value = ev.act, ev.value
	if act == "prev" then
		go_part(state, cx, state.part - 1)
	elseif act == "next" then
		go_part(state, cx, state.part + 1)
	elseif act == "heading" then
		go_heading(state, cx, tonumber(value))
	elseif act == "zoom" then
		zoom(state, tonumber(value) or 0)
	elseif act == "outline" then
		state.outline = not state.outline
	elseif act == "reload" then
		render(state, cx, true)
	end
end

return {
	render = render, repaint = repaint, key = key, action = action,
	go_sheet = go_sheet, choose = choose, move = move, toggle_cross = toggle_cross,
	document_prefix = document_prefix, resize_axis = resize_axis,
}
