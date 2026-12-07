--!strict
local M = { ZOOMS = { 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200 } }
function M.tabs(meta: any): { number } local out = {}; for i, s in meta.sheets or {} do if s.state ~= "veryHidden" then table.insert(out, i) end end; return out end
function M.first_sheet(meta: any): number local tabs, a = M.tabs(meta), (meta.active or 0) + 1; for _, i in tabs do if i == a then return i end end; return tabs[1] or 1 end
function M.parts(meta: any, sheet: number): { any } if meta.kind ~= "xlsx" then return meta.parts or {} end; local s = (meta.sheets or {})[sheet]; return if s then s.parts else {} end
function M.clamp(n: number, lo: number, hi: number): number return if hi < lo then lo else math.max(lo, math.min(hi, n)) end
function M.step_sheet(meta: any, sheet: number, delta: number): number
	local tabs = M.tabs(meta); if #tabs == 0 then return sheet end
	local at = 1; for i, s in tabs do if s == sheet then at = i; break end end
	return tabs[((at - 1 + delta) % #tabs) + 1]
end
function M.zoom_step(z: number, dir: number): number
	local lv = M.ZOOMS
	if dir > 0 then for _, v in lv do if v > z then return v end end; return lv[#lv] end
	for i = #lv, 1, -1 do if lv[i] < z then return lv[i] end end; return lv[1]
end
function M.heading_locator(outline: { any })
	local pending: { [number]: { number } }, paths: { [number]: string } = {}, {}
	for i, h in outline do local g = pending[h.part] or {}; pending[h.part] = g; table.insert(g, i) end
	return function(node: any, index: number): string?
		local hit = paths[index]; if hit then return hit end
		local group = pending[outline[index].part]
		if group then
			pending[outline[index].part] = nil; local wanted: { [string]: number }, left, trail = {}, #group, {}
			for _, i in group do wanted[outline[i].key] = i end
			local function walk(ch: { any }, d: number)
				for i = 1, #ch do
					local c = ch[i]; local k = c.p and c.p.key; trail[d] = k or (i - 1)
					local id = k and wanted[k]; if id then paths[id] = table.concat(trail, ".", 1, d); wanted[k] = nil; left -= 1 end
					if c.c and left > 0 then walk(c.c, d + 1) end; if left == 0 then break end
				end
			end
			if node.c then walk(node.c, 1) end
		end
		return paths[index]
	end
end
function M.attach(node: any, blobs: { [string]: string })
	if node.k == "image" and node.p and node.p.src then node.p.blob, node.p.src = blobs[node.p.src], nil end
	if node.c then for i = 1, #node.c do M.attach(node.c[i], blobs) end end
end
function M.basename(path: string): string return string.match(path, "([^/\\]+)$") or path end
return M
