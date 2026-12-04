--!strict
-- A journal is bound to one package revision. Its baseline comes from the writer's
-- inspection, never from formatted preview nodes or an in-progress input field.
local grid = require("./grid")
local word = require("./word")
local M = {}

type Cell = { paragraph: nil, sheet: string, row: number, col: number }
type Paragraph = { paragraph: number, label: string }
export type Target = Cell | Paragraph
type Values = { original: string, text: string }
export type Change = (Cell & Values) | (Paragraph & Values)
type Step = { change: Change, before: string }
export type Journal = { revision: string?, entries: { [string]: Change }, count: number, undo: { Step }, redo: { Step } }

function M.journal(saved: Journal?): Journal
	return saved or { revision = nil, entries = {}, count = 0, undo = {}, redo = {} }
end

local function key(target: Target): string
	if target.paragraph ~= nil then return "wp" .. target.paragraph end
	return target.sheet .. ":" .. target.row .. ":" .. target.col
end

function M.address(target: Target, with_sheet: boolean?): string
	if target.paragraph ~= nil then return target.label end
	return (if with_sheet then target.sheet .. "!" else "") .. grid.address(target.row, target.col)
end

function M.get(j: Journal, target: Target): Change?
	return j.entries[key(target)]
end

function M.change(target: Target, original: string, text: string): Change
	if target.paragraph ~= nil then
		return { paragraph = target.paragraph, label = target.label, original = original, text = text }
	end
	return { sheet = target.sheet, row = target.row, col = target.col, original = original, text = text }
end

local function set(j: Journal, change: Change, text: string)
	local k = key(change)
	if text == change.original then
		if j.entries[k] then
			j.entries[k] = nil
			j.count -= 1
		end
	else
		if not j.entries[k] then j.count += 1 end
		j.entries[k] = if text == change.text then change else M.change(change, change.original, text)
	end
end

local function push<T>(stack: { T }, item: T)
	if #stack == 100 then table.remove(stack, 1) end
	table.insert(stack, item)
end

function M.commit(j: Journal, change: Change): boolean
	local previous = M.get(j, change)
	local before = if previous then previous.text else change.original
	if before == change.text then return false end
	push(j.undo, { change = change, before = before })
	table.clear(j.redo)
	set(j, change, change.text)
	return true
end

function M.history(j: Journal, redo: boolean): Change?
	local step = table.remove(if redo then j.redo else j.undo)
	if not step then return nil end
	push(if redo then j.undo else j.redo, step)
	set(j, step.change, if redo then step.change.text else step.before)
	return step.change
end

export type Review = { items: { Change }, page: number, confirming: boolean }
M.PAGE = 8

function M.review(j: Journal): Review
	local items: { Change } = table.create(j.count)
	for _, c in j.entries do table.insert(items, c) end
	table.sort(items, function(a, b)
		if a.paragraph ~= nil and b.paragraph ~= nil then return a.paragraph < b.paragraph end
		if a.paragraph ~= nil or b.paragraph ~= nil then return a.paragraph ~= nil end
		if a.sheet ~= b.sheet then return a.sheet < b.sheet end
		return if a.row ~= b.row then a.row < b.row else a.col < b.col
	end)
	return { items = items, page = 1, confirming = false }
end

function M.payload(j: Journal): { any }
	local result: { any } = table.create(j.count)
	for _, change in j.entries do
		if change.paragraph ~= nil then
			table.insert(result, { paragraph = change.paragraph, text = change.text })
		else
			table.insert(result, { sheet = change.sheet, row = change.row, col = change.col, text = change.text })
		end
	end
	return result
end

