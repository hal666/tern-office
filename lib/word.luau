--!strict
-- Only paragraphs tagged by the renderer belong to the editable main document.
local M = {}

type ViewNode = { [string]: any }
export type Paragraph = { node: ViewNode, offset: number, ordinal: number, class: string? }
export type Index = { [number]: Paragraph }

function M.index(root: ViewNode): Index
	local by_offset: Index = {}
	local ordinal = 0
	local function walk(node: ViewNode)
		local p = node.p
		if p and p.tag == "p" then
			ordinal += 1
			local offset = if type(p.key) == "string" and p.actions and p.actions.click == "word-select"
				then tonumber(string.match(p.key, "^wp(%d+)$")) else nil
			if offset ~= nil then
				by_offset[offset] = { node = node, offset = offset, ordinal = ordinal, class = p.class }
			end
			return
		end
		for _, child in node.c or {} do walk(child) end
	end
	walk(root)
	return by_offset
end

function M.label(part: number, p: Paragraph): string
	return "第 " .. part .. " 部分 · 第 " .. p.ordinal .. " 段"
end

function M.mark(previous: Paragraph?, selected: Paragraph?)
	if previous == selected then return end
	if previous then previous.node.p.class = previous.class end
	if selected then selected.node.p.class = (selected.class or "") .. " op-word-selected" end
end

-- Apply staged text without replacing the list marker or the first-line indent.
function M.preview(children: { ViewNode }?, value: ViewNode): { ViewNode }
	local result = {}
	for _, c in children or {} do
		local class = c.p and c.p.class
		if not class or not (string.match(class, "^lbl%f[%W]") or string.match(class, "^in%f[%W]")) then break end
		table.insert(result, c)
	end
	table.insert(result, value)
	return result
end

return M
