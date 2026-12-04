-- This exercises the Tern block and window protocol, not the proprietary editor or Exchange.
local fake = require("./fake_tern")
local root = [[D:\Project's 文件]]
local file = root .. [[\办公室.UNIVER]]
local url = "http://" .. string.rep("a", 32) .. ".localhost:49812/launch/" .. string.rep("b", 43)
local function contains(text, part) return string.find(text or "", part, 1, true) ~= nil end
local function contents(n, text)
	if not n then return false end
	if n.p then
		if contains(n.p.text, text) then return true end
		for _, sp in n.p.spans or {} do if contains(sp.t, text) then return true end end
	end
	for _, child in n.c or {} do if contents(child, text) then return true end end
	return false
end
local function setup(locale)
	local env = fake.new(); env.tern.i18n = { locale = function() return locale or "en" end }; __fresh(env)
	local runtime = require("../lib/office-runtime")
	require("../lib/office-block").install(); require("../lib/office-window").install()
	local d, cx = env.blocks.workspace, env.cx(1)
	function cx:frame(ops) cx.frameOps = ops end
	function cx:open(target, opts) cx.opened, cx.openOpts = target, opts end
	function cx:status(state, opts) cx.taskState, cx.taskMsg = state, opts.msg end
	local overview = { ok = true, version = 3, file = file, units = {}, worktrees = {{ id = "wt1", name = "December review", status = "draft" }} }
	for i, kind in {"sheet", "doc", "slide", "base", "board"} do table.insert(overview.units, { id = "u" .. i, kind = kind, name = "Name of " .. kind, revision = 10 + i }) end
	local requests = {}
	local answer = function(q) return overview end
	env.process = function(argv, opts)
		assert(#argv == 2 and argv[1] == "node" and argv[2] == "runtime/cli.mjs", "No document paths, payloads or tokens in process argv")
		local q = env.tern.json.decode(opts.stdin); table.insert(requests, q)
		local result = answer(q)
		return { status = if result.ok then 0 else 1, stdout = env.tern.json.encode(result), stderr = "", timed_out = false }
	end
	local function act(s, name, value) d.event(s, { ev = "action", act = name, value = value, window = "2" }, cx) end
	local function fill(s, str)
		d.key(s, { name = "a", ctrl = true }, cx); d.key(s, { name = "paste", text = str }, cx)
	end
	return { env = env, block = d, cx = cx, run = runtime, overview = overview, requests = requests,
		act = act, fill = fill, answer = function(fn) answer = fn end }
end

-- Device namespaces and sibling-prefix paths never escape the original user selection.
do
	local a = setup(); local p = a.run.path
	assert(p([[\\?\D:\Project's 文件\办公室.UNIVER]]) == file)
	assert(a.run.folder(file) == root and a.run.folder([[D:\x.univer]]) == [[D:\]])
	assert(p([[next\x.univer]], root) == root .. [[\next\x.univer]])
	for _, invalid in { [[\\server\share\x.univer]], [[\\.\pipe\x.univer]], [[D:relative.univer]], [[D:\ok\bad.univer:stream.univer]], [[D:\ok\..\outside.univer]], [[D:\bad.\x.univer]] } do assert(not p(invalid)) end
	assert(not p(root .. [[-other\x.univer]], root) and not p([[..\outside.univer]], root) and not p([[\other\x.univer]], root))
	a.env.tern.plugin.dir = [[D:\Programs\O'Brien Office]]
	assert(contains(a.run.setupCommand(), [['D:\Programs\O''Brien Office\scripts\univer\build.py']]), "safe PowerShell single quotes")
end

-- No-args picker and explicit writes, including errors, copy and restoring inspections only.
do
	local a = setup(); local d, cx, env = a.block, a.cx, a.env
	local s = d.init(cx, {}, nil)
	assert(not s.form and #a.requests == 0)
	a.act(s,"workspace-new"); a.fill(s,file); assert(#a.requests == 0)
	a.answer(function() return {ok=false,error="File already exists; not overwritten."} end)
	a.act(s,"workspace-submit"); env.drain(); assert(s.form and contains(s.error,"not overwritten"))
	assert(a.requests[1].workspace == root and a.requests[1].file == file and a.requests[1].op == "new")
	a.act(s,"workspace-cancel"); a.act(s,"workspace-open"); a.fill(s,file)
	a.answer(function() return a.overview end); a.act(s,"workspace-submit"); env.drain()
	local page = d.view(s,cx)
	for i, kind in {"Sheet","Doc","Slide","Base","Board"} do assert(contents(page.main, kind) and contents(page.main,"rev " .. (10 + i))) end
	assert(contents(page.main,"December review") and contents(page.main,"draft")); assert(not s.form)
	a.act(s,"workspace-copy"); a.fill(s,[[..\evil.univer]]); a.act(s,"workspace-submit"); assert(#a.requests == 2 and s.error)
	a.fill(s,[[安全副本.univer]]); a.act(s,"workspace-submit"); env.drain()
	assert(a.requests[3].file == file and a.requests[3].workspace == root and a.requests[3].output == root .. [[\安全副本.univer]])
	assert(s.file == file and contains(s.notice,"original")); local saved = d.save(s)
	d.init(cx,{"--new"},saved); env.drain(); assert(a.requests[4].op == "status" and a.requests[4].file == file)
end

-- Ordinary Tern gestures issue only the scoped request that was shown. No implicit approvals.
do
	local a = setup(); local env = a.env; local s = a.block.init(a.cx,{file},nil); env.drain()
	a.act(s,"workspace-import"); assert(not s.form, "import needs a selected writable draft")
	a.act(s,"select-draft","wt1"); a.act(s,"workspace-import"); a.fill(s,"report.docx")
	env.files[root .. [[\report.docx]]] = "existing source"
	a.act(s,"workspace-submit"); env.drain()
	local q = a.requests[2]; assert(q.op == "tool" and q.tool == "import" and q.file == file and q.workspace == root)
	assert(q.args.source == root .. [[\report.docx]] and q.args.worktreeId == "wt1" and q.args.name == "report" and q.args.output == nil)
	assert(a.requests[3].op == "status" and #a.requests == 3)
	a.act(s,"workspace-approve"); a.act(s,"workspace-merge"); a.act(s,"workspace-discard"); assert(#a.requests == 3)
	a.act(s,"select-unit","u2"); a.act(s,"workspace-export"); a.fill(s,"report.docx"); a.act(s,"workspace-submit")
	assert(#a.requests == 3 and contains(s.error,"already exists"), "never replace imported source")
	a.fill(s,"reviewed.docx"); a.act(s,"workspace-submit"); env.drain()
	local e = a.requests[4]; assert(e.tool == "export" and e.args.unitId == "u2" and e.args.output == root .. [[\reviewed.docx]] and e.args.worktreeId == nil)
	a.act(s,"select-draft","wt1"); a.act(s,"workspace-unit"); a.act(s,"unit-kind","board"); a.fill(s,"Board one"); a.act(s,"workspace-submit"); env.drain()
	local u = a.requests[5]; assert(u.tool == "unit" and u.args.worktreeId == "wt1" and u.args.kind == "board" and u.args.name == "Board one")
end

-- Viewer is off until requested; no credentials are assumed or required by Luau. Explicit
-- failures remain visible without losing the offline overview. Secret is never displayed/saved.
do
	local a = setup(); local env = a.env; local s = a.block.init(a.cx,{file},nil); env.drain(); a.act(s,"select-draft","wt1")
	a.answer(function() return {ok=true,available=false,reason="Build the engine first"} end); a.act(s,"workspace-engine"); env.drain()
	assert(contents(a.block.view(s,a.cx).main,"Build the engine first")); a.act(s,"workspace-setup")
	assert(contains(a.cx.copied,"--out") and #a.requests == 2)
	a.answer(function() return {ok=false,error="Viewer SDK rejected this capability."} end); a.act(s,"workspace-viewer"); env.drain()
	assert(a.requests[3].worktreeId == "wt1" and a.requests[3].unitId == nil and not a.cx.opened and contains(s.error,"rejected"))
	assert(contents(a.block.view(s,a.cx).main,"December review"))
	a.answer(function() return {ok=true,url="https://example.com/"} end); a.act(s,"workspace-viewer"); env.drain(); assert(not a.cx.opened)
	a.answer(function() return {ok=true,url=url} end); a.act(s,"workspace-viewer"); env.drain()
	assert(a.cx.opened == a.run.viewerScheme .. url and a.cx.openOpts.window == "2")
	assert(not contains(env.tern.json.encode(a.block.view(s,a.cx)), url) and not contains(env.tern.json.encode(a.block.save(s)), url))
	a.cx.opened = nil; a.act(s,"workspace-viewer"); env.panes = {}; env.drain(); assert(not a.cx.opened, "closed block cannot open an orphan Viewer")
end

-- Local routing and ownership are checked in the window VM. Native and remote files pass
-- through; no untrusted URL can become a browser block through this plugin.
do
	local a = setup(); local env = a.env
	local host = {kind="local",name="this-pc"}; local pane = {pane=4,kind="plugin",block="tern-office.workspace"}
	local cx = { hosts={current=function() return host end}, session={ focused=function() return 4 end, pane=function(_,p) return if p == 4 then pane else nil end,
		read=function() return {kind="plugin",text="Draft 9: ready"} end }, browser={ call=function(_,op) a.browser = op; return {next=function(_,fn) fn({ok={block=5}},nil,nil) end} end },
		toast=function(_,_,text) a.toast = text end, new_block=function(_,kind,args,how) a.launch = {kind,args,how}; return 4 end }
	local route = env.routes[1]; assert(route({path=file,host="local"},cx).block == "tern-office.workspace")
	assert(not route({path=file,host="build-server"},cx) and not route({path="D:\\test.docx",host="local"},cx))
	env.commands["new-workspace"].run(cx); assert(a.launch[2][1] == "--new" and a.launch[3] == "beside")
	env.commands["open-workspace"].run(cx); assert(a.launch[2][1] == "--open")
	assert(env.exports.workspace(nil,cx,nil).text == "Draft 9: ready")
	local link = env.links[1]; assert(link({url=a.run.viewerScheme .. url,pane=4},cx).handled)
	assert(a.browser.op == "open" and a.browser.owner == 4 and a.browser.how == "beside" and a.browser.url == url)
	a.browser = nil
	for _, bad in {url .. "?out", string.gsub(url,"localhost:","localhost.example:"), string.gsub(url,"49812","65536"), string.gsub(url,"/launch/","/other/")} do
		assert(link({url=a.run.viewerScheme .. bad,pane=4},cx).handled and not a.browser)
	end
	pane.block = "tern-office.doc"; link({url=a.run.viewerScheme .. url,pane=4},cx); assert(not a.browser)
	assert(not pcall(env.exports.workspace,4,cx,nil), "native fallback is not a Univer workspace")
	host.kind = "remote"; assert(not route({path=file,host="local"},cx)); assert(not env.commands["open-workspace"].available(cx))
end

-- An explicit click, not opening the panel, restoring it, or pressing Enter, consents to
-- the optional network build. Its argv uses trusted plugin paths and failures keep logs.
do
	local a = setup("zh-CN"); local env = a.env
	local s = a.block.init(a.cx, {}, nil); local builds = {}
	assert(a.block.title(s) == "Univer 工作区" and env.commands["new-workspace"].title == "新建 Univer 工作区…")
	env.process = function(argv)
		assert(argv[1] == "python" and argv[2] == "-I")
		return {status=0, stdout="C:\\Local Apps\\Python\\python.exe\r\n", stderr="", timed_out=false}
	end
	env.tern.process.spawn = function(argv, opts) table.insert(builds, {argv=argv, opts=opts}); return {pid=77} end
	a.act(s, "workspace-install-confirm"); a.act(s, "workspace-install")
	assert(s.confirmInstall and contents(a.block.view(s,a.cx).dock, "同意下载并构建"))
	a.block.key(s, {name="enter"}, a.cx); a.act(s,"workspace-install-cancel"); assert(#env.calls.process == 0 and #builds == 0)
	a.act(s,"workspace-install"); a.act(s,"workspace-install-confirm"); env.drain()
	assert(#builds == 1 and a.cx.taskState == "working")
	local argv = builds[1].argv
	assert(#argv == 6 and argv[1] == [[C:\Local Apps\Python\python.exe]] and argv[4] == [[C:\Tern Plugins\tern-office\scripts\univer\build.py]] and argv[5] == "--out" and argv[6] == [[C:\Tern Data\tern-office\engine]])
	builds[1].opts.stderr("Registry unreachable"); env.advance(350)
	assert(contents(a.block.view(s,a.cx).main, "Registry unreachable"))
	builds[1].opts.exit({status=23}); local main = a.block.view(s,a.cx).main
	assert(a.cx.taskState == "error" and not s.busy and contents(main, "退出码 23") and contents(main,"Registry unreachable"))
end

-- PATH failure can be repaired without installing a license; don't dump arbitrary stderr.
do
	local a = setup(); a.env.tern.process.run = function() error("node not found") end
	local s = a.block.init(a.cx,{file},nil); assert(not s.busy and contains(s.error,"Node.js 22.19+"))
end
print("workspace scope, exchange gestures and Viewer handoff ok")
