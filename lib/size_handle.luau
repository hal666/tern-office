--!strict
-- The two empty panes form a fixed CSS-pixel ruler; only their shared divider takes input.
local M = {}

type Node = { [string]: any }
local emptyPanes = { { k = "el", p = { tag = "span" } }, { k = "el", p = { tag = "span" } } }
-- Pane space excluding the divider. Keep in step with the two box lengths in chrome.css.
local function ruler(total: number, step: number, min: number, max: number)
	return { total = total, step = step, min = min, max = max, stops = { min / total, 1 - max / total } }
end
local axes: { [string]: typeof(ruler(1, 1, 0, 1)) } = {
	col = ruler(2500, 4, 12, 2400),
	row = ruler(625, 2, 8, 600),
}

function M.mount(head: Node, axis: string, px: number)
	local a = axes[axis]
	local fraction = px / a.total
	-- Existing workbooks can contain a track smaller than our minimum drag size.
	local stops = if px >= a.min then a.stops else { fraction, a.stops[2] }
	local children = head.c
	if children then
		for _, child in children do
			if child.p and child.p.key == "size" then
				local sizes = child.p.sizes
				sizes[1], sizes[2] = fraction, 1 - fraction
				child.p.min = stops
				return
			end
		end
	else
		children = {}
		head.c = children
	end
	-- Tern also sends the closest ancestor's click after a split drag. Make the original
	-- header action a sibling, not an ancestor, so resizing doesn't change selection.
	local p = head.p
	if p.actions then
		table.insert(children, {
			k = "el", p = { tag = "span", key = p.key, class = "op-axis-label", text = p.text, actions = p.actions },
		})
		p.text, p.actions = nil, nil
	end
	table.insert(children, {
		k = "split", c = emptyPanes, p = {
			key = "size", dir = if axis == "col" then "row" else "col", sizes = { fraction, 1 - fraction },
			min = stops,
		},
	})
end

function M.pixels(axis: string, value: any, current: number?): number?
	local a = axes[axis]
	if not a or type(value) ~= "table" then return nil end
	local fraction = value[1]
	if type(fraction) ~= "number" or not (fraction >= 0 and fraction <= 1) then return nil end
	local min = if current then math.min(current, a.min) else a.min
	return math.clamp(math.round(fraction * a.total / a.step) * a.step, min, a.max)
end

return M
