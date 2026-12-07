--!strict
local grid, handle = require("./grid"), require("./size_handle")
local M, W, H, WIDE = {}, "%f[^%s%z]w(%d+)%f[%s%z]", "%f[^%s%z]h(%d+)%f[%s%z]", "op-size-span"

local function units(head: any, pat: string, fb: number): number local n = string.match(head.p.class or "", pat); return if n then tonumber(n) :: number else fb end
function M.pixels(head: any, axis: string): number return if axis == "col" then units(head, W, 16) * 4 else units(head, H, 10) * 2 end
local function set_token(ix: any, node: any, pat: string, tok: string)
	local base, mk = grid.base_class(ix, node); local a, b = string.find(base, pat)
	if not a and pat == W then a, b = string.find(base, WIDE, 1, true) end
	if a and b then if string.sub(base, a, b) == tok then return end; base = string.sub(base, 1, a - 1) .. tok .. string.sub(base, b + 1)
	else base = if base == "" then tok else base .. " " .. tok end
	grid.set_base_class(ix, node, base, mk)
end
local function column_cells(ix: any, n: number, tok: string, prev: number)
	local i, rn, rows, merges = 1, ix.row_nodes, ix.rows, ix.merges
	while i <= #rn do
		local m = merges and merges[rows[i]] and merges[rows[i]][n]
		if m then
			if m.c == m.c2 then set_token(ix, m.node, W, tok)
			elseif ix.col_at[m.c] > prev then
				local tot = 0; for j = ix.col_at[m.c], ix.col_at[m.c2] do tot += units(ix.col_head[ix.cols[j]], W, 16) end
				set_token(ix, m.node, W, if tot <= 600 then "w" .. tot else WIDE)
			end
			i = ix.row_at[m.r2] + 1
		else local node = rn[i][n]; if node then set_token(ix, node, W, tok) end; i += 1 end
	end
end
local function row_cells(ix: any, n: number, tok: string)
	local ri = ix.row_at[n]; if not ri then return end
	local line, cols, mrow, j = ix.row_nodes[ri], ix.cols, ix.merges and ix.merges[n], 1
	while j <= #cols do
		local c = cols[j]; local m = mrow and mrow[c]
		if m then if m.r == m.r2 then set_token(ix, m.node, H, tok) end; j = ix.col_at[m.c2] + 1
		else local node = line[c]; if node then set_token(ix, node, H, tok) end; j += 1 end
	end
end
function M.apply(ix: any, sizes: any, axis: string, n: number)
	local col = axis == "col"; local head = (if col then ix.col_head else ix.row_head)[n]
	local px = head and (if col then sizes.cols else sizes.rows)[tostring(n)]; if not px then return end
	local tok = if col then "w" .. (px // 4) else "h" .. (px // 2)
	set_token(ix, head, if col then W else H, tok); handle.mount(head, axis, px)
	if col then column_cells(ix, n, tok, 0); grid.spill_column(ix, n) else row_cells(ix, n, tok) end
end
function M.mount(ix: any, sizes: any?)
	local changed: { number }? = nil
	for _, c in ix.cols do
		local head = ix.col_head[c]; local px = sizes and sizes.cols[tostring(c)]; local w = if px then px // 4 else units(head, W, 0)
		if px or w == 0 then if w == 0 then w = 16 end; set_token(ix, head, W, "w" .. w); changed = changed or {}; table.insert(changed :: any, c) end
		handle.mount(head, "col", w * 4)
	end
	if changed then local prev = 0; for _, c in changed do column_cells(ix, c, "w" .. units(ix.col_head[c], W, 16), prev); grid.spill_column(ix, c); prev = ix.col_at[c] end end
	for _, r in ix.rows do
		local head = ix.row_head[r]; local px = sizes and sizes.rows[tostring(r)]
		if px then local tok = "h" .. (px // 2); set_token(ix, head, H, tok); row_cells(ix, r, tok) end
		handle.mount(head, "row", px or M.pixels(head, "row"))
	end
end
return M
