--!strict
-- Office-like selection on a rendered sheet part: an index of the grid's cells by Excel row and
-- column (merged cells cover several), selecting a cell / row / column, moving with the arrows,
-- and marking the view with classes (office.css): `sel` the active cell, `sl` a selected row or
-- column, `hl` the crosshair over the active cell's row and column, `hh` their headers.
--
-- The renderer keys every cell `"<row>:<col>"`, column headers `h<col>` and row headers
-- `r<row>` (1-based Excel numbers) and spans merged cells with `gs<n>` / `gr<n>` classes.

local M = {}

export type Cell = { node: { [string]: any }, r: number, c: number, r2: number, c2: number }
export type Sel = { kind: string, r: number, c: number } -- kind: "cell" | "row" | "col"
export type Index = {
	rows: { number }, -- Excel row numbers in display order
	cols: { number }, -- Excel column numbers in display order
	row_at: { [number]: number }, -- row number → display index
	col_at: { [number]: number },
	at: { [number]: { [number]: Cell } }, -- visible Excel row → column → covering cell
	col_head: { [number]: { [string]: any } },
	row_head: { [number]: { [string]: any } },
	flow_rows: { [number]: boolean }, -- rows with text that can paint into neighbouring blanks
	marked: { [{ [string]: any }]: string | false }, -- marked node → its class before marking
}

local function find_grid(node: { [string]: any }): { [string]: any }?
	local p = node.p
	if p and type(p.class) == "string" and string.find(" " .. p.class .. " ", " xg ", 1, true) then
		return node
	end
	for _, c in node.c or {} do
		local g = find_grid(c)
		if g then
			return g
		end
	end
	return nil
end

local function span(class: string?, prefix: string): number
	if class == nil or not string.find(class, prefix, 1, true) then
		return 1
	end
	local n = string.match(" " .. class .. " ", " " .. prefix .. "(%d+) ")
	return if n then tonumber(n) :: number else 1
end

