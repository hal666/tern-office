-- Host and window halves against a scripted runtime: render, part and sheet
-- navigation, blobs, zoom, outline, errors, restore from `saved`, and file routing.

local fake = require("./fake_tern")

local function eq(a: any, b: any, what: string)
	if a ~= b then
		error(string.format("%s: expected %s, got %s", what, tostring(b), tostring(a)), 2)
	end
end

-- Visible text of a view tree (span texts, `text` props, tab labels).
local function walk(node: any, out: { string })
	assert(type(node) == "table" and type(node.k) == "string", "bad node")
	local p = node.p or {}
	for _, key in { "spans", "head", "label" } do
		local s = p[key]
		if type(s) == "table" then
			for _, span in s do
				table.insert(out, if type(span) == "table" then span.t else span)
			end
		elseif type(s) == "string" then
			table.insert(out, s)
		end
	end
	if type(p.text) == "string" then
		table.insert(out, p.text)
	end
	for _, item in p.items or {} do
		table.insert(out, tostring(item.label))
	end
	for _, c in node.c or {} do
		walk(c, out)
	end
end

local function text(v: any): string
	local out = {}
	walk(v.main, out)
	if v.dock then
		walk(v.dock, out)
	end
	return table.concat(out, " | ")
end

-- First node (depth-first) for which `pred` holds.
local function find(node: any, pred: (any) -> boolean, id: string?): (any, string?)
	if pred(node) then
		return node, id
	end
	for i, c in node.c or {} do
		local hit, path = find(c, pred, if id then id .. "." .. ((c.p and c.p.key) or (i - 1)) else nil)
		if hit then
			return hit, path
		end
	end
	return nil, nil
end

local DIR = [[\\?\C:\Tern Data\tern-office\cache\abc]]

local function part(class: string, children: string): string
	return string.format('{"node":{"k":"el","p":{"tag":"div","class":"%s"},"c":[%s]},"images":[]}', class, children)
end

local function script(env: any, answer: () -> string)
	env.process = function(): any
		return { status = 0, stdout = answer(), stderr = "", timed_out = false }
	end
end

local DOCX_META = [[{"ok":true,"dir":"\\\\?\\C:\\Tern Data\\tern-office\\cache\\abc","meta":{"kind":"docx","name":"r.docx","readonlyReason":"只读","parts":[{"file":"part-0","label":"1"},{"file":"part-1","label":"2"}],"outline":[{"text":"摘要","level":1,"part":0,"key":"wh10"},{"text":"摘要","level":2,"part":0,"key":"wh20"},{"text":"结论","level":1,"part":1,"key":"wh30"}],"notes":["含 1 个无法显示的 EMF 图片"]}}]]

