--!strict
local edit, grid, preview = require("./edit"), require("./grid"), require("./preview")
local M = {}

-- A Tern actions.menu pick is an ordinary action on its originating node. Use a
-- distinct action namespace: a stale target must never act like a dock button.
local EDIT = { id = "target=begin-edit", label = "编辑", keys = "F2" }
local COPY = { id = "target=copy-selection", label = "复制文本", keys = { "ctrl", "C" } }
local REVIEW = { id = "target=review", label = "审阅未保存修改" }
local HIDE_COPY = { id = "copy", hidden = true } -- Tern's default Copy copies href on links.
local CLEAN = { writable = { EDIT, COPY, HIDE_COPY }, readonly = { COPY, HIDE_COPY } }
local DIRTY = { writable = { EDIT, COPY, REVIEW, HIDE_COPY }, readonly = { COPY, REVIEW, HIDE_COPY } }
local BUSY: any = {}

local function bind(node: any, menu: any)
	local p = node.p
	if p.actions then p.actions.menu = menu elseif menu then p.actions = { menu = menu } end
end

function M.attach(s: any)
	local part = s.visible
	if s.phase ~= "ready" or not part or s.review then return end
	local menus = if s.saving or s.loading or s.destination then BUSY elseif s.journal.count > 0 then DIRTY else CLEAN
	local writable = menus ~= BUSY and preview.editable_revision(s) ~= nil
	-- Selection, focus, zoom and typing don't change another target's menu.
	-- Keep this on the part so returning to a cached part is cheap too.
	if part.menu_set == menus and part.menu_writable == writable then return end
	if part.word then
		for _, p in part.word do
			bind(p.node, if writable and not edit.target_reason(s, p, nil) then menus.writable else menus.readonly)
		end
	elseif part.grid then
		local cell: any = {}
		for _, row in part.grid.row_nodes do
			for _, node in row do
				cell.node = node
				bind(node, if writable and not edit.target_reason(s, nil, cell) then menus.writable else menus.readonly)
			end
		end
	end
	part.menu_set, part.menu_writable = menus, writable
end

function M.event(s: any, ev: UiEvent, cx: BlockCx): boolean
	if ev.ev ~= "action" or ev.act ~= "target" then return false end
	local id, act, part = ev.id, ev.value, s.visible
	if not id or s.phase ~= "ready" or not part or s.loading or s.saving or s.destination or s.review then return true end
	if act ~= "copy-selection" and act ~= "begin-edit" and not (act == "review" and s.journal.count > 0) then return true end
	-- Right-clicking does not send a preceding primary click. Resolve before
	-- selecting, then check selection again: finish can refuse an invalid draft.
	if part.word then
		local p = preview.word_hit(s, id); if not p then return true end
		edit.event(s, { ev = "action", act = "word-select", id = id }, cx)
		if s.paragraph ~= p then return true end
	elseif part.grid then
		local pre = "main." .. s.node_key .. "."; if string.sub(id, 1, #pre) ~= pre then return true end
		local hit = grid.hit(id); if not hit or hit.kind ~= "cell" then return true end
		local cell = grid.cell(part.grid, hit.r, hit.c)
		if not cell or cell.r ~= hit.r or cell.c ~= hit.c or string.sub(id, -(#cell.node.p.key + 1)) ~= "." .. cell.node.p.key then return true end
		edit.event(s, { ev = "action", act = "c", id = id }, cx)
		local sel = s.sel; if not sel or sel.kind ~= "cell" or sel.r ~= hit.r or sel.c ~= hit.c then return true end
	else return true end
	if act == "begin-edit" and not edit.can_edit_selection(s) then return true end
	edit.event(s, { ev = "action", act = act, id = id }, cx); return true
end

return M
