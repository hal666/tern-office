--!strict
-- The workbook journal contains only inspected, committed edits to one source revision.
-- Preview nodes and in-progress native input fields never become the source of a cell value.
local grid = require("./grid")
local M = {}

export type Change = { sheet: string, row: number, col: number, original: string, text: string }
type Step = { change: Change, before: string }
export type Journal = { revision: string?, entries: { [string]: Change }, count: number, undo: { Step }, redo: { Step } }

function M.journal(saved: Journal?): Journal
	return saved or { revision = nil, entries = {}, count = 0, undo = {}, redo = {} }
end

local function key(sheet: string, row: number, col: number): string
	return sheet .. ":" .. row .. ":" .. col
end

function M.get(j: Journal, sheet: string, row: number, col: number): Change?
	return j.entries[key(sheet, row, col)]
end

local function set(j: Journal, change: Change, text: string)
	local k = key(change.sheet, change.row, change.col)
	if text == change.original then
		if j.entries[k] then
			j.entries[k] = nil
			j.count -= 1
		end
	else
		if not j.entries[k] then j.count += 1 end
		j.entries[k] = if text == change.text then change else {
			sheet = change.sheet, row = change.row, col = change.col, original = change.original, text = text,
		}
	end
end

local function push<T>(stack: { T }, item: T)
	if #stack == 100 then table.remove(stack, 1) end
	table.insert(stack, item)
end

function M.commit(j: Journal, change: Change): boolean
	local previous = M.get(j, change.sheet, change.row, change.col)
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
		if a.sheet ~= b.sheet then return a.sheet < b.sheet end
		return if a.row ~= b.row then a.row < b.row else a.col < b.col
	end)
	return { items = items, page = 1, confirming = false }
end

function M.payload(j: Journal): { any }
	local result: { any } = table.create(j.count)
	for _, change in j.entries do
		table.insert(result, { sheet = change.sheet, row = change.row, col = change.col, text = change.text })
	end
	return result
end

-- A part can be revisited or contain repeated frozen rows. Preserve its styled/clipped
-- representation by reference, only for the currently visible cells that actually change.
export type Overlays = { [string]: { text: string?, title: string?, children: any } }
function M.paint(ix: grid.Index?, overlays: Overlays, j: Journal, sheet: string, row: number, col: number)
	if not ix then return end
	local cell = grid.cell(ix, row, col)
	if not cell or cell.r ~= row or cell.c ~= col then return end
	local node, k = cell.node, cell.node.p.key
	local change, old = M.get(j, sheet, row, col), overlays[k]
	if change then
		if not old then overlays[k] = { text = node.p.text, title = node.p.title, children = node.c } end
		node.p.text, node.p.title = nil, change.text
		node.c = { tern.ui.el("span", { key = "draft", class = "op-dirty-value", text = change.text }) }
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
export type Field = { key: string, text: string, cursor: number, length: number, anchor: number?, undo: { Snapshot }, redo: { Snapshot } }
export type Draft = { sheet: string, row: number, col: number, seed: string?, queue: { Key }, original: string?, field: Field? }

function M.field(id: string, text: string): Field
	local n = units(text)
	return { key = id, text = text, cursor = n, length = n, anchor = nil, undo = {}, redo = {} }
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

function M.native(f: Field, ev: UiEvent, cx: BlockCx)
	if ev.len ~= f.length or not M.single(ev.text, cx) then return end
	replace(f, ev.from, ev.to, ev.text)
	local _, pos = byte_at(f, ev.cursor)
	f.cursor = pos
end

function M.type_key(f: Field, k: Key, cx: BlockCx): boolean
	local name, caret = k.name, f.cursor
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
	elseif k.text and k.text ~= "" then
		if M.single(k.text, cx) then replace(f, lo, hi, k.text) end
	else
		return false
	end
	return true
end

return M