-- The index of a sheet part, or nil when the part has no grid (a docx part, a chart sheet).
function M.index(root: { [string]: any }): Index?
	local grid = find_grid(root)
	if grid == nil then
		return nil
	end
	local ix: Index = {
		rows = {},
		cols = {},
		row_at = {},
		col_at = {},
		at = {},
		col_head = {},
		row_head = {},
		flow_rows = {},
		marked = {},
	}
	local children = grid.c or {}
	-- Collect the visible axes first: a merged cell can reach a row header later in the part.
	for _, child in children do
		local key = child.p and child.p.key
		if type(key) == "string" then
			local axis, digits = string.match(key, "^([hr])(%d+)$")
			if axis then
				local n = tonumber(digits) :: number
				if axis == "h" then
					table.insert(ix.cols, n)
					ix.col_at[n] = #ix.cols
					ix.col_head[n] = child
				else
					table.insert(ix.rows, n)
					ix.row_at[n] = #ix.rows
					ix.row_head[n] = child
					ix.at[n] = {}
				end
			end
		end
	end
	for _, child in children do
		local p = child.p
		local key = p and p.key
		if type(key) ~= "string" then continue end
		local row, col = string.match(key, "^(%d+):(%d+)$")
		if not row then continue end
		local r, c = tonumber(row) :: number, tonumber(col) :: number
		local ri, ci = ix.row_at[r], ix.col_at[c]
		if not ri or not ci then continue end
		local rs, cs = span(p.class, "gr"), span(p.class, "gs")
		local end_i = math.min(ri + rs - 1, #ix.rows)
		local end_j = math.min(ci + cs - 1, #ix.cols)
		local cell: Cell = { node = child, r = r, c = c, r2 = ix.rows[end_i], c2 = ix.cols[end_j] }
		local flow = p.attrs and p.attrs["data-flow"]
		if flow == "text" or flow == "styled-text" then ix.flow_rows[r] = true end
		if rs == 1 and cs == 1 then
			ix.at[r][c] = cell
		else
			for i = ri, end_i do
				local line = ix.at[ix.rows[i]]
				for j = ci, end_j do
					line[ix.cols[j]] = cell
				end
			end
		end
	end
	return ix
end

-- The file renderer and the draft painter share a coordinate's text. Only the child span
-- may extend past its track; its extra width is the sum of contiguous, unstyled blank tracks.
-- Reading the current draft here also handles deleting an original blocker and undoing it.
local function flow_state(cell: Cell?): (boolean, boolean) -- accepts paint, emits paint
	if not cell or cell.r ~= cell.r2 or cell.c ~= cell.c2 then return false, false end
	local node = cell.node
	local p = node.p
	local flow = p.attrs and p.attrs["data-flow"]
	if flow == "fixed" then return false, false end
	local child = node.c and node.c[1]
	if child and child.p.key == "draft" then
		local filled = child.p.text ~= ""
		return not filled and flow ~= "styled" and flow ~= "styled-text", filled
	end
	return flow == nil and not p.text and not child, flow == "text" or flow == "styled-text"
end

local function update_paint(ix: Index, r: number, col_i: number)
	local line = ix.at[r]
	local node = line[ix.cols[col_i]].node
	local extra = 0
	for i = col_i + 1, #ix.cols do
		local c = ix.cols[i]
		if not flow_state(line[c]) then break end
		local width = string.match(ix.col_head[c].p.class, "%f[^%s%z]w(%d+)%f[%s%z]")
		extra += if width then tonumber(width) :: number else 16
	end
	local span = node.c and node.c[1]
	if not span then
		if extra == 0 then return end
		span = { k = "el", p = { tag = "span", text = node.p.text } }
		node.c, node.p.text = { span }, nil
	end
	local p = span.p
	local base = if p.key == "draft" then "op-dirty-value" else nil
	if extra == 0 then p.class = base; return end
	local cls = if base then base .. " xp" else "xp"
	local a, b, d = extra % 64, extra // 64 % 64, extra // 4096
	if a > 0 then cls ..= " xa" .. a end
	if b > 0 then cls ..= " xb" .. b end
	if d > 0 then cls ..= " xd" .. d end
	p.class = cls
end

local function update_left(ix: Index, r: number, col_i: number)
	local line = ix.at[r]
	for i = col_i - 1, 1, -1 do
		local blank, source = flow_state(line[ix.cols[i]])
		if source then update_paint(ix, r, i) end
		if not blank then break end
	end
end

-- A changed width matters only to the nearest source on the left of a receiving cell.
-- The source's own width and every row height are already handled by CSS.
function M.spill_column(ix: Index, c: number)
	local i = ix.col_at[c]
	if not i or i == 1 then return end
	for r in ix.flow_rows do
		if flow_state(ix.at[r][c]) then update_left(ix, r, i) end
	end
end

function M.spill_edit(ix: Index, r: number, c: number)
	local i = ix.col_at[c]
	local line = ix.at[r]
	if not i or not line then return end
	local _, source = flow_state(line[c])
	if source then
		ix.flow_rows[r] = true
		update_paint(ix, r, i)
	else
		local cell = line[c]
		local child = cell and cell.node.c and cell.node.c[1]
		if child and child.p.key == "draft" then child.p.class = "op-dirty-value" end
	end
	if ix.flow_rows[r] then update_left(ix, r, i) end
end

-- What a click on node `id` selects: its key after the last dot.
function M.hit(id: string): Sel?
	local key = string.match(id, "([^%.]+)$")
	if key == nil then
		return nil
	end
	local r, c = string.match(key, "^(%d+):(%d+)$")
	if r then
		return { kind = "cell", r = tonumber(r) :: number, c = tonumber(c) :: number }
	end
	local col = string.match(key, "^h(%d+)$")
	if col then
		return { kind = "col", r = 0, c = tonumber(col) :: number }
	end
	local row = string.match(key, "^r(%d+)$")
	if row then
		return { kind = "row", r = tonumber(row) :: number, c = 0 }
	end
	return nil
end

-- The cell covering Excel position (r, c) in this part.
function M.cell(ix: Index, r: number, c: number): Cell?
	local row = ix.at[r]
	return if row then row[c] else nil
end

local function add(ix: Index, node: { [string]: any }, class: string)
	if ix.marked[node] ~= nil then return end -- the same merge can intersect several marked lines
	local p = node.p or {}
	node.p = p
	ix.marked[node] = p.class or false
	p.class = if p.class and p.class ~= "" then p.class .. " " .. class else class
end

-- Puts back every class `mark` added.
function M.clear(ix: Index)
	for node, class in ix.marked do
		(node.p :: any).class = if class then class else nil
	end
	table.clear(ix.marked)
end

-- Marks the view for `sel`, with the crosshair over the active cell when `cross` is on.
function M.mark(ix: Index, sel: Sel?, cross: boolean)
	M.clear(ix)
	if sel == nil then
		return
	end
	if sel.kind == "cell" then
		local active = M.cell(ix, sel.r, sel.c)
		if active == nil then
			return
		end
		local r1, r2 = ix.row_at[active.r], ix.row_at[active.r2]
		local c1, c2 = ix.col_at[active.c], ix.col_at[active.c2]
		add(ix, active.node, "sel")
		for i = r1, r2 do
			local h = ix.row_head[ix.rows[i]]
			if h then
				add(ix, h, "hh")
			end
		end
		for j = c1, c2 do
			local h = ix.col_head[ix.cols[j]]
			if h then
				add(ix, h, "hh")
			end
		end
		if cross then
			for i, r in ix.rows do
				local row = ix.at[r]
				if i >= r1 and i <= r2 then
					for _, cell in row do add(ix, cell.node, "hl") end
				else
					for j = c1, c2 do
						local cell = row[ix.cols[j]]
						if cell then add(ix, cell.node, "hl") end
					end
				end
			end
		end
	elseif sel.kind == "row" then
		local h = ix.row_head[sel.r]
		if h then
			add(ix, h, "hh")
		end
		local row = ix.at[sel.r]
		if row then for _, cell in row do add(ix, cell.node, "sl") end end
	elseif sel.kind == "col" then
		local h = ix.col_head[sel.c]
		if h then
			add(ix, h, "hh")
		end
		for _, row in ix.at do
			local cell = row[sel.c]
			if cell then add(ix, cell.node, "sl") end
		end
	end
end

-- The selection one step from `sel` in direction (dr, dc), skipping over merged cells;
-- `edge` is -1 / 1 when the step leaves the part's first / last row, else 0.
function M.move(ix: Index, sel: Sel?, dr: number, dc: number): (Sel?, number)
	if #ix.rows == 0 or #ix.cols == 0 then
		return sel, 0
	end
	local cur = sel
	if cur == nil or cur.kind ~= "cell" or M.cell(ix, cur.r, cur.c) == nil then
		local r = if cur and cur.kind == "row" and ix.row_at[cur.r] then cur.r else ix.rows[1]
		local c = if cur and cur.kind == "col" and ix.col_at[cur.c] then cur.c else ix.cols[1]
		return { kind = "cell", r = r, c = c }, 0
	end
	local active = M.cell(ix, cur.r, cur.c) :: Cell
	local ri, ci = ix.row_at[cur.r], ix.col_at[cur.c]
	if dr > 0 then
		ri = ix.row_at[active.r2] + 1
	elseif dr < 0 then
		ri = ix.row_at[active.r] - 1
	end
	if dc > 0 then
		ci = ix.col_at[active.c2] + 1
	elseif dc < 0 then
		ci = ix.col_at[active.c] - 1
	end
	if ri < 1 then
		return cur, -1
	elseif ri > #ix.rows then
		return cur, 1
	end
	ci = math.clamp(ci, 1, #ix.cols)
	-- Landing inside a merged cell selects the whole merge (its top-left), as Excel does.
	local target = M.cell(ix, ix.rows[ri], ix.cols[ci])
	if target == nil then
		return cur, 0
	end
	return { kind = "cell", r = target.r, c = target.c }, 0
end

-- "F10" for column 6 row 10.
function M.address(r: number, c: number): string
	local s = ""
	local n = c
	while n > 0 do
		local m = (n - 1) % 26
		s = string.char(65 + m) .. s
		n = (n - 1 - m) // 26
	end
	return s .. tostring(r)
end

-- The text a cell shows (its tooltip when clipped, else its text and runs).
function M.text(cell: Cell): string
	local p = cell.node.p or {}
	if type(p.title) == "string" then
		return p.title
	end
	local out = { if type(p.text) == "string" then p.text else "" }
	local function walk(n: { [string]: any })
		for _, c in n.c or {} do
			local cp = c.p or {}
			if type(cp.text) == "string" then
				table.insert(out, cp.text)
			end
			walk(c)
		end
	end
	walk(cell.node)
	return table.concat(out)
end

return M
