--!strict
local M = {}
local memo_n, memo_sel, memo_hl, memo_sl, memo_hh, no_span, w_cache = 0, {}, {}, {}, {}, {}, {}

local function add_memo(cache: { [string]: string }, base: string?, suffix: string): string
	if not base or base == "" then return suffix end
	local out = base .. " " .. suffix
	if memo_n < 1024 then cache[base] = out; memo_n += 1 end
	return out
end
local function find_grid(node: any): any
	local cls = node.p and node.p.class
	if type(cls) == "string" and (cls == "xg" or string.find(" " .. cls .. " ", " xg ", 1, true)) then return node end
	if node.c then for i = 1, #node.c do local g = find_grid(node.c[i]); if g then return g end end end
	return nil
end
local function span(cls: string?, prefix: string): number
	if not cls or not string.find(cls, prefix, 1, true) then return 1 end
	local n = string.match(" " .. cls .. " ", " " .. prefix .. "(%d+) ")
	return if n then tonumber(n) :: number else 1
end
local function parse_uint(s: string, from: number, len: number): number?
	if from > len then return nil end
	local n = 0
	for i = from, len do local d = string.byte(s, i) - 48; if d < 0 or d > 9 then return nil end; n = n * 10 + d end
	return n
end

function M.index(root: any): any?
	local grid = find_grid(root); if not grid then return nil end
	local rows, cols, row_at, col_at, col_head, row_head, flow_rows, row_nodes = {}, {}, {}, {}, {}, {}, {}, {}
	local nr, nc, dense, has_merges, cur_r, cur_raw, deferred = 0, 0, true, false, nil, nil, nil
	local children, sbyte, sfind = grid.c or {}, string.byte, string.find
	for idx = 1, #children do
		local child = children[idx]; local p = child.p; local key = p and p.key
		if type(key) ~= "string" or #key == 0 then continue end
		local len, b1 = #key, sbyte(key, 1)
		if b1 >= 48 and b1 <= 57 then
			local r, sep = b1 - 48, 0
			for i = 2, len do
				local b = sbyte(key, i)
				if b == 58 then sep = i; break elseif b < 48 or b > 57 then sep = -1; break end
				r = r * 10 + (b - 48)
			end
			if sep <= 1 or sep >= len then continue end
			local c, ok = 0, true
			for i = sep + 1, len do local d = sbyte(key, i) - 48; if d < 0 or d > 9 then ok = false; break end; c = c * 10 + d end
			if not ok then continue end
			local cls = p.class
			local plain = cls == nil or no_span[cls]
			if not plain and not sfind(cls, "g", 1, true) then
				if memo_n < 1024 then no_span[cls] = true; memo_n += 1 end
				plain = true
			end
			if plain and r == cur_r and col_at[c] then
				(cur_raw :: any)[c] = child
				local fl = p.attrs and p.attrs["data-flow"]
				if fl == "text" or fl == "styled-text" then flow_rows[r] = true end
			else deferred = deferred or {}; table.insert(deferred :: any, { child, r, c }) end
		elseif b1 == 104 then
			local n = parse_uint(key, 2, len)
			if n then nc += 1; cols[nc], col_at[n], col_head[n] = n, nc, child; if n ~= nc then dense = false end end
		elseif b1 == 114 then
			local n = parse_uint(key, 2, len)
			if n then nr += 1; local line = table.create(nc); rows[nr], row_at[n], row_head[n], row_nodes[nr], cur_r, cur_raw = n, nr, child, line, n, line end
		end
	end
	local merges: any = nil
	if deferred then
		for k = 1, #deferred do
			local child, r, c = deferred[k][1], deferred[k][2], deferred[k][3]
			local ri, ci = row_at[r], col_at[c]; if not ri or not ci then continue end
			local p = child.p; local rs, cs = span(p.class, "gr"), span(p.class, "gs")
			local ei, ej = math.min(ri + rs - 1, nr), math.min(ci + cs - 1, nc)
			local fl = p.attrs and p.attrs["data-flow"]
			if fl == "text" or fl == "styled-text" then flow_rows[r] = true end
			if rs == 1 and cs == 1 then row_nodes[ri][c] = child
			else
				has_merges = true; merges = merges or {}
				local cell = { node = child, r = r, c = c, r2 = rows[ei], c2 = cols[ej] }
				for i = ri, ei do
					local rn = rows[i]; local mr = merges[rn] or {}; merges[rn] = mr
					for j = ci, ej do local cn = cols[j]; row_nodes[i][cn], mr[cn] = child, cell end
				end
			end
		end
	end
	local at = setmetatable({}, { __index = function(self, r)
		local ri = row_at[r]; if not ri then return nil end
		local raw, mrow = row_nodes[ri], merges and merges[r]
		local proxy = setmetatable({}, { __index = function(rt, c)
			local m = mrow and mrow[c]; if m then return m end
			local node = raw[c]; if not node then return nil end
			local cell = { node = node, r = r, c = c, r2 = r, c2 = c }; rawset(rt, c, cell); return cell
		end })
		rawset(self, r, proxy); return proxy
	end })
	local cap = nr + nc + 4
	return {
		rows = rows, cols = cols, row_at = row_at, col_at = col_at, at = at, col_head = col_head, row_head = row_head,
		flow_rows = flow_rows, marked = {}, row_nodes = row_nodes, dense_cols = dense, has_merges = has_merges, merges = merges,
		m_nodes = table.create(cap), m_props = table.create(cap), m_orig = table.create(cap), m_n = 0, m_hash = false, m_idx = nil,
	}
