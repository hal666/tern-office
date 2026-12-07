--!strict
local grid, model, native, preview = require("./grid"), require("./model"), require("./native"), require("./preview")
local M = { PAGE = 8 }

function M.address(t: any, with_sheet: boolean?): string
	return if t.paragraph ~= nil then t.label else (if with_sheet then t.sheet .. "!" else "") .. grid.address(t.row, t.col)
end
local function mk(t: any, orig: string, text: string): any
	return if t.paragraph ~= nil then { paragraph = t.paragraph, label = t.label, original = orig, text = text }
		else { sheet = t.sheet, row = t.row, col = t.col, original = orig, text = text }
end
local function set_entry(j: any, c: any, text: string)
	local k = preview.entry_key(c)
	if text == c.original then if j.entries[k] then j.entries[k] = nil; j.count -= 1 end
	else if not j.entries[k] then j.count += 1 end; j.entries[k] = if text == c.text then c else mk(c, c.original, text) end
end
local function push(st: { any }, x: any) if #st == 100 then table.remove(st, 1) end; table.insert(st, x) end
local function payload(j: any): { any }
	local out = table.create(j.count)
	for _, c in j.entries do table.insert(out, if c.paragraph ~= nil then { paragraph = c.paragraph, text = c.text } else { sheet = c.sheet, row = c.row, col = c.col, text = c.text }) end
	return out
end
local function units(text: string): number
	if not string.find(text, "[\128-\255]") then return #text end
	if not string.find(text, "[\240-\244]") then return utf8.len(text) :: number end
	local n = 0; for _, cp in utf8.codes(text) do n += if cp > 0xffff then 2 else 1 end; return n
end
local function byte_at(f: any, pos: number): (number, number)
	if pos <= 0 then return 1, 0 elseif pos >= f.length then return #f.text + 1, f.length end
	if #f.text == f.length then return pos + 1, pos end
	if not string.find(f.text, "[\240-\244]") then return utf8.offset(f.text, pos + 1) :: number, pos end
	local n = 0; for b, cp in utf8.codes(f.text) do local after = n + (if cp > 0xffff then 2 else 1); if after > pos then return b, n end; n = after end
	return #f.text + 1, f.length
end
local function new_field(s: any, text: string, multi: boolean?): any
	s.field_seq += 1; local n = units(text)
	return { key = "input" .. s.gen .. "-" .. s.field_seq, text = text, cursor = n, length = n, multiline = multi, undo = {}, redo = {} }
end
local function replace(f: any, a: number, b: number, text: string)
	local b1, u1 = byte_at(f, a); local b2, u2 = byte_at(f, b); local n = units(text)
	if b1 ~= b2 or n > 0 then
		push(f.undo, { text = f.text, cursor = f.cursor, length = f.length }); table.clear(f.redo)
		f.text = string.sub(f.text, 1, b1 - 1) .. text .. string.sub(f.text, b2); f.length += n - (u2 - u1)
	end
	f.cursor, f.anchor = u1 + n, nil
end
local function field_history(f: any, redo: boolean): boolean
	local prev = table.remove(if redo then f.redo else f.undo); if not prev then return false end
	push(if redo then f.undo else f.redo, { text = f.text, cursor = f.cursor, length = f.length })
	f.text, f.cursor, f.length, f.anchor = prev.text, prev.cursor, prev.length, nil; return true
end
local function input_text(f: any, text: string, cx: BlockCx): string?
	if not f.multiline then
		if string.find(text, "[%c]") then cx:toast("error", "仅支持单个单元格或一行路径；请移除制表符、换行或其他控制字符。"); return nil end
		return text
	end
	if string.find(text, "[%z\1-\8\11\12\14-\31]") then cx:toast("error", "段落中只能输入文字、制表符和换行。"); return nil end
	return if string.find(text, "\r", 1, true) then (string.gsub(text, "\r\n?", "\n")) else text
end
local function line_at(f: any, caret: number): (number, number, number)
	local at, first, prev = 0, 0, 0
	for _, cp in utf8.codes(f.text) do
		if cp == 10 then if at >= caret then return first, at, prev end; prev, first = first, at + 1 end
		at += if cp > 0xffff then 2 else 1
	end
	return first, f.length, prev
