--!strict
local runtime = require("./office-runtime")
local t = require("./office-text")
local M = {}

local function localWorkspace(cx: WindowCx, id: number?): boolean
	if id == nil or cx.hosts:current().kind ~= "local" then return false end
	local pane = cx.session:pane(id)
	return pane ~= nil and pane.kind == "plugin" and pane.block == runtime.kind
end

function M.install()
	tern.route.open(function(req, cx)
		if tern.runtime.os ~= "windows" or runtime.ext(req.path) ~= "univer" then return nil end
		local host = cx.hosts:current()
		if host.kind ~= "local" or (req.host ~= "local" and req.host ~= host.name) then return nil end
		if not runtime.path(req.path) then return nil end
		return { block = runtime.kind, args = { req.path } }
	end)

	-- BlockCx cannot open a browser block. The host sends this private link to the window
	-- that initiated the action; never place the one-use launch URL in argv, kv, or a view.
	tern.route.link(function(link, cx)
		local prefix = runtime.viewerScheme
		if string.sub(link.url, 1, #prefix) ~= prefix then return nil end
		local url = string.sub(link.url, #prefix + 1)
		if not localWorkspace(cx, link.pane) or not runtime.viewerUrl(url) then
			cx:toast("error", t("Viewer link rejected", "Viewer 链接被拒绝"), t("Open Univer Viewer from its local workspace pane.", "请从本机的 Univer 工作区打开 Viewer。"))
			return { handled = true }
		end
		cx.browser:call({ op = "open", owner = link.pane, url = url, how = "beside" }):next(function(result, err, fresh)
			if fresh and (err or not result or not result.ok) then
				fresh:toast("error", t("Tern could not open the Viewer browser block", "无法打开 Viewer 浏览器窗格"), t("Close any failed browser block and choose Open Univer Viewer again for a fresh link.", "关闭失败的浏览器窗格，再次选择「打开 Univer Viewer」以获取新链接。"))
			end
		end)
		return { handled = true }
	end)

	for _, entry in { { "open-workspace", t("Open Univer workspace…", "打开 Univer 工作区…"), "--open" }, { "new-workspace", t("New Univer workspace…", "新建 Univer 工作区…"), "--new" } } do
		tern.command({
			id = entry[1], title = entry[2], icon = "file",
			available = function(cx) return tern.runtime.os == "windows" and cx.hosts:current().kind == "local" end,
			run = function(cx)
				if tern.runtime.os ~= "windows" or cx.hosts:current().kind ~= "local" then
					cx:toast("error", t("Choose a local Windows session for Tern Office.", "请先选择本机 Windows 会话。")); return
				end
				if not cx:new_block(runtime.kind, { entry[3] }, "beside") then cx:toast("error", t("The Tern Office workspace block is not installed on this host.", "此主机未安装 Univer 工作区块。")) end
			end,
		})
	end

	-- Read exactly what a real workspace pane is showing. The separate MCP server owns
	-- provider tools; Carly has no raw provider, launch URL or approval export here.
	tern.carly.export("workspace", {
		sig = "(pane?: number) -> {pane: number, text: string}",
		doc = "Read a local Tern Office workspace's visible overview, draft states and errors. Defaults to the focused pane. To review a draft, the user opens it in Univer Viewer.",
	}, function(pane: number?, cx: WindowCx, _call: ExportCall)
		local id = pane or cx.session:focused()
		if not localWorkspace(cx, id) then error("Select an open Tern Office workspace pane.") end
		local block = cx.session:read(id :: number)
		if type(block) ~= "table" or block.kind ~= "plugin" then error("The workspace pane is no longer available.") end
		return { pane = id, text = block.text }
	end)
end

return M
