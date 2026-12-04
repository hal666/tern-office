-- Run with tests/run.py tests/bench_navigation.luau. Measures plugin CPU, not Tern painting or disk I/O.
local fake = require("./fake_tern")
local env = fake.new()
__fresh(env)
require("../host")
local grid = require("../lib/grid")
local function measure(name, action)
	local samples = {}
	for batch = 1, 25 do
		local t = os.clock()
		for i = 1, 16 do action(i) end
		if batch > 4 then table.insert(samples, (os.clock() - t) * 1e6 / 16) end
	end
	table.sort(samples)
	print(string.format("%s: %.1f us/op (median)", name, samples[11]))
end

local def, cx = env.blocks.doc, env.cx(1)
local state = def.init(cx, { "C:\\bench.docx" }, nil)
local count = 300
local outline, body = {}, {}
for i = 1, count do
	local key = "wh" .. i
	outline[i] = { text = "Heading " .. i, key = key, level = 2, part = 0 }
	body[#body + 1] = { k = "el", p = { key = key, tag = "p" } }
	body[#body + 1] = { k = "el", p = { tag = "p" }, c = { { k = "text", p = { text = "paragraph text" } } } }
end
state.meta = { kind = "docx", parts = { { file = "part-0", label = "1" } }, outline = outline }
state.phase, state.outline, state.sheet = "ready", true, 1
state.visible = { part = state.meta.parts[1], class = "opv opd", overlays = {}, reusable = true,
	node = { k = "el", p = { class = "opv opd" }, c = { { k = "el", p = { class = "pg" }, c = body } } } }
local target
function cx:frame(ops) target = ops[1][2] end
measure("Word same-part heading click + view (300 headings)", function(i)
	local n = count - i
	def.event(state, { ev = "action", act = "heading", value = tostring(n) }, cx)
	assert(def.view(state, cx).layer and state.heading == n and string.match(target, "%.wh" .. n .. "$"))
end)

local rows, cols, cells = 200, 20, {}
for c = 1, cols do cells[#cells + 1] = { p = { key = "h" .. c } } end
for r = 1, rows do
	cells[#cells + 1] = { p = { key = "r" .. r } }
	for c = 1, cols do cells[#cells + 1] = { p = { key = r .. ":" .. c, class = "w16" } } end
end
local ix = assert(grid.index({ p = { class = "xg" }, c = cells }))
for _, kind in { "cell", "row", "col" } do
	measure("Excel " .. kind .. " mark (200 x 20)", function(i)
		grid.mark(ix, { kind = kind, r = i, c = i }, true)
	end)
end
