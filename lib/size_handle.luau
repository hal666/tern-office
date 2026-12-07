--!strict
local M = {}
local emptyPanes = { { k = "el", p = { tag = "span" } }, { k = "el", p = { tag = "span" } } }
local axes: { [string]: any } = {
	col = { total = 2500, step = 4, min = 12, max = 2400, stops = { 12 / 2500, 100 / 2500 } },
	row = { total = 625, step = 2, min = 8, max = 600, stops = { 8 / 625, 25 / 625 } },
}

function M.mount(head: any, axis: string, px: number)
	local a = axes[axis]; local frac = px / a.total
	local stops = if px >= a.min then a.stops else { frac, a.stops[2] }
	local ch = head.c
	if ch then
		for i = #ch, 1, -1 do
			local c = ch[i]
			if c.p and c.p.key == "size" then c.p.sizes[1], c.p.sizes[2], c.p.min = frac, 1 - frac, stops; return end
		end
	else ch = {}; head.c = ch end
	local p = head.p
	if p.actions then
		table.insert(ch, { k = "el", p = { tag = "span", key = p.key, class = "op-axis-label", text = p.text, actions = p.actions } })
		p.text, p.actions = nil, nil
	end
	table.insert(ch, { k = "split", c = emptyPanes, p = { key = "size", dir = if axis == "col" then "row" else "col", sizes = { frac, 1 - frac }, min = stops } })
end

function M.pixels(axis: string, value: any, current: number?): number?
	local a = axes[axis]; local frac = if a and type(value) == "table" then value[1] else nil
	if type(frac) ~= "number" or not (frac >= 0 and frac <= 1) then return nil end
	return math.clamp(math.round(frac * a.total / a.step) * a.step, if current then math.min(current, a.min) else a.min, a.max)
end
return M
