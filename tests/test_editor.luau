-- Drive the public block handlers, the real native adapter, and revisioned synthetic workbooks.
local fake = require("./fake_tern")
local SOURCE = [[C:\测试\示例.xlsx]]
local COPY = [[C:\测试\报表 副本.xlsx]]
local function eq(actual, want, why)
	assert(actual == want, why .. ": expected " .. tostring(want) .. ", got " .. tostring(actual))
end
local function find(n, pred)
	if not n then return nil end
	if pred(n) then return n end
	for _, c in n.c or {} do local hit = find(c, pred); if hit then return hit end end
	return nil
end
local function has_text(n, text)
	return find(n, function(v) return v.p and v.p.text == text end) ~= nil
end

local function book(path)
	local env = fake.new()
	__fresh(env)
	local json = env.tern.json
	local b = { revision = "original", inspect = {}, save = {}, renders = {}, writes = 0, stored = {} }
	local dir = env.tern.plugin.data .. "\\cache\\synthetic"
	local tab1, tab2 = "报价（元）", "汇总"
	local function value(sheet, row, col)
		local stored = b.stored[sheet .. ":" .. row .. ":" .. col]
		if stored then return stored, stored end
		if row == 1 and col == 1 then return "0.5", "50%" end
		if row == 1 and col == 2 then return "甲😀乙", "甲😀乙" end
		return "原" .. row .. ":" .. col, "原" .. row .. ":" .. col
	end
	local function make_part(sheet, file, first, last)
		local cells = {}
		local function el(key, text) table.insert(cells, { k = "el", p = { tag = "div", key = key, text = text } }) end
		el("h1", "A"); el("h2", "B")
		for r = first, last do
			el("r" .. r, tostring(r))
			for c = 1, 2 do local _, shown = value(sheet, r, c); el(r .. ":" .. c, shown) end
		end
		env.files[dir .. "\\" .. file .. ".json"] = json.encode({ node = { k = "el", p = { tag = "div", class = "opv" }, c = {
			{ k = "el", p = { tag = "div", class = "xg" }, c = cells },
		} } })
	end
	env.process = function(argv, opts)
		local out
		if argv[2] == "render" then
			table.insert(b.renders, argv[3]); make_part(tab1, "p1", 1, 5); make_part(tab1, "p2", 6, 7); make_part(tab2, "p3", 1, 2)
			out = { ok = true, dir = dir, meta = { kind = "xlsx", revision = b.revision, readonlyReason = b.reason, saveAsOnly = b.saveAsOnly, hasFormulas = b.hasFormulas, sheets = {
				{ name = tab1, parts = { { file = "p1", label = "1–5" }, { file = "p2", label = "6–7" } } },
				{ name = tab2, parts = { { file = "p3", label = "1–2" } } },
			} } }
		elseif argv[2] == "inspect" then
			local req = json.decode(opts.stdin); table.insert(b.inspect, req)
			out = if b.refuse then { ok = false, error = b.refuse } else { ok = true, text = value(req.sheet, req.row, req.col) }
		elseif argv[2] == "save" then
			local req = json.decode(opts.stdin); table.insert(b.save, req)
			if req.destination == SOURCE or b.refuse or req.revision ~= b.revision then
				out = { ok = false, error = b.refuse or "文件已存在或版本已变化" }
			else
				for _, c in req.changes do b.stored[c.sheet .. ":" .. c.row .. ":" .. c.col] = c.text end
				b.writes += 1; b.revision = "saved" .. b.writes; out = { ok = true }
			end
		else error("unexpected command") end
		return { status = 0, timed_out = false, stderr = "", stdout = json.encode(out) }
	end
	require("../host")
	local def, cx = env.blocks.doc, env.cx(1)
	function cx:frame(ops) b.focus = ops[#ops][2] end
	function b.open(saved) b.st = def.init(cx, { path or SOURCE }, saved); env.drain() end
	function b.snapshot() return json.decode(json.encode(def.save(b.st))) end
	function b.key(name, text, ctrl, shift, meta) return def.key(b.st, {name=name, text=text, ctrl=ctrl, shift=shift, meta=meta}, cx) end
	function b.event(ev) def.event(b.st, ev, cx) end
	function b.action(act) b.event({ ev = "action", act = act }) end
	function b.cell(r, c, act) b.event({ ev = "action", id = "main." .. b.st.node_key .. ".0." .. r .. ":" .. c, act = act or "c" }) end
	function b.sheet(i) b.event({ ev = "select", id = "dock.nav.tabs", item = tostring(i) }) end
	function b.view() return def.view(b.st, cx) end
	function b.input() return find(b.view().dock, function(n) return n.k == "input" end) end
	function b.visible(r, c) return require("../lib/grid").text(require("../lib/grid").cell(b.st.visible.grid, r, c)) end
	function b.sel() return b.st.sel.r .. ":" .. b.st.sel.c end
	function b.type_cell(r, c, text) b.cell(r, c); b.key("paste", text); env.drain(); b.action("apply") end
	b.drain, b.cx, b.env = env.drain, cx, env
	b.open(); return b
end

-- A native menu pick names the right-clicked cell, not necessarily the selection.
do
	local b = book()
	local function target(r, c) return "main." .. b.st.node_key .. ".0." .. r .. ":" .. c end
	local function pick(id, command) b.event({ ev = "action", id = id, act = "target", value = command }) end
	b.view(); b.cell(1, 1); local b1 = target(1, 2)
	pick(b1, "copy-selection"); eq(b.cx.copied, "甲😀乙", "right click B1 does not copy selected A1")
	pick(target(1, 1), "begin-edit"); b.drain(); eq(b.input().p.text, "0.5", "menu editing uses raw input")
	b.key("a", nil, true); b.key("paste", "=1+2")
	pick(b1, "copy-selection"); eq(b.sel(), "1:1", "a rejected draft cannot silently switch targets")
	eq(b.input().p.text, "=1+2", "invalid draft is available for correction after a menu pick")
	b.key("escape"); b.sheet(2); b.cell(1, 1); b.view()
	pick(b1, "begin-edit"); b.drain(); eq(b.input(), nil, "a delayed menu event cannot edit the next sheet")
end

-- Geometry belongs to one sheet of this pane, not to a part or a cell edit.
do
	local b = book()
	local function id(key) return "main." .. b.st.node_key .. ".0." .. key .. ".size" end
	local function drag(hit, fraction)
		b.event({ ev = "change", id = hit, value = { fraction, 1 - fraction } })
	end
	local function width(r)
		local class = b.st.visible.grid.at[r][1].node.p.class or ""
		return string.match(" " .. class .. " ", " (w%d+) ")
	end
	local original = width(1)
	drag(id("h1"), 65 / 2500); drag(id("r2"), 20.5 / 625)
	eq(b.snapshot().layout, nil, "sub-step drags do not pin otherwise untouched workbook dimensions")
	b.action("next"); drag(id("h1"), 0.25)
	local resized = width(6)
	assert(resized and resized ~= original, "resizing a column changes the body cells")
	b.action("prev"); eq(width(1), resized, "previous cached part uses the new column width")
	local hit = id("r2")
	b.cell(2, 2, "edit-cell"); b.drain()
	b.key("a", nil, true); b.key("paste", "临时输入"); b.action("undo")
	eq(b.input().p.text, "原2:2", "toolbar undo stays in the editor, matching Ctrl+Z")
	b.action("redo"); eq(b.input().p.text, "临时输入", "toolbar redo restores the uncommitted input")
	b.key("z", nil, true)
	drag(hit, 0.2)
	eq(b.input().p.text, "原2:2", "dragging a row leaves the in-progress edit intact")
	b.key("escape"); eq(b.snapshot().journal, nil, "resizing alone creates no file edits")
	b.sheet(2); eq(width(1), original, "same column on another sheet is unaffected")
	b.open(b.snapshot()); b.sheet(1); eq(width(1), resized, "viewport layout survives pane restore")
	b.type_cell(1, 1, "25"); b.key("s", nil, true); b.drain()
	eq(width(1), resized, "saving a cell does not discard the preview layout")
	eq(#b.save[1].changes, 1, "layout is not written as workbook content")
	local old = id("h1")
	b.revision = "replaced"; b.action("reload"); b.drain()
	drag(old, 0.5); eq(width(1), original, "replacement rejects stale layout and late drag")
end

-- Double click inspects the source rather than the formatted display. SDK cursor/edits are UTF-16;
-- stale native events must not replace a new field, even one with exactly the same text length.
do
	local b = book()
	b.cell(1, 1)
	eq(#b.inspect, 0, "click only selects")
	b.cell(1, 1, "edit-cell"); b.drain(); eq(b.input().p.text, "0.5", "raw percent, not display text")
	eq(b.focus, "dock.edit." .. b.input().p.key, "IME focus names the native input")
	b.key("escape"); eq(b.visible(1, 1), "50%", "cancel preserves display")
	b.cell(1, 2); b.key("f2"); b.drain(); eq(b.input().p.cursor, 4, "astral text UTF-16 length")
	local old_id = b.focus
	b.event({ ev="edit", id=old_id, from=1, to=3, len=4, text="汉", cursor=2 })
	eq(b.input().p.text, "甲汉乙", "native selection replacement")
	b.event({ ev="undo", id=old_id }); eq(b.input().p.text, "甲😀乙", "native field undo")
	b.key("home"); b.key("right"); b.key("delete"); eq(b.input().p.text, "甲乙", "delete removes whole surrogate pair")
	b.key("escape"); b.key("f2"); b.drain(); b.input()
	b.event({ ev="edit", id=old_id, from=0, to=4, len=4, text="late", cursor=4 })
	b.event({ ev="edit", id=b.focus, from=0, to=3, len=3, text="late", cursor=4 })
	eq(b.input().p.text, "甲😀乙", "late edits cannot alter fresh field")
	b.key("escape"); b.key("paste", "a\tb\nc"); eq(b.input(), nil, "multi-cell paste refused, no edit")
	eq(#b.save, 0, "inspecting and cancelling never writes")
end

-- Typeahead can span a commit and start the next cell before either inspect callback returns.
do
	local b = book(); b.cell(1, 1)
	b.key("h", "h"); b.key("r", "r"); b.key("paste", "中😀"); b.key("tab")
	b.key("y", "y"); b.key("enter"); b.drain()
	eq(b.visible(1,1), "hr中😀", "printable preview shortcuts become input")
	eq(b.visible(1,2), "y", "post-Tab typeahead changes the next cell")
	eq(b.sel(), "2:2", "Enter moves down after commit"); eq(#b.renders, 1, "r did not reload")
	eq(b.inspect[1].sheet, "报价（元）", "inspect uses exact tab name"); eq(b.inspect[2].col, 2, "second immutable address")
	b.key("enter", nil, false, true); eq(b.sel(), "1:2", "Shift+Enter moves up in selection mode")
	b.key("tab", nil, false, true); eq(b.sel(), "1:1", "Shift+Tab moves left instead of switching tabs")
	b.key("c", nil, true); eq(b.cx.copied, "hr中😀", "copy uses staged value")
	b.key("delete"); b.drain(); eq(b.visible(1,1), "", "Delete stages empty input")
	b.key("z", nil, true); eq(b.visible(1,1), "hr中😀", "undo clear")
	b.key("y", nil, true); eq(b.visible(1,1), "", "redo clear")
	b.action("undo"); b.action("undo"); b.action("undo"); eq(b.visible(1,1), "50%", "undo restores original formatted node")
	eq(#b.save, 0, "all changes remain local")
	b.key("f2"); b.cell(1,2); b.drain(); eq(b.input(), nil, "late inspect after click is ignored")
	b.key("f2"); b.key("escape"); b.drain(); eq(b.input(), nil, "late inspect after Esc is ignored")
	b.refuse = "公式单元格不能编辑"; b.key("paste", "x"); b.key("enter"); b.drain()
	eq(b.input(), nil, "refused cell has no editor"); eq(b.visible(1,2), "甲😀乙", "refused edit not staged")
	eq(b.env.toasts[#b.env.toasts].sub, b.refuse, "actionable backend reason")
end

-- A1 exists on both tabs. Undo/redo and discard on the other tab must update
-- only the right part, including the original formatted text on a cache hit.
do
	local b = book()
	b.type_cell(1, 1, "百分比修订"); b.sheet(2)
	b.action("undo"); eq(b.visible(1, 1), "50%", "undo leaves identically addressed cell on this sheet alone")
	b.sheet(1); eq(b.visible(1, 1), "50%", "return after offscreen undo restores formatted value")
	b.sheet(2); b.action("redo"); b.sheet(1)
	eq(b.visible(1, 1), "百分比修订", "return after offscreen redo shows staged value")
	b.sheet(2); b.action("review"); b.action("review-discard"); b.action("review-confirm-discard")
	b.sheet(1); eq(b.visible(1, 1), "50%", "offscreen discard restores formatted value")
end

-- Multiple parts/sheets and a fresh block restored from serialized state. The review shows real
-- addresses and raw old values, never a giant all-changes tree. Cancelling discard keeps all edits.
do
	local b = book()
	for r = 1, 5 do for c = 1, 2 do b.type_cell(r, c, "新" .. r .. c) end end
	b.action("next"); b.type_cell(6, 1, "后页"); b.sheet(2); b.type_cell(1,1,"总数")
	b.open(b.snapshot()); eq(b.visible(1,1), "总数", "restored correct sheet's pending edit")
	b.sheet(1); eq(b.visible(1,1), "新11", "edits retained across sheets and restore")
	b.action("next"); eq(b.visible(6,1), "后页", "edits retained across parts")
	b.action("review"); local layer = b.view().layer
	local seen = {}
	for page = 1, 2 do
		local n = 0
		for _, row in layer.c[1].c do
			if row.p and row.p.class == "op-review-change" then n += 1; seen[row.c[1].p.text] = { row.c[2].p.text, row.c[4].p.text } end
		end
		assert(n > 0 and n < 12, "bounded review page")
		if page == 1 then b.action("review-next"); layer = b.view().layer end
	end
	eq(seen["报价（元）!A1"][1], "0.5", "review shows raw original, not formatted 50%")
	eq(seen["汇总!A1"][2], "总数", "review differentiates identical coordinates on different tabs")
	eq(seen["报价（元）!A6"][2], "后页", "review uses real row across parts")
	b.action("review-discard"); b.action("review-cancel-discard"); b.action("review-close")
	eq(b.visible(6,1), "后页", "cancelling discard preserves all edits")
	b.action("review"); b.action("review-discard"); b.action("review-confirm-discard")
	eq(b.visible(6,1), "原6:1", "confirmed discard unmarks currently visible part")
	b.sheet(2); eq(b.visible(1,1), "50%", "discard includes other sheets")
	eq(b.snapshot().journal, nil, "no dirty journal restored after discard"); eq(#b.save, 0, "discard never calls writer")
end

-- A pre-refactor pane can be clean yet still have a redoable edit. Reopening and
-- serializing it again must preserve the target, history and source revision.
do
	local b = book(COPY)
	local change = { sheet = "报价（元）", row = 6, col = 1, original = "原6:1", text = "已复核" }
	b.open({
		path = SOURCE, sheet = 1, part = 2, zoom = 125, outline = false,
		journal = { revision = "original", entries = {}, count = 0, undo = {}, redo = { { change = change, before = change.original } } },
	})
	eq(b.visible(6, 1), change.original, "restore does not reapply an undone edit")
	b.open(b.snapshot())
	b.key("y", nil, true)
	eq(b.visible(6, 1), change.text, "redo survives the old pane format and a second reopen")
	b.key("s", nil, true); b.drain()
	eq(b.renders[#b.renders], SOURCE, "save stays bound to the restored file, not the launcher argument")
	eq(b.save[1].revision, "original", "restored edit uses its original revision")
end

-- Save and Save As are explicit. Failure keeps changes (and the typed destination); success
-- changes the opened file, re-renders, drops the old history and persists the new revision.
do
	local b = book(); b.type_cell(1,1,"新值")
	b.refuse = "请关闭 WPS 后重试"; b.action("review"); b.action("review-save"); b.drain()
	assert(b.view().layer, "failed review save leaves review open"); eq(b.visible(1,1), "新值", "failed write keeps local value")
	eq(b.save[1].revision, "original", "save uses original revision"); eq(b.save[1].destination, nil, "save targets opened original")
	b.refuse = nil; b.action("review-close"); b.key("s", nil, true, true)
	assert(b.input(), "Ctrl+Shift+S opens editable path"); b.key("a", nil, true); b.key("paste", SOURCE); b.key("enter"); b.drain()
	eq(b.input().p.text, SOURCE, "failed Save As preserves editable path"); eq(b.writes,0,"no clobber")
	b.key("a", nil, true); b.key("paste", COPY); b.action("apply"); b.drain()
	eq(b.save[3].destination, COPY, "Save As destination unchanged"); eq(b.save[3].changes[1].text,"新值","exact write payload")
	eq(b.renders[#b.renders], COPY, "rerender saved copy"); eq(b.snapshot().path, COPY, "reopen copy on restore")
	eq(b.snapshot().journal, nil, "only successful save clears changes"); eq(b.input(), nil, "no dangling path field")
	assert(has_text(b.view().dock, "已另存为：" .. COPY), "Save As identifies the new active file in the pane")
	b.hasFormulas = true; b.action("reload"); b.drain()
	b.type_cell(1,2,"再次修改"); b.key("s", nil, true); b.drain(); eq(b.save[4].revision,"saved1","subsequent save uses new file's revision")
	assert(has_text(b.view().dock, "已写入原件：报表 副本.xlsx；公式不会在本窗格重算，请用 Excel 或 WPS 打开后计算。"), "overwrite receipt identifies the current file and explains stale formula results")
	b.key("f12"); assert(b.input(), "F12 opens Save As even when clean"); b.key("escape"); eq(#b.save,4,"cancel does not write")
end

-- A conflicting snapshot is recoverable, but neither rendered onto another revision nor saved.
do
	local b = book(); b.type_cell(1,1,"保留旧草稿"); local saved = b.snapshot()
	b.revision = "external replacement"; b.open(saved)
	eq(b.visible(1,1),"50%","never overlay stale values"); b.action("save-file"); eq(#b.save,0,"cannot save stale changes")
	b.action("recover"); assert(string.find(b.cx.copied,"保留旧草稿",1,true), "can recover stale text")
	b.action("review"); b.action("review-save"); eq(#b.save,0,"review cannot bypass conflict guard")
	b.action("review-discard"); b.action("review-confirm-discard"); b.type_cell(1,1,"重做")
	b.key("s",nil,true); b.drain(); eq(b.save[1].revision,"external replacement","new draft binds to replacement revision")
	b.revision = nil; b.reason = "工作簿受保护"; b.action("reload"); b.drain()
	assert(has_text(b.view().dock, "只读") and not has_text(b.view().dock, b.reason), "show read-only state without the explanation")
	local count = #b.inspect; b.cell(1,1,"edit-cell"); b.key("f2"); eq(#b.inspect,count,"no edit without capability")
	local other = book([[C:\测试\含宏.xlsm]]); other.cell(1,1,"edit-cell"); other.key("s",nil,true)
	eq(#other.inspect,0,"other extensions stay read-only even with a revision"); eq(#other.save,0,"cannot save macro workbook")
end

-- Directional commits across parts and within a row. Formula entry remains a cancellable
-- draft rather than a pending cell, and an explicit review save writes once even on double click.
do
	local b = book()
	b.action("next"); b.cell(6,2); b.key("paste","跨页"); b.key("enter",nil,false,true); b.drain()
	eq(b.sel(),"5:2","Shift+Enter commits and moves to the preceding part")
	b.key("paste","向左"); b.key("tab",nil,false,true); b.drain()
	eq(b.sel(),"5:1","Shift+Tab commits and moves left"); eq(b.visible(5,2),"向左","edit committed at original address")
	b.key("paste","=1+1"); b.key("enter"); b.drain()
	eq(b.input().p.text,"=1+1","formula rejection leaves input available for correction")
	b.key("escape"); b.action("review"); b.action("review-save"); b.action("review-save"); b.drain()
	eq(b.writes,1,"a double click cannot save twice"); eq(#b.save[1].changes,2,"rejected formula not saved")
	eq(b.view().layer,nil,"review closes after successful write"); eq(b.visible(5,2),"向左","reloaded workbook shows saved data")
end

-- The Windows desktop can encode physical Ctrl as the platform-primary `meta` modifier.
do
	local b = book(); b.type_cell(1, 1, "编号 007")
	b.key("z", nil, false, false, true); eq(b.visible(1, 1), "50%", "desktop undo")
	b.key("y", nil, false, false, true); eq(b.visible(1, 1), "编号 007", "desktop redo")
	b.key("c", nil, false, false, true); eq(b.cx.copied, "编号 007", "desktop copy")
	b.action("review"); b.key("s", nil, false, false, true); b.drain()
	eq(b.writes, 1, "desktop save from review")
	b.key("s", nil, false, true, true); assert(b.input(), "desktop Save As")
end

-- A legacy reader may allow same-format patching or require a modern, exclusive copy.
do
	local b = book([[C:\测试\旧清单.XLS]])
	b.type_cell(1, 1, "保留格式"); b.key("s",nil,true); b.drain()
	eq(#b.save, 1, "eligible legacy cell is saved through the native writer")
	b.saveAsOnly, b.hasFormulas = true, true; b.open(); b.type_cell(1, 2, "另存")
	b.key("s",nil,true); b.drain()
	eq(#b.save, 1, "copy-only source was not overwritten"); eq(b.input().p.text, [[C:\测试\旧清单 - 副本.xlsx]], "modern copy keeps the full legacy stem")
	b.key("enter"); b.drain()
	eq(b.save[2].destination, [[C:\测试\旧清单 - 副本.xlsx]], "writes only after confirming the new filename")
	assert(has_text(b.view().dock, "已另存为：" .. b.save[2].destination .. "；此副本保留公式的已保存值，不包含公式。"), "values-only export must not promise to recalculate discarded formulas")
end

print("workbook editing flows ok")