end
local function type_key(f: any, k: Key, cx: BlockCx): boolean
	local name, caret = k.name, f.cursor
	if f.multiline and not k.alt and (name == "home" or name == "end" or name == "up" or name == "down") then
		local pos: number
		if k.ctrl or k.meta then if name ~= "home" and name ~= "end" then return false end; pos = if name == "home" then 0 else f.length
		else
			local first, last, prev = line_at(f, caret)
			if name == "home" then pos = first elseif name == "end" then pos = last
			elseif name == "up" then pos = if first == 0 then 0 else math.min(prev + caret - first, first - 1)
			elseif last == f.length then pos = last else local _, nxt = line_at(f, last + 1); pos = math.min(last + 1 + caret - first, nxt) end
		end
		f.anchor, f.cursor = if k.shift then (f.anchor or caret) else nil, select(2, byte_at(f, pos)); return true
	end
	local a = f.anchor or caret; local lo, hi = math.min(a, caret), math.max(a, caret)
	if (k.ctrl or k.meta) and not k.alt then
		if name == "a" then f.anchor, f.cursor = 0, f.length; return true
		elseif name == "z" or name == "y" then return field_history(f, name == "y" or k.shift == true)
		elseif (name == "c" or name == "x") and lo ~= hi then
			cx:copy(string.sub(f.text, (byte_at(f, lo)), (byte_at(f, hi)) - 1)); if name == "x" then replace(f, lo, hi, "") end; return true
		end
		return false
	end
	if k.alt then return false end
	if name == "left" or name == "right" or name == "home" or name == "end" then
		local pos = 0
		if name == "end" then pos = f.length
		elseif name == "left" then pos = if hi ~= lo and not k.shift then lo else select(2, byte_at(f, caret - 1))
		elseif name == "right" then
			local b = byte_at(f, caret)
			pos = if hi ~= lo and not k.shift then hi elseif b > #f.text then caret else caret + (if utf8.codepoint(f.text, b) > 0xffff then 2 else 1)
		end
		f.anchor, f.cursor = if k.shift then a else nil, pos
	elseif name == "backspace" or name == "delete" then
		if lo == hi then if name == "backspace" then lo = caret - 1 elseif hi < f.length then hi += if utf8.codepoint(f.text, (byte_at(f, caret))) > 0xffff then 2 else 1 end end
		replace(f, lo, hi, "")
	elseif f.multiline and ((name == "enter" and k.shift) or name == "tab") then replace(f, lo, hi, if name == "tab" then "\t" else "\n")
	elseif k.text and k.text ~= "" then local t = input_text(f, k.text, cx); if t then replace(f, lo, hi, t) end
	else return false end
	return true
end

function M.finish(s: any, cx: BlockCx): boolean
	local d = s.draft; if not d then return true end
	if not d.field then
		if d.seed ~= nil or #d.queue > 0 then cx:toast("info", "正在读取原文，请稍候，或按 Esc 取消输入。"); return false end
	else
		local text = d.field.text
		if d.target.paragraph == nil and text ~= d.original and string.sub(text, 1, 1) == "=" then cx:toast("error", "轻编辑不支持输入公式。请修改输入，或按 Esc 取消。"); return false end
		local c, j = mk(d.target, d.original, text), s.journal
		local prev = j.entries[preview.entry_key(c)]; local before = if prev then prev.text else c.original
		if before ~= c.text then push(j.undo, { change = c, before = before }); table.clear(j.redo); set_entry(j, c, c.text); s.jver += 1; preview.repaint(s, c) end
	end
	s.draft = nil; return true
end

local function history(s: any, redo: boolean): boolean
	if not preview.editable_revision(s) then return false end
	local j = s.journal; local step = table.remove(if redo then j.redo else j.undo); if not step then return false end
	push(if redo then j.undo else j.redo, step); set_entry(j, step.change, if redo then step.change.text else step.before); s.jver += 1
	preview.repaint(s, step.change); return true
end

local function selected_cell(s: any): any?
	local ix, sel = s.visible and s.visible.grid, s.sel
	return if ix and sel and sel.kind == "cell" then grid.cell(ix, sel.r, sel.c) else nil
