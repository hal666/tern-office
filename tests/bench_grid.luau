-- Run from the repository root: luau tests/bench_grid.luau
-- Measures only the selection index built for one visible sheet part, not file-open latency.
local grid = require("../lib/grid")
local rows, cols = 200, 20
local children = {}
for c = 1, cols do
	table.insert(children, { k = "el", p = { key = "h" .. c } })
end
for r = 1, rows do
	table.insert(children, { k = "el", p = { key = "r" .. r } })
	for c = 1, cols do
		table.insert(children, { k = "el", p = { key = r .. ":" .. c, class = "w16", text = "42" } })
	end
end
local root = { k = "el", p = { class = "xg" }, c = children }
local function sample()
	local start = os.clock()
	local ix = assert(grid.index(root))
	local elapsed = os.clock() - start
	assert(grid.cell(ix, rows, cols).node.p.text == "42")
	return elapsed * 1000
end
for _ = 1, 5 do sample() end
local times = {}
for i = 1, 51 do times[i] = sample() end
table.sort(times)
print(string.format("%d cells, 51 samples, grid.index median %.3f ms", rows * cols, times[26]))
