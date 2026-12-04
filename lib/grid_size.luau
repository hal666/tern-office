--!strict
-- Pane-local sizing of the native sheet grid (both XLSX and BIFF XLS use the same renderer).
local grid = require("./grid")
local handle = require("./size_handle")

local M = {}
export type Sizes = { cols: { [string]: number }, rows: { [string]: number } } -- Excel numbers as JSON object keys; values in px

type Node = { [string]: any }
-- Match a whole class, including at either end, without copying a padded class string.
local W = "%f[^%s%z]w(%d+)%f[%s%z]"
local H = "%f[^%s%z]h(%d+)%f[%s%z]"
local WIDE = "op-size-span" -- stretch to the tracks when their sum exceeds the largest native width class

local function units(head: Node, pattern: string, fallback: number): number
	local n = string.match(head.p.class or "", pattern)
	return if n then tonumber(n) :: number else fallback
end

function M.pixels(head: Node, axis: string): number
	return if axis == "col" then units(head, W, 16) * 4 else units(head, H, 10) * 2
end

-- grid.mark appends one class and saves its previous base. Update that base too, so the
-- active highlight survives a drag and clearing it later doesn't undo the new dimension.
local function set_token(ix: grid.Index, node: Node, pattern: string, token: string)
	local marked = ix.marked[node]
	local base: string = if marked == nil then node.p.class or "" else marked or ""
	local a, b = string.find(base, pattern)
	if not a and pattern == W then
		a, b = string.find(base, WIDE, 1, true)
	end
	if a and b then
		if string.sub(base, a, b) == token then return end
		base = string.sub(base, 1, a - 1) .. token .. string.sub(base, b + 1)
	else
		base = if base == "" then token else base .. " " .. token
	end
	if marked ~= nil then
		ix.marked[node] = base
		node.p.class = base .. " " .. (string.match(node.p.class, "%S+$") :: string)
	else
		node.p.class = base
	end
end

-- Only look at this column's covering cells; skip straight over vertical merges. During
-- mount, a merge that touched the previous overridden column already has its final width.
local function column_cells(ix: grid.Index, n: number, token: string, previous: number)
	local i = 1
	while i <= #ix.rows do
		local cell = ix.at[ix.rows[i]][n]
		if not cell then i += 1; continue end
		if cell.c == cell.c2 then
			set_token(ix, cell.node, W, token)
		else
			local first = ix.col_at[cell.c]
			if first > previous then
				local total = 0
				for j = first, ix.col_at[cell.c2] do
					total += units(ix.col_head[ix.cols[j]], W, 16)
				end
				set_token(ix, cell.node, W, if total <= 600 then "w" .. total else WIDE)
			end
		end
		i = ix.row_at[cell.r2] + 1
	end
end

local function row_cells(ix: grid.Index, n: number, token: string)
	local line = ix.at[n]
	local j = 1
	while j <= #ix.cols do
		local cell = line[ix.cols[j]]
		if not cell then j += 1; continue end
		-- grN has height:auto: the cell stretches to the *sum* of its row tracks, not
		-- the dragged row's height. Even a merge wider than this part is visited once.
		if cell.r == cell.r2 then set_token(ix, cell.node, H, token) end
		j = ix.col_at[cell.c2] + 1
	end
end

function M.apply(ix: grid.Index, sizes: Sizes, axis: string, n: number)
	local col = axis == "col"
	local head = (if col then ix.col_head else ix.row_head)[n]
	if not head then return end -- the Excel index may be hidden or on another part
	local px = (if col then sizes.cols else sizes.rows)[tostring(n)]
	if not px then return end
	local token = if col then "w" .. (px // 4) else "h" .. (px // 2)
	set_token(ix, head, if col then W else H, token)
	handle.mount(head, axis, px)
	if col then
		column_cells(ix, n, token, 0)
		grid.spill_column(ix, n)
	else
		row_cells(ix, n, token)
	end
end

function M.mount(ix: grid.Index, sizes: Sizes?)
	-- Put every header at its final width before measuring horizontal merges, including
	-- when several columns in the same merge have saved overrides on a freshly read part.
	local changed: { number }? = nil
	for _, c in ix.cols do
		local head = ix.col_head[c]
		local px = if sizes then sizes.cols[tostring(c)] else nil
		local w = if px then px // 4 else units(head, W, 0)
		if px or w == 0 then
			-- A missing native width must pin the actual track and cells to 64px,
			-- not just position the divider there above a max-content track.
			if w == 0 then w = 16 end
			set_token(ix, head, W, "w" .. w)
			if not changed then changed = {} end
			table.insert(changed, c)
		end
		handle.mount(head, "col", w * 4)
	end
	if changed then
		local previous = 0
		for _, c in changed do
			column_cells(ix, c, "w" .. units(ix.col_head[c], W, 16), previous)
			grid.spill_column(ix, c)
			previous = ix.col_at[c]
		end
	end
	for _, r in ix.rows do
		local head = ix.row_head[r]
		local px = if sizes then sizes.rows[tostring(r)] else nil
		if px then
			local token = "h" .. (px // 2)
			set_token(ix, head, H, token)
			row_cells(ix, r, token)
		end
		handle.mount(head, "row", px or M.pixels(head, "row"))
	end
end

return M