end

local function col_w(head: any): number
	local cls = head.p.class; if not cls then return 16 end
	local w = w_cache[cls]; if w then return w end
	local m = string.match(cls, "%f[^%s%z]w(%d+)%f[%s%z]")
	w = if m then tonumber(m) :: number else 16
	if memo_n < 1024 then w_cache[cls] = w; memo_n += 1 end; return w
end
local function flow_state(ix: any, r: number, c: number, ri: number): (boolean, boolean)
	if ix.merges and ix.merges[r] and ix.merges[r][c] then return false, false end
	local node = ix.row_nodes[ri][c]; if not node then return false, false end
	local p = node.p; local fl = p.attrs and p.attrs["data-flow"]; if fl == "fixed" then return false, false end
	local ch = node.c and node.c[1]
	if ch and ch.p.key == "draft" then local f = ch.p.text ~= ""; return not f and fl ~= "styled" and fl ~= "styled-text", f end
	return fl == nil and not p.text and not ch, fl == "text" or fl == "styled-text"
end
local function update_paint(ix: any, r: number, ri: number, col_i: number)
	local cols, extra = ix.cols, 0; local node = ix.row_nodes[ri][cols[col_i]]
	for i = col_i + 1, #cols do local c = cols[i]; if not flow_state(ix, r, c, ri) then break end; extra += col_w(ix.col_head[c]) end
	local sp = node.c and node.c[1]
	if not sp then if extra == 0 then return end; sp = { k = "el", p = { tag = "span", text = node.p.text } }; node.c, node.p.text = { sp }, nil end
	local p = sp.p; local base = if p.key == "draft" then "op-dirty-value" else nil
	if extra == 0 then p.class = base; return end
	local a, b, d = extra % 64, extra // 64 % 64, extra // 4096
	p.class = (if base then base .. " xp" else "xp") .. (if a > 0 then " xa" .. a else "") .. (if b > 0 then " xb" .. b else "") .. (if d > 0 then " xd" .. d else "")
end
local function update_left(ix: any, r: number, ri: number, col_i: number)
	for i = col_i - 1, 1, -1 do local blank, src = flow_state(ix, r, ix.cols[i], ri); if src then update_paint(ix, r, ri, i) end; if not blank then break end end
end
function M.spill_column(ix: any, c: number)
	local i = ix.col_at[c]; if not i or i == 1 then return end
	for r in ix.flow_rows do local ri = ix.row_at[r]; if ri and flow_state(ix, r, c, ri) then update_left(ix, r, ri, i) end end
end
function M.spill_edit(ix: any, r: number, c: number)
	local i, ri = ix.col_at[c], ix.row_at[r]; if not i or not ri then return end
	local _, src = flow_state(ix, r, c, ri)
	if src then ix.flow_rows[r] = true; update_paint(ix, r, ri, i)
	else local ch = ix.row_nodes[ri][c] and ix.row_nodes[ri][c].c and ix.row_nodes[ri][c].c[1]; if ch and ch.p.key == "draft" then ch.p.class = "op-dirty-value" end end
	if ix.flow_rows[r] then update_left(ix, r, ri, i) end
end
function M.hit(id: string): any?
	local key = string.match(id, "([^%.]+)$"); if not key then return nil end
	local r, c = string.match(key, "^(%d+):(%d+)$"); if r then return { kind = "cell", r = tonumber(r) :: number, c = tonumber(c) :: number } end
	local n = string.match(key, "^h(%d+)$"); if n then return { kind = "col", r = 0, c = tonumber(n) :: number } end
	n = string.match(key, "^r(%d+)$"); return if n then { kind = "row", r = tonumber(n) :: number, c = 0 } else nil