-- ── docx: render, parts, blobs, zoom, outline ──────────────────────────────────────────────
do
	local env = fake.new()
	__fresh(env)
	env.files[DIR .. "\\part-0.json"] = [[{"node":{"k":"el","p":{"tag":"div","class":"opv opd"},"c":[
		{"k":"el","p":{"tag":"div"},"c":[{"k":"el","p":{"tag":"p","key":"wh10","text":"摘要"}},{"k":"el","p":{"tag":"p","text":"第一段"}}]},
		{"k":"el","p":{"tag":"div","key":"page2"},"c":[{"k":"el","p":{"tag":"p","key":"wh20","text":"摘要"}}]},
		{"k":"image","p":{"src":"img/1.png","w":10,"h":5,"alt":"图"}}]},"images":[{"file":"img/1.png","mime":"image/png"}]}]]
	env.files[DIR .. "\\part-1.json"] = [[{"node":{"k":"el","p":{"tag":"div","class":"opv opd"},"c":[{"k":"el","p":{"tag":"p","key":"wh30","text":"结论"}},{"k":"image","p":{"src":"img/1.png"}}]},"images":[{"file":"img/1.png","mime":"image/png"}]}]]
	env.files[DIR .. "\\img\\1.png"] = "PNG-BYTES"
	script(env, function()
		return DOCX_META
	end)
	require("../host")
	local def = env.blocks.doc
	local cx = env.cx(1)
	local frames = {}
	function cx:frame(ops) table.insert(frames, ops) end
	local st = def.init(cx, { "C:\\docs\\r.docx" }, nil)
	eq(st.phase, "render", "first open renders immediately")
	assert(string.find(text(def.view(st, cx)), "正在解析 r.docx", 1, true), "render screen")
	env.drain()
	eq(st.phase, "ready", "ready after render")
	eq(def.title(st), "r.docx", "title is the file name")

	local v = def.view(st, cx)
	local root = v.main.c[1]
	local first_part_id = root.p.key
	eq(root.p.class, "opv opd", "root class kept")
	local img = find(root, function(n)
		return n.k == "image"
	end)
	eq(img.p.blob, "blob-1", "image src swapped for the blob id")
	eq(img.p.src, nil, "src removed")
	eq(#env.blobs, 1, "one blob sent")
	eq(env.blobs[1].mime, "image/png", "blob mime")
	eq(env.blobs[1].bytes, "PNG-BYTES", "blob bytes")
	local t = text(v)
	assert(string.find(t, "部分 1 / 2", 1, true), "pager: " .. t)
	assert(string.find(t, "1 条提示", 1, true), "notes badge")

	eq(def.key(st, { name = "]", text = "]" }, cx), true, "] moves on")
	eq(st.part, 2, "second part")
	eq(def.key(st, { name = "]", text = "]" }, cx), false, "no part past the last")
	eq(#env.blobs, 1, "known picture not sent again")
	assert(def.view(st, cx).main.c[1].p.key ~= first_part_id, "click targets cannot carry over to a different part")

	def.key(st, { name = "=", text = "+", shift = true }, cx)
	eq(st.zoom, 110, "+ zooms in")
	eq(def.view(st, cx).main.c[1].p.class, "opv opd z110", "zoom class on the root")
	def.key(st, { name = "0", text = "0" }, cx)
	eq(def.view(st, cx).main.c[1].p.class, "opv opd", "0 resets zoom")

	def.key(st, { name = "o", text = "o" }, cx)
	v = def.view(st, cx)
	local function keyed(region: string, key: string)
		return find(v[region], function(n) return n.p and n.p.key == key end, region)
	end
	local function selection(index: number?)
		for i = 1, 3 do
			local entry = assert(keyed("layer", "o" .. i))
			eq(string.find(" " .. entry.p.class .. " ", " on ", 1, true) ~= nil, i == index, "selected outline entry " .. i)
		end
	end
	local function click_heading(i: number, key: string)
		local entry, id = keyed("layer", "o" .. i)
		local act, value = string.match(entry.p.actions.click, "^([^=]+)=(.+)$")
		local previous = #frames
		def.event(st, { ev = "action", id = id, act = act, value = value }, cx)
		v = def.view(st, cx)
		local target, target_id = keyed("main", key)
		assert(target, "jump must load the part containing " .. key)
		eq(#frames, previous + 1, "every click reveals, even after manually scrolling away")
		local op = frames[#frames][1]
		eq(op[1], "reveal", "scroll the existing view")
		eq(op[2], target_id, "reveal the exact rendered heading")
		eq(op[3], "start", "align heading at the top")
		selection(i)
	end
	selection(nil)
	click_heading(2, "wh20") -- other part, its second heading
	click_heading(1, "wh10") -- same part and title, different paragraph
	click_heading(1, "wh10")
	local count = #frames
	v = def.view(st, cx)
	eq(#frames, count, "redrawing without a click leaves manual scroll alone")
	def.key(st, { name = "]" }, cx)
	v = def.view(st, cx)
	selection(nil)
	click_heading(3, "wh30")
	click_heading(1, "wh10")

	local saved = def.save(st)
	eq(saved.path, "C:\\docs\\r.docx", "saved path")
	eq(saved.part, 1, "saved part")
	eq(saved.outline, true, "saved outline")

	for _ = 1, 2 do def.event(st, { ev = "action", act = "zoom", value = "-1" }, cx) end
	eq(def.view(st, cx).main.c[1].p.class, "opv opd z80", "Word page at 80% before reload")
	-- External edit moves a heading under another keyed page and renames it.
	local file = DIR .. "\\part-0.json"
	env.files[file] = string.gsub(env.files[file], "page2", "revised-page")
	script(env, function() return (string.gsub(DOCX_META, "摘要", "新章节")) end)
	def.event(st, { ev = "action", act = "reload" }, cx)
	env.drain()
	v = def.view(st, cx)
	eq(v.main.c[1].p.class, "opv opd", "reload restores the page scale, not just its label")
	eq(find(v.dock, function(n) return n.p and n.p.key == "zoom" end).p.text, "100%", "reloaded zoom label")
	eq(keyed("layer", "o2").p.text, "新章节", "reload replaces cached outline labels")
	click_heading(2, "wh20") -- must reveal revised-page, not the cached page2 path

	def.key(st, { name = "=", text = "+" }, cx)
	def.key(st, { name = "r", text = "r" }, cx)
	eq(st.phase, "ready", "reload keeps the old part up")
	env.drain()
	eq(#env.calls.process, 3, "button and keyboard both reload the file")
	eq(st.part, 1, "reload keeps the part")
	v = def.view(st, cx)
	eq(v.main.c[1].p.class, "opv opd", "keyboard reload also restores 100%")
	selection(nil)
end

-- Revisits should not need the backing JSON again. Oversized parts and
-- incomplete image attachments are not eligible, and reload is a hard boundary.
do
	local env = fake.new()
	__fresh(env)
	local json = env.tern.json
	local parts, reads = {}, {}
	local function set_part(i, content)
		local file = "p" .. i
		parts[i] = { file = file, label = tostring(i) }
		env.files[DIR .. "\\" .. file .. ".json"] = content
	end
	local small = part("opv", '{"k":"el","p":{"text":"small"}}')
	set_part(1, small); set_part(2, small)
	set_part(3, string.rep(" ", 1024 * 1024) .. small)
	set_part(4, [[{"node":{"k":"image","p":{"src":"img/a.png"}},"images":[{"file":"img/a.png","mime":"image/png"}]}]])
	local read = env.tern.fs.read
	env.tern.fs.read = function(path)
		reads[path] = (reads[path] or 0) + 1
		return read(path)
	end
	script(env, function() return json.encode({ ok = true, dir = DIR, meta = { kind = "docx", parts = parts } }) end)
	require("../host")
	local def, cx = env.blocks.doc, env.cx(1)
	local st = def.init(cx, { "cached.docx" }, nil)
	env.drain()
	local function act(action) def.event(st, { ev = "action", act = action }, cx) end
	local function count(i) return reads[DIR .. "\\p" .. i .. ".json"] end
	act("next"); act("prev"); act("next")
	eq(count(1), 1, "return does not re-read A"); eq(count(2), 1, "next does not re-read B")
	act("next"); act("prev"); act("next")
	eq(count(2), 1, "small part still available after visiting large part")
	eq(count(3), 2, "oversized part is not retained after leaving")
	act("next"); act("prev"); env.files[DIR .. "\\img\\a.png"] = "pixels"; act("next")
	eq(def.view(st, cx).main.c[1].p.blob, "blob-1", "revisit retries missing picture")
	act("prev"); act("prev"); act("prev")
	eq(count(1), 2, "only one inactive part is retained")
	set_part(2, part("opv", '{"k":"el","p":{"text":"replacement"}}'))
	act("reload"); env.drain(); act("next")
	assert(text(def.view(st, cx)):find("replacement", 1, true), "reload invalidates inactive part even at the same path")
end

-- ── xlsx: tabs skip very hidden sheets, active sheet, sheet keys, restore ────────────────────
local XLSX_META = [[{"ok":true,"dir":"\\\\?\\C:\\Tern Data\\tern-office\\cache\\abc","meta":{"kind":"xlsx","active":2,"sheets":[
 {"name":"数据","state":"visible","rows":500,"cols":3,"parts":[{"file":"s0-0","label":"1–200"},{"file":"s0-1","label":"201–400"},{"file":"s0-2","label":"401–500"}]},
 {"name":"秘密","state":"veryHidden","rows":1,"cols":1,"parts":[{"file":"s1-0","label":"1–1"}]},
 {"name":"备注","state":"hidden","rows":2,"cols":2,"parts":[{"file":"s2-0","label":"1–2"}],"notes":["含条件格式（未显示）"]}]}}]]

do
	local env = fake.new()
	__fresh(env)
	for _, f in { "s0-0", "s0-1", "s0-2", "s1-0", "s2-0" } do
		env.files[DIR .. "\\" .. f .. ".json"] = part("opv opx", '{"k":"el","p":{"tag":"p","text":"' .. f .. '"}}')
	end
	script(env, function()
		return XLSX_META
	end)
	require("../host")
	local def = env.blocks.doc
	local cx = env.cx(1)
	local st = def.init(cx, { "C:\\docs\\b.xlsx" }, nil)
	env.drain()
	eq(st.sheet, 3, "opens the workbook's active sheet")
	local v = def.view(st, cx)
	local tabs = find(v.dock, function(n)
		return n.k == "tabs"
	end)
	eq(#tabs.p.items, 2, "very hidden sheet has no tab")
	eq(tabs.p.items[2].label, "备注（隐藏）", "hidden sheet is labeled")
	eq(tabs.p.active, "3", "active tab")
	assert(string.find(text(v), "1 条提示", 1, true), "sheet notes counted")

	eq(def.key(st, { name = "]", text = "}", shift = true }, cx), true, "} next sheet")
	eq(st.sheet, 1, "wraps to the first tab")
	eq(def.key(st, { name = "]", text = "]" }, cx), true, "] next rows")
	eq(st.part, 2, "rows 201–400")
	assert(string.find(text(def.view(st, cx)), "行 201–400 / 共 3 部分", 1, true), "row pager")
	def.key(st, { name = "g", text = "G", shift = true }, cx)
	eq(st.part, 3, "G goes to the last part")
	def.event(st, { ev = "select", id = "dock.nav.tabs", item = "3" }, cx)
	eq(st.sheet, 3, "tab click switches sheet")
	eq(st.part, 1, "new sheet starts at its first part")
	def.key(st, { name = "tab", shift = true }, cx)
	eq(st.sheet, 1, "shift+tab previous sheet")
	eq(def.key(st, { name = "x", text = "x" }, cx), false, "unused key renders nothing")
	eq(def.key(st, { name = "]", text = "]", ctrl = true }, cx), false, "unhandled control chords fall through")

	-- Restore after a reload / daemon restart: saved state wins over args.
	local cx2 = env.cx(1)
	local st2 = def.init(cx2, { "C:\\other.xlsx" }, { path = "C:\\docs\\b.xlsx", sheet = 1, part = 2, zoom = 125 })
	env.drain()
	eq(st2.path, "C:\\docs\\b.xlsx", "saved path")
	eq(st2.sheet, 1, "saved sheet")
	eq(st2.part, 2, "saved part")
	eq(def.view(st2, cx2).main.c[1].p.class, "opv opx z125", "saved zoom")
	def.event(st2, { ev = "action", act = "reload" }, cx2)
	env.drain()
	eq(def.view(st2, cx2).main.c[1].p.class, "opv opx z125", "workbook reload preserves zoom")
end

-- ── errors: renderer refusal, retry, no argument ────────────────────────────────────────────
do
	local env = fake.new()
	__fresh(env)
	local answer = [[{"ok":false,"error":"加密文档不支持预览"}]]
	script(env, function()
		return answer
	end)
	require("../host")
	local def = env.blocks.doc
	local cx = env.cx(1)
	local st = def.init(cx, { "C:\\docs\\old.doc.docx" }, nil)
	env.drain()
	eq(st.phase, "error", "renderer error shown")
	assert(string.find(text(def.view(st, cx)), "加密文档不支持预览", 1, true), "error text")
	answer = DOCX_META
	env.files[DIR .. "\\part-0.json"] = part("opv opd", "")
	def.key(st, { name = "r", text = "r" }, cx)
	env.drain()
	eq(#env.calls.process, 2, "r retries")
	eq(st.phase, "ready", "retry succeeds")

	local st3 = def.init(env.cx(1), {}, nil)
	eq(st3.phase, "error", "no file is an error")
	assert(string.find(text(def.view(st3, cx)), "没有指定文件", 1, true), "explains how to open")
	def.key(st3, { name = "r", text = "r" }, cx)
	eq(#env.calls.process, 2, "retry without a document does not start the renderer")
end

-- ── a completed render cannot refresh a closed pane ─────────────────────────────────────────
do
	local env = fake.new()
	__fresh(env)
	script(env, function()
		return DOCX_META
	end)
	require("../host")
	local def = env.blocks.doc
	local cx = env.cx(1)
	def.init(cx, { "C:\\docs\\r.docx" }, nil)
	env.panes = {}
	env.drain()
	eq(cx.renders, 0, "late result ignored for a closed pane")
end

-- ── window: routes Office files to the block ────────────────────────────────────────────────
do
	local env = fake.new()
	__fresh(env)
	require("../window")
	local route = env.routes[1]
	local function open(path: string, origin: string?): any
		return route({ path = path, host = "local", how = "default", origin = origin or "files" }, {})
	end
	for _, ext in { "DOC", "DOCX", "docm", "dotx", "dotm", "xls", "xlsx", "xlsm", "xltx", "xltm" } do
		local path = "C:\\My Documents\\Report." .. ext
		local d = open(path)
		eq(d.block, "tern-office.doc", ext .. " routed")
		eq(d.args[1], path, "path passed unchanged")
	end
	for _, origin in { "drop", "system" } do
		local path = "C:\\报表\\旧版 清单.XLS"
		local d = open(path, origin)
		eq(d.block, "tern-office.doc", origin .. " opens the binary workbook in the preview")
		eq(d.args[1], path, "Windows path preserved")
		eq(open("C:\\报表\\~$清单.xls", origin), nil, "ignore Excel lock file")
	end
	eq(open("C:\\My Documents\\~$Report.docx"), nil, "Office lock file left alone")
	eq(open("C:\\x\\notes.txt"), nil, "other files left alone")
	eq(open("C:\\x\\docx"), nil, "no extension")
end

print("block flows ok")
