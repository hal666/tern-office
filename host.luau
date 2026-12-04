--!strict
-- Native Word/Excel block; the full editor is started only by an explicit button.
--
-- The bundled Windows x64 renderer (run through tern.process.run) turns the file into part files of
-- view nodes in <data>/cache; the block shows one part at a time and sends the part's pictures
-- as blobs. For revisioned .docx/.xlsx files, the editor stages inspected paragraph / cell
-- text in a local journal. Only Save and Save As write a file.

local advanced = require("./lib/advanced")
local editing = require("./lib/editing")
local editor = require("./lib/editor")
local pane = require("./lib/pane")
local preview = require("./lib/preview")
local view = require("./lib/view")

type State = pane.State

local doc: BlockDef<State> = {
	features = { "edit", "undo" },
	init = function(cx, args, saved)
		local state = pane.new(cx.pane, args, saved)
		preview.render(state, cx)
		return state
	end,

	title = view.title,

	view = function(state, cx)
		local result = view.render(state)
		local f = pane.field(state)
		local id = if f then editor.field_id(f) else nil
		if id ~= state.focus_id then
			state.focus_id = id
			cx:frame({ { "focus", id or tern.json.null } })
		end
		return result
	end,

	key = editing.key,

	event = function(state, ev, cx)
		if editing.event(state, ev, cx) then return end
		if ev.ev == "change" then
			preview.resize_axis(state, ev)
			return
		end
		if ev.ev == "select" and type(ev.item) == "string" then
			local i = tonumber(ev.item)
			if i and i ~= state.sheet and editing.finish(state, cx) then
				preview.go_sheet(state, cx, i)
			end
			return
		end
		if ev.ev ~= "action" then
			return
		end
		if advanced.action(state, ev.act, cx, ev.window, pane.running) then return end
		if ev.act == "cross" then
			preview.toggle_cross(state)
		elseif editing.finish(state, cx) then
			preview.action(state, ev, cx)
		end
	end,

	save = pane.save,
}

tern.block.define("doc", doc)
