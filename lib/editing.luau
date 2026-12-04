--!strict
-- The native edit session: inspect an immutable target, stage it, then publish only on Save.
local editor = require("./editor")
local grid = require("./grid")
local model = require("./model")
local native = require("./native")
local pane = require("./pane")
local preview = require("./preview")
local word = require("./word")

type State = pane.State

local function new_field(state: State, text: string, multiline: boolean?): editor.Field
	state.field_seq += 1
	return editor.field("input" .. state.gen .. "-" .. state.field_seq, text, multiline)
end

-- Commit against the inspected address and baseline, never the current selection.
local function finish(state: State, cx: BlockCx): boolean
	local d = state.draft
	if not d then return true end
	if not d.field then
		-- An empty F2 inspection may be abandoned by a click. Don't lose typed input.
		if d.seed ~= nil or #d.queue > 0 then
			cx:toast("info", "正在读取原文，请稍候，或按 Esc 取消输入。")
			return false
		end
	else
		local text = d.field.text
		if d.target.paragraph == nil and text ~= d.original and string.sub(text, 1, 1) == "=" then
			cx:toast("error", "轻编辑不支持输入公式。请修改输入，或按 Esc 取消。")
			return false
		end
		local change = editor.change(d.target, d.original :: string, text)
		if editor.commit(state.journal, change) then preview.repaint(state, change) end
	end
	state.draft = nil
	return true
end

local function history(state: State, redo: boolean): boolean
	if not pane.editableRevision(state) then return false end
	local change = editor.history(state.journal, redo)
	if not change then return false end
	preview.repaint(state, change)
	return true
end

local handle_key: (State, Key, BlockCx) -> boolean

local function begin_edit(state: State, cx: BlockCx, seed: string?, clear: boolean?): boolean
	local rev = pane.editableRevision(state)
	if not rev then return false end
	local target: editor.Target
	if state.paragraph then
		local p = state.paragraph
		target = { paragraph = p.offset, label = word.label(state.part, p) }
	else
		local ix, sel = state.visible and state.visible.grid, state.sel
		if not ix or not sel or sel.kind ~= "cell" then return false end
		local cell = grid.cell(ix, sel.r, sel.c)
		if not cell or (seed and not editor.single(seed, cx)) then return false end
		local sheet = ((state.meta :: model.Meta).sheets :: { model.Sheet })[state.sheet].name
		target = { sheet = sheet, row = cell.r, col = cell.c }
	end
	local d: editor.Draft = { target = target, seed = seed, queue = {}, original = nil, field = nil }
	state.draft = d
	local gen = state.gen
	local function inspected(raw: string?, err: string?)
		if state.draft ~= d or state.gen ~= gen or not pane.running(state, cx.pane) then return end
		if raw == nil then
			state.draft = nil
			cx:toast("error", "无法编辑 " .. editor.address(target), err)
		else
			local pending = editor.get(state.journal, target)
			d.original = raw
			d.field = new_field(state, seed or (pending and pending.text) or raw, target.paragraph ~= nil)
			if clear then finish(state, cx) end
			-- Includes fast Enter/Tab, so following keys go to the right cell even if
			-- that starts a second asynchronous inspection.
			for _, k in d.queue do handle_key(state, k, cx) end
			table.clear(d.queue)
		end
		cx:render()
	end
	local launch_error = if target.paragraph ~= nil then native.inspect_word(state.path, rev, target.paragraph, inspected)
		else native.inspect(state.path, rev, target.sheet, target.row, target.col, inspected)
	if launch_error then
		state.draft = nil
		cx:toast("error", launch_error)
	end
	return true
end

local function copy_name(state: State): string
	return (string.gsub(state.path, "%.[^%.\\/]+$", "")) .. " - 副本." .. (state.meta :: model.Meta).kind
end

