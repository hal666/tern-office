--!strict
-- Selection covers every rendered paragraph. Only a native edit anchor in a writable
-- document contributes an offset; negative indices are local to the displayed part.
local M = {}
local reasons = {
	header = "页眉只支持预览，不能在窗格内编辑。", footer = "页脚只支持预览，不能在窗格内编辑。",
	field = "段落含 Word 域；可以复制显示的结果，不能在窗格内修改。",
	bookmark = "段落含书签范围，不能在窗格内编辑。", comment = "段落含批注标记，不能在窗格内编辑。",
	range = "段落位于域、书签、批注或受限范围内，不能在窗格内编辑。",
	control = "内容控件中的文字不能在窗格内编辑。", link = "段落含超链接，不能在窗格内编辑。",
	drawing = "段落含绘图或嵌入对象，不能在窗格内编辑。", math = "段落含公式对象，不能在窗格内编辑。",
	note = "段落含脚注或尾注引用，不能在窗格内编辑。", pageBreak = "段落含分页符，不能在窗格内编辑。",
}
local function container_reason(cls: string?): string?
	if cls == "hf" then return "页眉和页脚只支持预览，不能在窗格内编辑。" end
	if cls == "notes" then return "脚注和尾注只支持预览，不能在窗格内编辑。" end
	if cls and string.match(cls, "^tbx%f[%W]") then return "文本框中的段落不能在窗格内编辑。" end
	return nil
end

function M.index(root: any, document_reason: string?): ({ [number]: any }, { [string]: any }?)
	local index: { [number]: any } = {}
	local named: { [string]: any }? = nil
	local ordinal = 0
	local function walk(node: any, inherited: string?)
		local p = node.p
		local reason = inherited or (p and p.wordReason and reasons[p.wordReason])
		if p and p.wordReason then p.wordReason = nil end
		if p and p.tag == "p" then
			ordinal += 1
			local key, actions = p.key, p.actions
			local digits = not reason and actions and actions.click == "word-select" and actions.dblclick == "word-edit" and type(key) == "string" and string.match(key, "^wp(%d+)$")
			local offset = if digits then tonumber(digits) else nil
			local entry = { node = node, offset = offset, ordinal = ordinal, class = p.class, reason = if offset then nil else reason or "段落含不支持在窗格内编辑的格式或特殊内容。", blank = p.wordBlank }
			p.wordBlank = nil
			index[offset or -ordinal] = entry
			if not offset then
				if key then
					-- Keep outline destinations (wh...), as well as native keys on read-only documents.
					local names = named or {}; named = names; names[key] = entry
				else p.key = "wp-read" .. ordinal end
				actions = actions or {}; p.actions = actions; actions.click, actions.dblclick = "word-select", nil
			end
			return
		end
		if node.c then
			reason = reason or (p and container_reason(p.class))
			for i = 1, #node.c do walk(node.c[i], reason) end
		end
	end
	walk(root, document_reason); return index, named
end

function M.hit(s: any, id: string?): any?
	local v = s.visible
	if not v or not v.word or not id then return nil end
	local pre = "main." .. s.node_key .. "."
	if string.sub(id, 1, #pre) ~= pre then return nil end
	for key in string.gmatch(string.sub(id, #pre + 1), "[^.]+") do
		local named = v.word_named and v.word_named[key]; if named then return named end
		local off = string.match(key, "^wp(%d+)$")
		local ord = not off and string.match(key, "^wp%-read(%d+)$")
		local entry = if off then v.word[tonumber(off) :: number] elseif ord then v.word[-(tonumber(ord) :: number)] else nil
		if entry and entry.node.p.key == key then return entry end
	end
	return nil
end

local function collect(node: any, text: { string })
	local p = node.p
	if p then
		local cls = p.class
		if cls and (string.match(cls, "^lbl%f[%W]") or string.match(cls, "^in%f[%W]")) then return end
		if p.tag == "br" then table.insert(text, "\n"); return end
		if p.text then table.insert(text, p.text) end
	end
	if node.c then for i = 1, #node.c do collect(node.c[i], text) end end
end
function M.text(entry: any): string
	local node = entry.node
	-- An empty paragraph uses a layout NBSP, unlike a real NBSP typed into a paragraph.
	-- A staged edit replaces that placeholder with the draft child, including an empty draft.
	if not node.c or #node.c == 0 then return if entry.blank then "" else node.p.text or "" end
	local text = {}; collect(node, text); return table.concat(text)
end
return M