end
function M.cell(ix: any, r: number, c: number): any?
	local m = ix.merges and ix.merges[r] and ix.merges[r][c]; if m then return m end
	local ri = ix.row_at[r]; local node = ri and ix.row_nodes[ri][c]
	return if node then { node = node, r = r, c = c, r2 = r, c2 = c } else nil
end
function M.base_class(ix: any, node: any): (string, number?)
	if ix.m_n > 0 then
		local idx = ix.m_idx; if not idx then idx = {}; for k = 1, ix.m_n do idx[ix.m_nodes[k]] = k end; ix.m_idx = idx end
		local k = idx[node]; if k then return (ix.m_orig[k] or "") :: string, k end
	end
	return node.p.class or "", nil
end
function M.set_base_class(ix: any, node: any, base: string, k: number?)
	if k then ix.m_orig[k] = base; if ix.m_hash then ix.marked[node] = base end; node.p.class = base .. " " .. (string.match(node.p.class, "%S+$") :: string)
	else node.p.class = base end
end
local function add_dedup(ix: any, node: any, cache: { [string]: string }, cls: string)
	if ix.marked[node] ~= nil then return end
	local p = node.p or {}; node.p = p; local orig = p.class; local n = ix.m_n + 1
	ix.m_n, ix.m_nodes[n], ix.m_props[n], ix.m_orig[n], ix.marked[node] = n, node, p, orig or false, orig or false
	p.class = (orig and cache[orig]) or add_memo(cache, orig, cls)
end
function M.clear(ix: any)
	local n = ix.m_n; if n == 0 then return end
	local props, orig = ix.m_props, ix.m_orig
	for k = 1, n do local c = orig[k]; props[k].class = if c then c else nil end
	ix.m_n, ix.m_idx = 0, nil; if ix.m_hash then table.clear(ix.marked); ix.m_hash = false end
end
function M.mark(ix: any, sel: any?, cross: boolean)
	M.clear(ix); if not sel then return end
	local kind = sel.kind
	if not ix.has_merges then
		local nodes, props, orig, n, rn = ix.m_nodes, ix.m_props, ix.m_orig, 0, ix.row_nodes
		if kind == "cell" then
			local r1 = ix.row_at[sel.r]; local row = r1 and rn[r1]; local active = row and row[sel.c]; if not active then return end
			local ap = active.p; local c0 = ap.class; n = 1; nodes[1], props[1], orig[1], ap.class = active, ap, c0 or false, (c0 and memo_sel[c0]) or add_memo(memo_sel, c0, "sel")
			local rh, ch = ix.row_head[sel.r], ix.col_head[sel.c]
			if rh then local rp = rh.p; local rc = rp.class; n += 1; nodes[n], props[n], orig[n], rp.class = rh, rp, rc or false, (rc and memo_hh[rc]) or add_memo(memo_hh, rc, "hh") end
			if ch then local cp = ch.p; local cc = cp.class; n += 1; nodes[n], props[n], orig[n], cp.class = ch, cp, cc or false, (cc and memo_hh[cc]) or add_memo(memo_hh, cc, "hh") end
			if cross then
				local cols, nc, nr, c, hl, dense = ix.cols, #ix.cols, #rn, sel.c, memo_hl, ix.dense_cols
				for j = 1, nc do local cj = if dense then j else cols[j]; local node = row[cj]; if node and cj ~= c then local np = node.p; local bc = np.class; n += 1; nodes[n], props[n], orig[n], np.class = node, np, bc or false, (bc and hl[bc]) or add_memo(hl, bc, "hl") end end
				for i = 1, r1 - 1 do local node = rn[i][c]; if node then local np = node.p; local bc = np.class; n += 1; nodes[n], props[n], orig[n], np.class = node, np, bc or false, (bc and hl[bc]) or add_memo(hl, bc, "hl") end end
				for i = r1 + 1, nr do local node = rn[i][c]; if node then local np = node.p; local bc = np.class; n += 1; nodes[n], props[n], orig[n], np.class = node, np, bc or false, (bc and hl[bc]) or add_memo(hl, bc, "hl") end end
			end
		elseif kind == "row" then
			local rh = ix.row_head[sel.r]; if rh then local rp = rh.p; local rc = rp.class; n = 1; nodes[1], props[1], orig[1], rp.class = rh, rp, rc or false, (rc and memo_hh[rc]) or add_memo(memo_hh, rc, "hh") end
			local ri = ix.row_at[sel.r]; local row = ri and rn[ri]
			if row then
				local cols, nc, sl, dense = ix.cols, #ix.cols, memo_sl, ix.dense_cols
				for j = 1, nc do local node = row[if dense then j else cols[j]]; if node then local np = node.p; local bc = np.class; n += 1; nodes[n], props[n], orig[n], np.class = node, np, bc or false, (bc and sl[bc]) or add_memo(sl, bc, "sl") end end
			end
		elseif kind == "col" then
			local ch = ix.col_head[sel.c]; if ch then local cp = ch.p; local cc = cp.class; n = 1; nodes[1], props[1], orig[1], cp.class = ch, cp, cc or false, (cc and memo_hh[cc]) or add_memo(memo_hh, cc, "hh") end
			local c, sl = sel.c, memo_sl
			for i = 1, #rn do local node = rn[i][c]; if node then local np = node.p; local bc = np.class; n += 1; nodes[n], props[n], orig[n], np.class = node, np, bc or false, (bc and sl[bc]) or add_memo(sl, bc, "sl") end end
		end
		ix.m_n = n; return
	end
	ix.m_hash = true
	if kind == "cell" then
		local active = M.cell(ix, sel.r, sel.c); if not active then ix.m_hash = false; return end
		local r1, r2, c1, c2 = ix.row_at[active.r], ix.row_at[active.r2], ix.col_at[active.c], ix.col_at[active.c2]
		add_dedup(ix, active.node, memo_sel, "sel")
		for i = r1, r2 do local h = ix.row_head[ix.rows[i]]; if h then add_dedup(ix, h, memo_hh, "hh") end end
		for j = c1, c2 do local h = ix.col_head[ix.cols[j]]; if h then add_dedup(ix, h, memo_hh, "hh") end end
		if cross then
			for i = 1, #ix.row_nodes do
				local row = ix.row_nodes[i]
				if i >= r1 and i <= r2 then for _, node in row do add_dedup(ix, node, memo_hl, "hl") end
				else for j = c1, c2 do local node = row[ix.cols[j]]; if node then add_dedup(ix, node, memo_hl, "hl") end end end
			end
		end
	elseif kind == "row" then
		local h = ix.row_head[sel.r]; if h then add_dedup(ix, h, memo_hh, "hh") end
		local ri = ix.row_at[sel.r]; if ri then for _, node in ix.row_nodes[ri] do add_dedup(ix, node, memo_sl, "sl") end end
	elseif kind == "col" then
		local h = ix.col_head[sel.c]; if h then add_dedup(ix, h, memo_hh, "hh") end
		for i = 1, #ix.row_nodes do local node = ix.row_nodes[i][sel.c]; if node then add_dedup(ix, node, memo_sl, "sl") end end
	end
