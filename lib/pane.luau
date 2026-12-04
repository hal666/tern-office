--!strict
-- State shared by the native preview, its editing controls, and async operations.
local editor = require("./editor")
local grid = require("./grid")
local grid_size = require("./grid_size")
local model = require("./model")
local word = require("./word")

local M = {}

type SheetLayout = { source: string?, sheets: { [string]: grid_size.Sizes } }

export type PartView = {
	part: model.Part,
	node: { [string]: any },
	class: string,
	grid: grid.Index?,
	sheet: string?,
	word: word.Index?,
	overlays: editor.Overlays,
	reusable: boolean,
}

export type State = {
	path: string,
	name: string,
	phase: "render" | "ready" | "error",
	error: string?,
	dir: string?,
	meta: model.Meta?,
	sheet: number,
	part: number,
	zoom: number,
	layout: SheetLayout?, -- preview geometry, separate from the file-edit journal
	outline: boolean,
	heading: number?,
	locate_heading: model.LocateHeading?,
	outline_panel: Node?,
	outline_active: number?,
	visible: PartView?,
	previous: PartView?,
	node_key: string,
	blobs: { [string]: string },
	gen: number,
	sel: grid.Sel?,
	paragraph: word.Paragraph?,
	cross: boolean, -- crosshair over the active cell's row and column
	journal: editor.Journal,
	draft: editor.Draft?,
	destination: editor.Field?,
	field_seq: number,
	focus_id: string?,
	saving: boolean,
	loading: boolean,
	launching: boolean?,
	installFor: string?,
	launchMessage: string?,
	review: editor.Review?,
}

-- The shared crosshair preference lives in tern.kv, not in the saved pane.
M.CROSS_KEY = "crosshair"
local panes: { [number]: State } = setmetatable({}, { __mode = "v" }) :: any

type Saved = {
	path: string?, sheet: number?, part: number?, zoom: number?, outline: boolean?, journal: editor.Journal?,
	layout: SheetLayout?,
}

function M.new(paneId: number, args: { string }, saved: Saved?): State
	local path = (saved and saved.path) or args[1]
	local state: State = {
		path = path or "",
		name = if path then model.basename(path) else "Office 预览",
		phase = "render",
		sheet = (saved and saved.sheet) or 0, -- 0: the workbook's active sheet
		part = (saved and saved.part) or 1,
		zoom = (saved and saved.zoom) or 100,
		layout = if saved then saved.layout else nil,
		outline = (saved and saved.outline) or false,
		node_key = "p",
		blobs = {}, gen = 0,
		cross = select(2, pcall(tern.kv.get, M.CROSS_KEY)) == true,
		journal = editor.journal(saved and saved.journal),
		field_seq = 0,
		saving = false, loading = false,
	}
	panes[paneId] = state
	return state
end

function M.running(state: State, paneId: number): boolean
	if panes[paneId] ~= state then return false end
	for _, p in tern.pane.list() do
		if p.pane == paneId then return true end
	end
	return false
end

function M.save(state: State)
	return {
		path = state.path,
		sheet = state.sheet,
		part = state.part,
		zoom = state.zoom,
		layout = state.layout,
		outline = state.outline,
		journal = if state.journal.count > 0 or #state.journal.redo > 0 then state.journal else nil,
	}
end

function M.field(state: State): editor.Field?
	return state.destination or (state.draft and state.draft.field)
end

function M.revision(state: State): string?
	local meta = state.meta
	if not meta or (meta.kind ~= "xlsx" and meta.kind ~= "docx") or meta.readonlyReason then return nil end
	local ext = string.lower(string.match(state.path, "%.([%w]+)$") or "")
	return if ext == meta.kind or (ext == "doc" and meta.kind == "docx") or (ext == "xls" and meta.kind == "xlsx") then meta.revision else nil
end

function M.conflict(state: State): boolean
	return state.journal.count > 0 and state.journal.revision ~= M.revision(state)
end

function M.canOpenEditor(state: State): boolean
	local ext = string.lower(string.match(state.path, "%.([%w]+)$") or "")
	return ext == "doc" or ext == "docx" or ext == "xls" or ext == "xlsx"
end

function M.editBusy(state: State): boolean
	return state.loading == true or state.saving == true
end

function M.editableRevision(state: State): string?
	if state.phase ~= "ready" or M.editBusy(state) then return nil end
	local rev = M.revision(state)
	return if state.journal.count > 0 and state.journal.revision ~= rev then nil else rev
end

-- A launch callback checks for changes in the native pane, not its own launching flag.
function M.launchBusy(state: State): boolean
	return M.editBusy(state) or state.draft ~= nil or state.destination ~= nil or state.journal.count > 0
end

return M