end
function M.target_reason(s: any, paragraph: any?, cell: any?): string?
	if not preview.revision(s) then
		return (s.meta and s.meta.readonlyReason) or "此文件仅支持预览；宏文件和模板不能在窗格内修改。"
	end
	if paragraph then return paragraph.reason end
	local sheet = s.meta.sheets and s.meta.sheets[s.sheet]
	return (sheet and sheet.readonlyReason) or (cell and cell.node.p.readonlyReason)
end
function M.selection_reason(s: any): string? return M.target_reason(s, s.paragraph, selected_cell(s)) end
function M.can_edit_selection(s: any): boolean
	return preview.editable_revision(s) ~= nil and (s.paragraph ~= nil or (s.sel ~= nil and s.sel.kind == "cell")) and M.selection_reason(s) == nil
end

local handle_key: (any, Key, BlockCx) -> boolean
local function begin_edit(s: any, cx: BlockCx, seed: string?, clear: boolean?): boolean
	local rev = preview.editable_revision(s); if not rev then return false end
	local cell = selected_cell(s)
	if M.target_reason(s, s.paragraph, cell) then return true end
	local target: any
	if s.paragraph then target = { paragraph = s.paragraph.offset, label = preview.word_label(s.part, s.paragraph) }
	else
		if not cell or (seed and not input_text({ multiline = false }, seed, cx)) then return false end
		target = { sheet = s.meta.sheets[s.sheet].name, row = cell.r, col = cell.c }
	end
	s.save_notice, s.dock_cache = nil, nil
	local d: any = { target = target, seed = seed, queue = {} }; s.draft = d
	local function open_field(raw: string)
		local pend = s.journal.entries[preview.entry_key(target)]
		d.original, d.field = raw, new_field(s, seed or (pend and pend.text) or raw, target.paragraph ~= nil)
		if clear then M.finish(s, cx) end
	end
	if target.paragraph ~= nil and s.word_cache[target.paragraph] ~= nil then open_field(s.word_cache[target.paragraph]); return true end
	local gen = s.gen
	local verb = if target.paragraph ~= nil then "inspect-word" else "inspect"
	local req = if target.paragraph ~= nil then { revision = rev, paragraph = target.paragraph } else { revision = rev, sheet = target.sheet, row = target.row, col = target.col }
	local err = native.run({ verb, s.path }, req, function(reply, rerr)
		if s.draft ~= d or s.gen ~= gen or not preview.running(s, cx.pane) then return end
		local raw = reply and type(reply.text) == "string" and reply.text or nil
		if not raw then s.draft = nil; cx:toast("error", "无法编辑 " .. M.address(target), rerr or "无法取得原文")
		else if target.paragraph ~= nil then s.word_cache[target.paragraph] = raw end; open_field(raw); for _, k in d.queue do handle_key(s, k, cx) end; table.clear(d.queue) end
		cx:render()
	end)
	if err then s.draft = nil; cx:toast("error", err) end; return true
end

local function copy_name(s: any): string return (string.gsub(s.path, "%.[^%.\\/]+$", "")) .. " - 副本." .. s.meta.kind end
local function save_file(s: any, cx: BlockCx, dest: string?): boolean
	local rev = preview.editable_revision(s); if not rev or not M.finish(s, cx) then return false end
	if dest then
		local ext = "." .. s.meta.kind
		if not string.match(dest, "%S") or string.lower(string.sub(dest, -5)) ~= ext then cx:toast("error", "请输入新的 " .. ext .. " 文件路径；不会覆盖已有文件。"); return true end
	elseif s.journal.count == 0 then cx:toast("info", "没有需要保存的更改。"); return true
	elseif s.meta.saveAsOnly then s.destination = new_field(s, copy_name(s)); return true end
	local gen = s.gen; s.saving = true
	local err = native.run({ if s.meta.kind == "docx" then "save-word" else "save", s.path }, { revision = rev, destination = dest, changes = tern.json.array(payload(s.journal)) }, function(reply, rerr)
		if s.gen ~= gen or not preview.running(s, cx.pane) then return end
		s.saving = false
		if reply then
			if dest then s.path, s.name = dest, model.basename(dest) end
			local notice = if dest then "已另存为：" .. dest else "已写入原件：" .. s.name
			if s.meta.hasFormulas then
				notice ..= if dest and s.ext == "xls" then "；此副本保留公式的已保存值，不包含公式。"
					else "；公式不会在本窗格重算，请用 Excel 或 WPS 打开后计算。"
			end
			s.save_notice = notice
			s.journal, s.destination, s.review, s.jver = preview.journal(nil), nil, nil, s.jver + 1
			s.phase, s.meta, s.paragraph, s.visible, s.previous = "render", nil, nil, nil, nil
			if s.layout then s.layout.source = nil end; table.clear(s.blobs); table.clear(s.word_cache)
			cx:toast("success", notice); preview.render(s, cx)
		else cx:toast("error", "保存失败，更改已保留", rerr) end
		cx:render()
	end)
	if err then s.saving = false; cx:toast("error", "保存失败，更改已保留", err) end; return true