local function save_file(state: State, cx: BlockCx, destination: string?): boolean
	local rev = pane.editableRevision(state)
	if not rev or not finish(state, cx) then return false end
	if destination then
		local ext = "." .. (state.meta :: model.Meta).kind
		if not string.match(destination, "%S") or string.lower(string.sub(destination, -5)) ~= ext then
			cx:toast("error", "请输入新的 " .. ext .. " 文件路径；不会覆盖已有文件。")
			return true
		end
	elseif state.journal.count == 0 then
		cx:toast("info", "没有需要保存的更改。")
		return true
	elseif (state.meta :: model.Meta).saveAsOnly then
		state.destination = new_field(state, copy_name(state))
		return true
	end
	local gen = state.gen
	state.saving = true
	local save = if (state.meta :: model.Meta).kind == "docx" then native.save_word else native.save
	local launch_error = save(state.path, rev, destination, editor.payload(state.journal), function(ok, err)
		if state.gen ~= gen or not pane.running(state, cx.pane) then return end
		state.saving = false
		if ok then
			if destination then state.path, state.name = destination, model.basename(destination) end
			state.journal, state.destination, state.review = editor.journal(nil), nil, nil
			state.phase, state.meta, state.paragraph = "render", nil, nil
			state.visible, state.previous = nil, nil
			-- A successful value-only save preserves this pane's sheet geometry.
			if state.layout then state.layout.source = nil end
			table.clear(state.blobs)
			cx:toast("success", "已保存 " .. state.name)
			preview.render(state, cx)
		else
			cx:toast("error", "保存失败，更改已保留", err)
		end
		cx:render()
	end)
	if launch_error then
		state.saving = false
		cx:toast("error", "保存失败，更改已保留", launch_error)
	end
	return true
end

local function save_as(state: State, cx: BlockCx): boolean
	if not pane.editableRevision(state) or not finish(state, cx) then return false end
	state.destination = new_field(state, copy_name(state))
	return true
end