-- Only visible edits keep a reference to the original styled preview.
export type Overlays = { [string]: { text: string?, title: string?, children: any } }
function M.paint(node: { [string]: any }, overlays: Overlays, j: Journal, target: Target)
	local k = node.p.key
	local change, old = M.get(j, target), overlays[k]
	if change then
		if old then
			node.c[#node.c].p.text = change.text
		else
			overlays[k] = { text = node.p.text, title = node.p.title, children = node.c }
			local value = tern.ui.el("span", { key = "draft", class = if target.paragraph ~= nil then "op-word-value" else "op-dirty-value", text = change.text })
			node.c = if target.paragraph ~= nil then word.preview(node.c, value :: any) else { value }
		end
		node.p.text = nil
		if target.paragraph == nil then node.p.title = change.text end
	elseif old then
		node.p.text, node.p.title, node.c = old.text, old.title, old.children
		overlays[k] = nil
	end
end

-- Native Tern offsets are UTF-16, Luau string slices are UTF-8 byte positions.
local function units(text: string): number
	local n = 0
	for _, cp in utf8.codes(text) do n += if cp > 0xffff then 2 else 1 end
	return n
end

type Snapshot = { text: string, cursor: number, length: number }
export type Field = { key: string, text: string, cursor: number, length: number, anchor: number?, multiline: boolean?, undo: { Snapshot }, redo: { Snapshot } }
export type Draft = { target: Target, seed: string?, queue: { Key }, original: string?, field: Field? }

function M.field(id: string, text: string, multiline: boolean?): Field
	local n = units(text)
	return { key = id, text = text, cursor = n, length = n, anchor = nil, multiline = multiline, undo = {}, redo = {} }
end

function M.field_id(f: Field): string
	return "dock.edit." .. f.key
end

local function byte_at(f: Field, pos: number): (number, number)
	if pos <= 0 then return 1, 0 end
	if pos >= f.length then return #f.text + 1, f.length end
	local n = 0
	for b, cp in utf8.codes(f.text) do
		local after = n + (if cp > 0xffff then 2 else 1)
		if after > pos then return b, n end
		n = after
	end
	return #f.text + 1, f.length
end

local function replace(f: Field, first: number, last: number, text: string)
	local b1, u1 = byte_at(f, first)
	local b2, u2 = byte_at(f, last)
	local n = units(text)
	if b1 ~= b2 or n > 0 then
		push(f.undo, { text = f.text, cursor = f.cursor, length = f.length })
		table.clear(f.redo)
		f.text = string.sub(f.text, 1, b1 - 1) .. text .. string.sub(f.text, b2)
		f.length += n - (u2 - u1)
	end
	f.cursor, f.anchor = u1 + n, nil
end

function M.field_history(f: Field, redo: boolean): boolean
	local previous = table.remove(if redo then f.redo else f.undo)
	if not previous then return false end
	push(if redo then f.undo else f.redo, { text = f.text, cursor = f.cursor, length = f.length })
	f.text, f.cursor, f.length, f.anchor = previous.text, previous.cursor, previous.length, nil
	return true
end

function M.single(text: string, cx: BlockCx): boolean
	if string.find(text, "[%c]") then
		cx:toast("error", "仅支持单个单元格或一行路径；请移除制表符、换行或其他控制字符。")
		return false
	end
	return true
end

local function input_text(f: Field, text: string, cx: BlockCx): string?
	if not f.multiline then return if M.single(text, cx) then text else nil end
	if string.find(text, "[%z\1-\8\11\12\14-\31]") then
		cx:toast("error", "段落中只能输入文字、制表符和换行。")
		return nil
	end
	return if string.find(text, "\r", 1, true) then (string.gsub(text, "\r\n?", "\n")) else text
end

function M.native(f: Field, ev: UiEvent, cx: BlockCx)
	if ev.len ~= f.length then return end
	local text = input_text(f, ev.text, cx)
	if not text then return end
	replace(f, ev.from, ev.to, text)
	local cursor = ev.cursor
	-- A Windows paste can contain CRLF. Its native cursor is in the unnormalized edit.
	if #text ~= #ev.text then
		local at, cr = ev.from, false
		for _, cp in utf8.codes(ev.text) do
			at += if cp > 0xffff then 2 else 1
			if at > ev.cursor then break end
			if cp == 10 and cr then cursor -= 1 end
			cr = cp == 13
		end
	end
	f.cursor = select(2, byte_at(f, cursor))
end

-- Logical line bounds when Tern's native caret navigation is switched off.
local function line_at(f: Field, caret: number): (number, number, number)
	local at, first, previous = 0, 0, 0
	for _, cp in utf8.codes(f.text) do
		if cp == 10 then
			if at >= caret then return first, at, previous end
			previous, first = first, at + 1
		end
		at += if cp > 0xffff then 2 else 1
	end
	return first, f.length, previous
end

function M.type_key(f: Field, k: Key, cx: BlockCx): boolean
	local name, caret = k.name, f.cursor
	if f.multiline and not k.alt and (name == "home" or name == "end" or name == "up" or name == "down") then
		local pos: number
		if k.ctrl or k.meta then
			if name ~= "home" and name ~= "end" then return false end
			pos = if name == "home" then 0 else f.length
		else
			local first, last, previous = line_at(f, caret)
			if name == "home" then pos = first
			elseif name == "end" then pos = last
			elseif name == "up" then pos = if first == 0 then 0 else math.min(previous + caret - first, first - 1)
			elseif last == f.length then pos = last
			else
				local _, next_end = line_at(f, last + 1)
				pos = math.min(last + 1 + caret - first, next_end)
			end
		end
		f.anchor, f.cursor = if k.shift then (f.anchor or caret) else nil, select(2, byte_at(f, pos))
		return true
	end
	local a = f.anchor or caret
	local lo, hi = math.min(a, caret), math.max(a, caret)
	if (k.ctrl or k.meta) and not k.alt then
		if name == "a" then
			f.anchor, f.cursor = 0, f.length
			return true
		elseif name == "z" or name == "y" then
			return M.field_history(f, name == "y" or k.shift == true)
		elseif (name == "c" or name == "x") and lo ~= hi then
			local from, to = byte_at(f, lo), byte_at(f, hi)
			cx:copy(string.sub(f.text, from, to - 1))
			if name == "x" then replace(f, lo, hi, "") end
			return true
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
		if lo == hi then
			if name == "backspace" then lo = caret - 1
			elseif hi < f.length then hi += if utf8.codepoint(f.text, (byte_at(f, caret))) > 0xffff then 2 else 1 end
		end
		replace(f, lo, hi, "")
	elseif f.multiline and ((name == "enter" and k.shift) or name == "tab") then
		replace(f, lo, hi, if name == "tab" then "\t" else "\n")
	elseif k.text and k.text ~= "" then
		local text = input_text(f, k.text, cx)
		if text then replace(f, lo, hi, text) end
	else
		return false
	end
	return true
end

return M