end
function M.move(ix: any, sel: any?, dr: number, dc: number): (any?, number)
	if #ix.rows == 0 or #ix.cols == 0 then return sel, 0 end
	if not sel or sel.kind ~= "cell" or not M.cell(ix, sel.r, sel.c) then
		return { kind = "cell", r = if sel and sel.kind == "row" and ix.row_at[sel.r] then sel.r else ix.rows[1], c = if sel and sel.kind == "col" and ix.col_at[sel.c] then sel.c else ix.cols[1] }, 0
	end
	local a = M.cell(ix, sel.r, sel.c)
	local ri = if dr ~= 0 then ix.row_at[if dr > 0 then a.r2 else a.r] + (if dr > 0 then 1 else -1) else ix.row_at[sel.r]
	local ci = if dc ~= 0 then ix.col_at[if dc > 0 then a.c2 else a.c] + (if dc > 0 then 1 else -1) else ix.col_at[sel.c]
	if ri < 1 then return sel, -1 elseif ri > #ix.rows then return sel, 1 end
	local t = M.cell(ix, ix.rows[ri], ix.cols[math.clamp(ci, 1, #ix.cols)])
	return if t then { kind = "cell", r = t.r, c = t.c } else sel, 0
end
function M.address(r: number, c: number): string
	local s, n = "", c; while n > 0 do local m = (n - 1) % 26; s = string.char(65 + m) .. s; n = (n - 1 - m) // 26 end; return s .. tostring(r)
end
function M.text(cell: any): string
	local p = cell.node.p or {}; if type(p.title) == "string" then return p.title end
	if not cell.node.c then return if type(p.text) == "string" then p.text else "" end
	local out = { if type(p.text) == "string" then p.text else "" }
	local function walk(ch: { any }) for i = 1, #ch do local n = ch[i]; if n.p and type(n.p.text) == "string" then table.insert(out, n.p.text) end; if n.c then walk(n.c) end end end
	walk(cell.node.c); return table.concat(out)
end
return M
