-- Exercise the public block handlers and native adapter, including simultaneous Word/Excel panes.
local fake = require("./fake_tern")
local DOC, XLS = [[C:\资料\提案.DOCX]], [[C:\资料\预算.xlsx]]
local env = fake.new()
__fresh(env)
env.panes = { 1, 2 }
local json, dir = env.tern.json, env.tern.plugin.data .. "\\cache\\docs"
local revision, refuse = "doc-original", false
local text = { [10] = "标题", [220] = "甲😀乙", [901] = "末段" }
local reads, saves = {}, {}
local function eq(actual, expected, what)
	assert(actual == expected, what .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function el(tag, props, children)
	return env.tern.ui.el(tag, props, children)
end
local function para(offset, children)
	return el("p", { key = "wp" .. offset, class = "typeface", actions = { click = "word-select", dblclick = "word-edit" } }, children)
end
local function part(file, children)
	env.files[dir .. "\\" .. file .. ".json"] = json.encode({ node = el("div", {}, children) })
end
local read_only
function env.process(argv, opts)
	local cmd, path = argv[2], argv[3]
	local req = opts.stdin and json.decode(opts.stdin)
	local reply = { ok = true }
	if cmd == "render" then
		reply.dir = dir
		if path:lower():match("%.xls[x]?$") then
			part("sheet", { el("div", { class = "xg" }, {
				el("div", { key = "h1", text = "A" }), el("div", { key = "r1", text = "1" }), el("div", { key = "1:1", text = "10%" }),
			}) })
			reply.meta = { kind = "xlsx", revision = "book", sheets = { { name = "预算", parts = { { file = "sheet", label = "1" } } } } }
		else
			part("first", { el("div", { class = "page" }, {
				el("div", { class = "hf" }, { el("p", { key = "header", text = "不可改的页眉" }) }),
				para(10, { el("span", { text = text[10] }) }),
				el("table", {}, { el("tr", {}, { el("td", {}, { para(220, {
					el("span", { class = "lbl strong", text = "• " }), el("span", { class = "strong", text = text[220] }),
				}) }) }) }),
			}) })
			part("second", { para(901, { el("span", { text = text[901] }) }) })
			reply.meta = { kind = "docx", revision = revision, readonlyReason = read_only, parts = {
				{ file = "first", label = "1" }, { file = "second", label = "2" },
			}, outline = { { part = 0, level = 1, text = "标题", key = "wp10" } } }
		end
	elseif cmd == "inspect-word" then
		table.insert(reads, { cmd = cmd, req = req }); assert(req.revision == revision); reply.text = assert(text[req.paragraph])
	elseif cmd == "inspect" then
		table.insert(reads, { cmd = cmd, req = req }); assert(req.revision == "book" and req.sheet == "预算" and req.row == 1 and req.col == 1); reply.text = "0.1"
	elseif cmd == "save-word" then
		table.insert(saves, { cmd = cmd, path = path, req = req })
		if refuse or req.revision ~= revision then reply = { ok = false, error = "写入被拒绝" }
		else
			for _, c in req.changes do assert(text[c.paragraph] and not c.sheet and not c.label); text[c.paragraph] = c.text end
			revision ..= "+"
		end
	elseif cmd == "save" then
		table.insert(saves, { cmd = cmd, path = path, req = req })
	else error(cmd) end
	return { status = 0, timed_out = false, stderr = "", stdout = json.encode(reply) }
end
require("../host")
local def = env.blocks.doc
local function search(n, id, pred)
	if not n then return nil end
	if pred(n) then return n, id end
	for i, c in n.c or {} do
		local hit, path = search(c, id .. "." .. ((c.p and c.p.key) or i-1), pred)
		if hit then return hit, path end
	end
	return nil
end
local function pane(id, path, saved)
	local b, cx = {}, env.cx(id)
	function cx:frame(ops)
		for _, op in ops do
			if op[1] == "focus" then b.focus = op[2] elseif op[1] == "reveal" then b.revealed = op[2] end
		end
	end
	local st = def.init(cx, { path }, saved)
	function b.find(region, pred) return search(def.view(st, cx)[region], region, pred) end
	function b.node(region, key) return b.find(region, function(n) return n.p and n.p.key == key end) end
	function b.field() return b.find("dock", function(n) return n.k == "input" or n.k == "editor" end) end
	function b.event(ev) def.event(st, ev, cx) end
	function b.action(act, hit_id) b.event({ ev = "action", act = act, id = hit_id }) end
	function b.click(region, key, gesture)
		local n, hit_id = b.node(region, key); assert(n and n.p.actions, "no active " .. key)
		local action = assert(n.p.actions[gesture or "click"])
		local act, value = action:match("^([^=]+)=(.*)$")
		b.event({ ev = "action", id = hit_id, act = act or action, value = value })
	end
	function b.key(name, v, primary, shift) return def.key(st, { name = name, text = v, meta = primary, shift = shift }, cx) end
	function b.snapshot() return json.decode(json.encode(def.save(st))) end
	b.cx = cx
	return b
end
local w, x = pane(1, DOC), pane(2, XLS); env.drain()
w.click("dock", "outline")
w.click("layer", "o1"); eq(w.revealed, select(2, w.node("main", "wp10")), "editable heading is also the navigation target")
local header_notices = #env.toasts
w.click("main", "header"); w.key("f2")
eq(w.field(), nil, "F2 on a header does not open an editor")
eq(#env.toasts, header_notices, "selecting or trying to edit a header is silent")
w.key("c", nil, true)
eq(w.cx.copied, "不可改的页眉", "a read-only header can be selected and copied without editing")
assert(w.find("dock", function(n) return n.p and n.p.text == "只读" end))
w.click("main", "wp220"); eq(#reads, 0, "Word click selects without inspecting")
local selected, old_hit = w.node("main", "wp220"); assert(selected.p.class:find("op-word-selected", 1, true))
w.click("dock", "copy-selection"); eq(w.cx.copied, "甲😀乙", "copy paragraph text without the list marker")
w.click("dock", "begin-edit"); x.action("edit-cell", select(2, x.node("main", "1:1"))); env.drain()
eq(w.field().k, "editor", "paragraphs use the native multiline composer"); eq(w.field().p.text, "甲😀乙", "inspect excludes rendered list marker")
eq(w.find("dock", function(n) return n.p and n.p.class == "op-edit-label" end).p.text, "编辑中", "Word edit toolbar omits part and paragraph coordinates")
eq(x.field().k, "input", "spreadsheet retains single-line input"); eq(x.field().p.text, "0.1", "spreadsheet inspects raw cell value")
eq(reads[1].req.paragraph, 220, "Word uses XML offset, not visible paragraph ordinal")
local _, field_id = w.field(); eq(w.focus, field_id, "IME focus matches rendered id")
w.event({ ev = "edit", id = field_id, from = 1, to = 3, len = 4, text = "汉\r\n😀", cursor = 6 })
eq(w.field().p.text, "甲汉\n😀乙", "native UTF-16 range replaced and CRLF normalized")
eq(w.field().p.cursor, 5, "native caret adjusted after Windows newline")
w.key("enter", nil, false, true); w.key("paste", "=答\r复\t表"); w.key("enter")
local staged = "甲汉\n😀\n=答\n复\t表乙"
eq(w.field(), nil, "Enter stages without inserting a paragraph")
eq(w.node("main", "wp220").c[1].p.text, "• ", "list marker remains visible")
eq(w.node("main", "draft").p.text, staged, "staged table paragraph visible in the page")
w.key("c", nil, true); eq(w.cx.copied, staged, "copy reflects the staged paragraph and line breaks")
w.key("z", nil, true); eq(w.node("main", "wp220").c[2].p.class, "strong", "undo restores original run formatting")
w.key("y", nil, true); eq(w.node("main", "draft").p.text, staged, "redo restores staged paragraph")
x.key("paste", "abc\ndef"); eq(x.field().p.text, "0.1", "Word multiline permission doesn't leak to Excel")
x.key("a", nil, true); x.key("paste", "=1+1"); x.key("enter"); eq(x.field().p.text, "=1+1", "Excel formula guard is unchanged")
x.key("a", nil, true); x.key("paste", "500"); x.key("s", nil, true); env.drain()
eq(saves[1].cmd, "save", "Excel writer remains separate"); eq(saves[1].req.changes[1].sheet, "预算", "cell payload has sheet")
w.click("main", "wp220", "dblclick"); env.drain(); eq(w.field().p.text, staged, "re-edit starts with pending paragraph text")
w.key("home"); w.key("up"); w.key("end", nil, false, true); w.key("paste", "段")
eq(w.field().p.text, "甲汉\n😀\n段\n复\t表乙", "logical-line movement and Shift selection work without native navigation")
w.key("escape"); eq(w.node("main", "draft").p.text, staged, "cancel re-edit keeps preceding change")
w.click("main", "wp10", "dblclick"); w.click("dock", "next"); env.drain(); eq(w.field(), nil, "inspection cannot reopen after part navigation")
w.action("word-edit", old_hit); env.drain(); eq(w.field(), nil, "prior part's id ignored")
w.key("z", nil, true); w.click("dock", "prev")
eq(w.node("main", "wp220").c[2].p.class, "strong", "undo on another part restores styled runs on return")
eq(w.node("main", "wp10").p.class, "typeface", "a cached paragraph is not still selected")
w.click("dock", "next"); w.key("y", nil, true); w.click("dock", "prev")
eq(w.node("main", "draft").p.text, staged, "redo on another part restores the draft on return")
w.click("dock", "next")
w.click("main", "wp901"); w.key("f2"); w.key("a", nil, true); w.key("paste", "=正文"); w.key("enter"); env.drain()
eq(w.node("main", "draft").p.text, "=正文", "typeahead and literal leading equals work for Word")
w = pane(1, DOC, w.snapshot()); env.drain(); eq(w.node("main", "draft").p.text, "=正文", "reopen repaints pending text on matching revision")
w.click("dock", "review"); local row1 = w.node("layer", "change1"); local row2 = w.node("layer", "change2")
assert(row1.c[1].p.text:find("第 1 部分", 1, true) and row1.c[1].p.text:find("段", 1, true), "Word review address uses paragraph, not cell or byte offset")
eq(row1.c[2].p.text, "甲😀乙", "review contains exact canonical original"); eq(row1.c[4].p.text, staged, "review contains exact new text")
assert(row2.c[1].p.text:find("第 2 部分", 1, true), "review identifies other parts")
w.click("layer", "review-discard"); w.key("escape"); w.click("layer", "review-close")
w.key("s", nil, true, true); eq(w.field().k, "input", "Save As path stays single-line"); assert(w.field().p.text:match("%.docx$"))
w.key("a", nil, true); w.key("paste", [[C:\错误.xlsx]]); w.key("enter"); eq(#saves, 1, "Word cannot save over an Excel extension")
w.key("escape"); w.key("f12"); w.key("a", nil, true); local copy = [[C:\资料\另存😀.docx]]; w.key("paste", copy)
refuse = true; w.key("enter"); env.drain(); eq(w.field().p.text, copy, "failed Save As retains path and staged changes")
refuse = false; w.key("enter"); w.key("s", nil, true); env.drain(); eq(#saves, 3, "no duplicate save while writer runs")
eq(saves[3].cmd, "save-word", "Word uses its writer"); eq(saves[3].req.destination, copy, "unicode destination sent unchanged")
eq(saves[3].req.revision, "doc-original", "writes bind to original package"); eq(#saves[3].req.changes, 2, "batch spans both parts")
eq(w.snapshot().path, copy, "successful Save As reopens destination"); eq(w.snapshot().journal, nil, "only successful save clears journal")
w.click("main", "wp901", "dblclick"); env.drain(); w.key("a", nil, true); w.key("paste", "覆盖"); w.key("s", nil, true); env.drain()
eq(saves[4].path, copy, "Ctrl+S targets current copy"); eq(saves[4].req.destination, nil, "ordinary save doesn't need a destination")
eq(text[901], "覆盖", "saving active paragraph includes current typing")
w.click("main", "wp901", "dblclick"); env.drain(); w.key("paste", "旧草稿"); w.key("enter")
revision = "external replacement"; w.click("dock", "reload"); env.drain()
eq(w.node("main", "draft"), nil, "stale offsets never applied to replacement")
w.action("save-file"); eq(#saves, 4, "stale writes blocked"); w.click("dock", "recover"); assert(w.cx.copied:find("旧草稿", 1, true))
w.click("dock", "review"); w.click("layer", "review-discard"); w.click("layer", "review-confirm-discard")
eq(w.snapshot().journal, nil, "confirmed discard clears stale journal")
w.click("main", "wp901", "dblclick"); env.drain(); w.key("escape"); w.click("main", "wp901", "dblclick"); env.drain()
w.event({ ev = "edit", id = field_id, from = 0, to = 2, len = 2, text = "晚到", cursor = 2 }); eq(w.field().p.text, "覆盖", "late editor event ignored after reopen")
w.key("escape"); local count = #reads
local macro = pane(1, [[C:\文.docm]]); env.drain()
macro.action("word-edit", select(2, macro.node("main", "wp10"))); macro.key("f2"); macro.key("f12"); macro.key("s", nil, true)
eq(macro.field(), nil, "macro documents expose no write controls")
eq(#reads, count, "macro documents never inspected for editing"); eq(#saves, 4, "macro documents never written")
read_only = "文档受保护"; w = pane(1, DOC); env.drain()
local notices = #env.toasts
w.click("main", "wp10"); w.action("word-edit", select(2, w.node("main", "wp10"))); w.key("f2")
eq(#env.toasts, notices, "read-only document interactions are silent")
assert(not w.find("dock", function(n) return n.p and n.p.text and (n.p.text:find(read_only, 1, true) or n.p.text:find("部分 · 第", 1, true)) end))
w.click("dock", "edit-help")
assert(w.find("dock", function(n) return n.p and n.p.text == read_only end))
eq(#reads, count, "protected docx stays read-only even if it has keyed paragraphs")
print("Word paragraph editing and concurrent workbook editing ok")
