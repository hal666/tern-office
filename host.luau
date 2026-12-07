--!strict
local advanced = require("./lib/advanced")
local edit = require("./lib/edit")
local pane_menu = require("./lib/pane_menu")
local preview = require("./lib/preview")
local view = require("./lib/view")

tern.block.define("doc", {
	features = { "edit", "undo" },
	init = function(cx, args, saved) local s = preview.new(cx.pane, args, saved); preview.render(s, cx); return s end,
	title = view.title,
	view = function(s, cx)
		pane_menu.attach(s)
		local res = view.render(s)
		local f = s.destination or (s.draft and s.draft.field)
		local id = if f then "dock.edit." .. f.key else nil
		if id ~= s.focus_id then s.focus_id = id; cx:frame({ { "focus", id or tern.json.null } }) end
		return res
	end,
	key = edit.key,
	event = function(s, ev, cx)
		if pane_menu.event(s, ev, cx) then return end
		if ev.ev == "action" and ev.act == "heading" and not s.saving and not s.review and not s.destination and not s.draft then preview.action(s, ev, cx); return end
		if edit.event(s, ev, cx) then return end
		if ev.ev == "change" then preview.resize_axis(s, ev); return end
		if ev.ev == "select" and type(ev.item) == "string" then
			local i = tonumber(ev.item); if i and i ~= s.sheet and edit.finish(s, cx) then preview.go_sheet(s, cx, i) end; return
		end
		if ev.ev ~= "action" or advanced.action(s, ev.act, cx, ev.window, preview.running) then return end
		if ev.act == "cross" then preview.toggle_cross(s) elseif edit.finish(s, cx) then preview.action(s, ev, cx) end
	end,
	save = preview.save,
})
