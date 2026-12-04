local grid = require("../lib/grid")
local sizing = require("../lib/grid_size")
local handle = require("../lib/size_handle")

local function eq(actual: any, expected: any, what: string)
	if actual ~= expected then error(what .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual), 2) end
end

local function node(key: string, class: string?, text: string?): any
	return { k = "el", p = { tag = "div", key = key, class = class, text = text, actions = { click = "c" } } }
end

-- Hidden B/C and the intervening rows have no tracks; the merge covers A:D in two visible
-- columns and two visible rows. The first row is repeated at the top of subsequent parts.
local function part()
	local merge = node("2:1", "vm w27 gs2 gr2 fz", "Total: ")
	merge.c = { { k = "el", p = { tag = "span", text = "42", class = "b" } } }
	merge.p.actions.dblclick = "edit-cell"
	local children = {
		node("x", "xc"), node("h1", "xh w11", "A"), node("h4", "xh", "D"), node("h7", "xh w20", "G"),
		node("r2", "xr h15", "2"), merge, node("2:7", "w20 h15 fz"),
		node("r500003", "xr", "500003"), node("500003:7", "w20"),
		node("r500009", "xr h12", "500009"), node("500009:1", "w11 h12"),
		node("500009:4", nil), node("500009:7", "w20 h12 ar"),
	}
	return assert(grid.index({ k = "el", p = { class = "xg gt4" }, c = children })), merge
end

-- Releasing the divider without moving it should return the displayed header dimension.
local function divider(head: any, axis: string): number?
	local result = nil
	for _, child in head.c do
		if child.p.key == "size" then
			assert(not result, "overlapping dividers on one header")
			result = handle.pixels(axis, child.p.sizes)
		end
	end
	return result
end

do
	local ix, merge = part()
	local props, actions, runs = merge.p, merge.p.actions, merge.c
	local outside = ix.at[500009][7].node
	local sizes = { cols = {}, rows = {} }
	sizing.mount(ix)
	eq(divider(ix.col_head[1], "col"), 44, "custom workbook column width")
	eq(divider(ix.col_head[4], "col"), 64, "default column width")
	eq(ix.col_head[4].p.class, "xh w16", "fallback track is pinned to the displayed divider")
	eq(ix.at[500009][4].node.p.class, "w16", "defaulted column also pins the cells in that track")
	eq(divider(ix.row_head[2], "row"), 30, "custom workbook row height")
	eq(divider(ix.row_head[500003], "row"), 20, "default BIFF/XLSX row height")

	grid.mark(ix, { kind = "cell", r = 500003, c = 4 }, true)
	sizes.cols["1"] = 80
	sizing.apply(ix, sizes, "col", 1)
	eq(merge.p.class, "vm w36 gs2 gr2 fz sel", "80px + default 64px, excluding hidden columns")
	eq(ix.col_head[1].p.class, "xh w20 hh", "highlighted column header follows its track")
	eq(divider(ix.col_head[1], "col"), 80, "next drag starts at the new edge")
	eq(ix.at[500009][1].node.p.class, "w20 h12 hl", "crosshair and orthogonal size preserved")

	sizes.rows["500003"] = 54
	sizing.apply(ix, sizes, "row", 500003)
	eq(ix.row_head[500003].p.class, "xr h27 hh", "actual Excel row, not its ordinal")
	eq(ix.at[500003][7].node.p.class, "w20 h27 hl", "intersecting row resized")
	eq(divider(ix.row_head[500003], "row"), 54, "row divider follows resized track")
	eq(merge.p.class, "vm w36 gs2 gr2 fz sel", "vertical merge stretches over the 30px and 54px tracks")

	sizes.cols["4"] = 104
	sizing.apply(ix, sizes, "col", 4)
	sizing.apply(ix, sizes, "col", 4)
	eq(merge.p.class, "vm w46 gs2 gr2 fz sel", "non-anchor column resized, no duplicate classes")
	eq(ix.at[500009][4].node.p.class, "w26 hl", "originally classless highlighted cell")
	grid.clear(ix)
	eq(merge.p.class, "vm w46 gs2 gr2 fz", "clearing selection restores formatting, not stale geometry")
	eq(ix.at[500003][7].node.p.class, "w20 h27", "clearing crosshair keeps height")
	eq(ix.at[500009][4].node.p.class, "w26", "clearing mark on a formerly classless cell")
	eq(ix.col_head[1].p.class, "xh w20", "header loses highlight, not width")
	eq(outside.p.class, "w20 h12 ar", "cell outside both affected axes unchanged")
	eq(merge.p, props, "existing cell properties kept")
	eq(merge.p.actions, actions, "existing edit actions kept")
	eq(merge.c, runs, "rich text runs kept")
	eq(grid.text(ix.at[2][1]), "Total: 42", "merge content survives resizing")
	eq(merge.p.key, "2:1", "merge hit target kept")
end

do
	local ix, merge = part()
	local sizes = { cols = { ["1"] = 100, ["4"] = 84, ["2"] = 2400 }, rows = { ["2"] = 42, ["8"] = 300 } }
	grid.mark(ix, { kind = "col", r = 0, c = 4 }, false)
	sizing.mount(ix, sizes)
	eq(merge.p.class, "vm w46 gs2 gr2 fz sl", "mount uses both overrides and ignores hidden column B")
	eq(ix.at[2][7].node.p.class, "w20 h21 fz", "saved height applied to the repeated frozen row")
	eq(divider(ix.col_head[4], "col"), 84, "reopened column divider starts at saved width")
	eq(divider(ix.row_head[2], "row"), 42, "repeated row divider starts at saved height")
	sizing.apply(ix, sizes, "col", 2)
	sizing.apply(ix, sizes, "row", 8)
	grid.clear(ix)
	eq(merge.p.class, "vm w46 gs2 gr2 fz", "mount under a column selection preserves its clean base")

	-- The sum can exceed native w600 although each individual track is representable.
	sizes.cols["4"] = 2400
	sizing.apply(ix, sizes, "col", 4)
	eq(merge.p.class, "vm op-size-span gs2 gr2 fz", "2500px merge stretches instead of clamping at 2400px")
	sizes.cols["4"] = 80
	sizing.apply(ix, sizes, "col", 4)
	eq(merge.p.class, "vm w45 gs2 gr2 fz", "narrowing the wide merge restores its fixed width")
end

-- Dragging a workbook track smaller than the usual minimum starts at its real
-- width/height. A click or sub-step drag must not enlarge it to the UI minimum.
eq(handle.pixels("col", { 5 / 2500 }, 4), 4, "a 1px drag preserves a 4px workbook column")
eq(handle.pixels("col", { 8 / 2500 }, 4), 8, "narrow workbook column can grow by one step")
eq(handle.pixels("row", { 4 / 625 }, 4), 4, "releasing a short row preserves its height")
eq(handle.pixels("row", { 6 / 625 }, 4), 6, "short workbook row can grow by one step")

print("grid sizing ok")