local function review_action(state: State, act: string?, cx: BlockCx)
	local r = state.review
	if not r then return end
	if r.confirming then
		if act == "review-cancel-discard" or act == "review-close" then
			r.confirming = false
		elseif act == "review-confirm-discard" then
			state.journal = editor.journal(nil)
			state.journal.revision = pane.revision(state)
			for _, change in r.items do preview.repaint(state, change) end
			state.review = nil
			cx:toast("info", "已放弃全部修改，磁盘文件未变更。")
		end
	elseif act == "review-close" then state.review = nil
	elseif act == "review-next" then r.page = math.min(r.page + 1, math.ceil(#r.items / editor.PAGE))
	elseif act == "review-prev" then r.page = math.max(1, r.page - 1)
	elseif act == "review-discard" then r.confirming = true
	elseif act == "review-save" then save_file(state, cx, nil)
	end
end

-- Return nil only when a key belongs to the preview, not the active editor.
local function edit_key(state: State, k: Key, cx: BlockCx): boolean?
	local d, dest, name = state.draft, state.destination, k.name
	-- Desktop Tern reports its platform primary shortcut as `meta` even on Windows.
	local primary = (k.ctrl or k.meta) and not k.alt
	if state.saving then return false end
	if state.review then
		if name == "escape" then review_action(state, "review-close", cx)
		elseif not state.review.confirming and not k.alt and (name == "f12" or (primary and name == "s")) then
			if k.shift or name == "f12" then
				if save_as(state, cx) then state.review = nil end
			else save_file(state, cx, nil) end
		else return false end
		return true
	end
	if state.phase ~= "ready" then return nil end
	if (d or dest) and name == "escape" then
		state.draft, state.destination = nil, nil
		return true
	end
	if d and not d.field then
		table.insert(d.queue, k)
		return true
	end
	if dest then
		if name == "enter" or (primary and name == "s") then return save_file(state, cx, dest.text) end
		return editor.type_key(dest, k, cx)
	end
	if not pane.revision(state) or pane.conflict(state) then return nil end
	if (primary and name == "s") or (not k.alt and name == "f12") then
		if k.shift or name == "f12" then return save_as(state, cx) end
		return save_file(state, cx, nil)
	end
	if d and d.field then
		if d.target.paragraph ~= nil then
			if name == "enter" and not k.shift then return finish(state, cx) end
			return editor.type_key(d.field, k, cx)
		end
		if name == "enter" or name == "tab" then
			if finish(state, cx) then
				local delta = if k.shift then -1 else 1
				preview.move(state, cx, if name == "enter" then delta else 0, if name == "tab" then delta else 0)
			end
			return true
		end
		return editor.type_key(d.field, k, cx)
	end
	if primary and (name == "z" or name == "y") then
		return history(state, name == "y" or k.shift == true)
	end
	if state.paragraph and name == "f2" and not k.ctrl and not k.meta and not k.alt then return begin_edit(state, cx, nil) end
	local sel = state.sel
	if not sel or sel.kind ~= "cell" or k.ctrl or k.meta or k.alt then return nil end
	if name == "f2" then return begin_edit(state, cx, nil) end
	if name == "delete" then return begin_edit(state, cx, "", true) end
	if name == "enter" or name == "tab" then
		local delta = if k.shift then -1 else 1
		return preview.move(state, cx, if name == "enter" then delta else 0, if name == "tab" then delta else 0)
	end
	if k.text and k.text ~= "" and (name == "paste" or not string.find(k.text, "[%c]")) then
		return begin_edit(state, cx, k.text)
	end
	return nil
end

-- Replayed typeahead goes through exactly the same dispatch as new input.
handle_key = function(state: State, key: Key, cx: BlockCx): boolean
	local handled = edit_key(state, key, cx)
	if handled ~= nil then return handled end
	return preview.key(state, key, cx)
end

local function action(state: State, ev: UiEvent, cx: BlockCx): boolean
	local act = ev.act
	if act == "undo" or act == "redo" then
		if finish(state, cx) then history(state, act == "redo") end
	elseif act == "save-file" then
		save_file(state, cx, nil)
	elseif act == "save-as" then
		save_as(state, cx)
	elseif act == "begin-edit" then
		if not state.draft then begin_edit(state, cx, nil) end
	elseif act == "recover" and pane.conflict(state) then
		cx:copy(tern.json.encode(editor.payload(state.journal), true))
		cx:toast("success", "已复制旧版本的更改。")
	elseif act == "review" then
		if finish(state, cx) and state.journal.count > 0 then state.review = editor.review(state.journal) end
	elseif act == "word-select" or act == "word-edit" then
		local ix, id = state.visible and state.visible.word, ev.id
		if not ix or not id or not pane.editableRevision(state) then return true end
		local prefix = preview.document_prefix(state)
		if string.sub(id, 1, #prefix) ~= prefix then return true end
		local offset = string.match(id, "%.wp(%d+)$") or string.match(id, "%.wp(%d+)%.")
		local p = if offset then ix[tonumber(offset) :: number] else nil
		if not p or (state.draft and p == state.paragraph) or not finish(state, cx) then return true end
		word.mark(state.paragraph, p)
		state.paragraph = p
		if act == "word-edit" then begin_edit(state, cx, nil) end
	elseif act == "c" or act == "edit-cell" then
		local id = ev.id
		local prefix = preview.document_prefix(state)
		if not state.visible or not state.visible.grid or not id or string.sub(id, 1, #prefix) ~= prefix then return true end
		local hit = grid.hit(id)
		if hit then
			local d = state.draft
			if d and d.target.paragraph == nil and hit.kind == "cell" and hit.r == d.target.row and hit.c == d.target.col then return true end
			if not finish(state, cx) then return true end
			preview.choose(state, hit)
			if act == "edit-cell" then begin_edit(state, cx, nil) end
		end
	else
		return false
	end
	return true
end

-- Modal and field events take priority over document and toolbar actions.
local function event(state: State, ev: UiEvent, cx: BlockCx): boolean
	if state.saving then return true end
	if state.review then
		if ev.ev == "action" then review_action(state, ev.act, cx) end
		return true
	end
	local f = pane.field(state)
	if ev.ev == "edit" or ev.ev == "focus" or ev.ev == "undo" then
		if f and ev.id == editor.field_id(f) then
			if ev.ev == "edit" then editor.native(f, ev, cx)
			elseif ev.ev == "undo" then editor.field_history(f, false)
			else cx:frame({ { "focus", ev.id } }) end
		end
		return true
	end
	if ev.ev == "action" then
		if ev.act == "cancel" then
			state.draft, state.destination = nil, nil
			return true
		elseif ev.act == "apply" then
			if state.destination then save_file(state, cx, state.destination.text) else finish(state, cx) end
			return true
		end
	end
	return state.destination ~= nil or (ev.ev == "action" and action(state, ev, cx))
end

return { key = handle_key, event = event, finish = finish }