end
local function save_as(s: any, cx: BlockCx): boolean
	if not preview.editable_revision(s) or not M.finish(s, cx) then return false end
	s.destination = new_field(s, copy_name(s)); return true
end
local function review_action(s: any, act: string?, cx: BlockCx)
	local r = s.review; if not r then return end
	if r.confirming then
		if act == "review-cancel-discard" or act == "review-close" then r.confirming = false
		elseif act == "review-confirm-discard" then
			s.journal = preview.journal(nil); s.journal.revision = preview.revision(s); s.jver += 1
			for _, c in r.items do preview.repaint(s, c) end; s.review = nil; cx:toast("info", "已放弃全部修改，磁盘文件未变更。")
		end
	elseif act == "review-close" then s.review = nil
	elseif act == "review-next" then r.page = math.min(r.page + 1, math.ceil(#r.items / M.PAGE))
	elseif act == "review-prev" then r.page = math.max(1, r.page - 1)
	elseif act == "review-discard" then r.confirming = true
	elseif act == "review-save" then save_file(s, cx, nil) end
end
local function edit_key(s: any, k: Key, cx: BlockCx): boolean?
	local d, dest, name, primary = s.draft, s.destination, k.name, (k.ctrl or k.meta) and not k.alt
	if s.saving then return false end
	if s.review then
		if name == "escape" then review_action(s, "review-close", cx)
		elseif not s.review.confirming and not k.alt and (name == "f12" or (primary and name == "s")) then
			if k.shift or name == "f12" then if save_as(s, cx) then s.review = nil end else save_file(s, cx, nil) end
		else return false end; return true
	end
	if s.phase ~= "ready" then return nil end
	if (d or dest) and name == "escape" then s.draft, s.destination = nil, nil; return true end
	if d and not d.field then table.insert(d.queue, k); return true end
	if dest then return if name == "enter" or (primary and name == "s") then save_file(s, cx, dest.text) else type_key(dest, k, cx) end
	if not preview.revision(s) or preview.conflict(s) then return nil end
	if (primary and name == "s") or (not k.alt and name == "f12") then return if k.shift or name == "f12" then save_as(s, cx) else save_file(s, cx, nil) end
	if d and d.field then
		if d.target.paragraph ~= nil then return if name == "enter" and not k.shift then M.finish(s, cx) else type_key(d.field, k, cx) end
		if name == "enter" or name == "tab" then
			if M.finish(s, cx) then local delta = if k.shift then -1 else 1; preview.move(s, cx, if name == "enter" then delta else 0, if name == "tab" then delta else 0) end; return true
		end
		return type_key(d.field, k, cx)
	end
	if primary and (name == "z" or name == "y") then return history(s, name == "y" or k.shift == true) end
	if s.paragraph and name == "f2" and not k.ctrl and not k.meta and not k.alt then return begin_edit(s, cx, nil) end
	local sel = s.sel; if not sel or sel.kind ~= "cell" or k.ctrl or k.meta or k.alt then return nil end
	if name == "f2" then return begin_edit(s, cx, nil) elseif name == "delete" then return begin_edit(s, cx, "", true) end
	if name == "enter" or name == "tab" then local delta = if k.shift then -1 else 1; return preview.move(s, cx, if name == "enter" then delta else 0, if name == "tab" then delta else 0) end
	if k.text and k.text ~= "" and (name == "paste" or not string.find(k.text, "[%c]")) then return begin_edit(s, cx, k.text) end
	return nil
end
handle_key = function(s: any, k: Key, cx: BlockCx): boolean local h = edit_key(s, k, cx); return if h ~= nil then h else preview.key(s, k, cx) end

local function action(s: any, ev: UiEvent, cx: BlockCx): boolean
	local act = ev.act
	if act == "undo" or act == "redo" then
		if s.draft then
			if s.draft.field then field_history(s.draft.field, act == "redo") end
		else history(s, act == "redo") end
	elseif act == "copy-selection" then preview.copy_selection(s, cx)
	elseif act == "save-file" then save_file(s, cx, nil)
	elseif act == "save-as" then save_as(s, cx)
	elseif act == "begin-edit" then if not s.draft then begin_edit(s, cx, nil) end
	elseif act == "recover" and preview.conflict(s) then cx:copy(tern.json.encode(payload(s.journal), true)); cx:toast("success", "已复制旧版本的更改。")
	elseif act == "review" then
		if M.finish(s, cx) and s.journal.count > 0 then
			local items = table.create(s.journal.count); for _, c in s.journal.entries do table.insert(items, c) end
			table.sort(items, function(a, b)
				if a.paragraph ~= nil or b.paragraph ~= nil then return if a.paragraph ~= nil and b.paragraph ~= nil then a.paragraph < b.paragraph else a.paragraph ~= nil end
				if a.sheet ~= b.sheet then return a.sheet < b.sheet end
				return if a.row ~= b.row then a.row < b.row else a.col < b.col
			end)
			s.review = { items = items, page = 1, confirming = false }
		end
	elseif act == "word-select" or act == "word-edit" then
		local p = preview.word_hit(s, ev.id)
		if not p or (s.draft and p == s.paragraph) or not M.finish(s, cx) then return true end
		preview.word_mark(s.paragraph, p); s.paragraph = p
		if act == "word-edit" then begin_edit(s, cx, nil) end
	elseif act == "c" or act == "edit-cell" then
		local id, pre = ev.id, "main." .. s.node_key .. "."
		if not s.visible or not s.visible.grid or not id or string.sub(id, 1, #pre) ~= pre then return true end
		local hit = grid.hit(id)
		if hit then
			local d = s.draft
			if d and d.target.paragraph == nil and hit.kind == "cell" and hit.r == d.target.row and hit.c == d.target.col then return true end
			if not M.finish(s, cx) then return true end
			preview.choose(s, hit); if act == "edit-cell" then begin_edit(s, cx, nil) end
		end
	else return false end; return true
end

function M.event(s: any, ev: UiEvent, cx: BlockCx): boolean
	if s.saving then return true end
	if s.review then if ev.ev == "action" then review_action(s, ev.act, cx) end; return true end
	local f, kind = s.destination or (s.draft and s.draft.field), ev.ev
	if kind == "edit" or kind == "focus" or kind == "undo" then
		if f and ev.id == "dock.edit." .. f.key then
			if kind == "edit" and ev.len == f.length then
				local text = input_text(f, ev.text, cx)
				if text then
					replace(f, ev.from, ev.to, text); local cur = ev.cursor
					if #text ~= #ev.text then
						local at, cr = ev.from, false
						for _, cp in utf8.codes(ev.text) do at += if cp > 0xffff then 2 else 1; if at > ev.cursor then break end; if cp == 10 and cr then cur -= 1 end; cr = cp == 13 end
					end
					f.cursor = select(2, byte_at(f, cur))
				end
			elseif kind == "undo" then field_history(f, false)
			elseif kind == "focus" then cx:frame({ { "focus", ev.id } }) end
		end
		return true
	end
	if kind == "action" then
		if ev.act == "edit-help" then s.edit_help = not s.edit_help; s.dock_cache = nil; return true end
		if ev.act == "cancel" then s.draft, s.destination = nil, nil; return true
		elseif ev.act == "apply" then if s.destination then save_file(s, cx, s.destination.text) else M.finish(s, cx) end; return true end
	end
	return s.destination ~= nil or (kind == "action" and action(s, ev, cx))
end
M.key = handle_key
return M
