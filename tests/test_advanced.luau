local fake = require("./fake_tern")
local env = fake.new(); __fresh(env)
local a = require("../lib/advanced")
local runtime = require("../lib/office-runtime")
local src = [[D:\财务\P&L (最终).xlsx]]
local url = "http://" .. string.rep("a",32) .. ".localhost:49412/launch/" .. string.rep("Q",43)
local cx = env.cx(1); local live = true
function cx:open(value,opts) self.target, self.window = value, opts.window end
local state = {path=src, journal={count=0}, phase="ready"}
local req, result = nil, {ok=true,url=url}
env.process = function(argv,opts)
	assert(argv[1]=="node" and #argv==2 and not string.find(table.concat(argv),src,1,true)); req=env.tern.json.decode(opts.stdin)
	return {status=if result.ok then 0 else 1, stdout=env.tern.json.encode(result)}
end
local function action(act) assert(a.action(state,act,cx,"2",function() return live end)) end
action("advanced-tern"); action("advanced-browser"); env.drain()
assert(#env.calls.process==1 and req.file==src and req.workspace==[[D:\财务]] and req.op=="direct-open")
assert(cx.target==runtime.viewerScheme.."tern/"..url and cx.window=="2")
action("advanced-browser");env.drain();assert(cx.target==runtime.viewerScheme.."browser/"..url)
state.journal.count=1;req=nil;action("advanced-browser");env.drain();assert(req==nil,"cannot launch stale on-disk contents from a dirty pane");state.journal.count=0
cx.target=nil;live=false;action("advanced-tern");env.drain();assert(cx.target==nil,"late completion from closed pane cannot open another browser");live=true;state.launching=nil
action("advanced-tern");state.path=src..".xlsx";env.drain();assert(not cx.target and not state.launching,"Save As during launch cancels the old file and unlocks the button");state.path=src
action("advanced-browser");state.journal.count=1;env.drain();assert(not cx.target and not state.launching,"edits made before a launch completes must not open stale disk content");state.journal.count=0
result={ok=false,code="EDITOR_NOT_INSTALLED",error="missing"};action("advanced-browser");env.drain();assert(state.installFor=="browser" and not state.launching)
action("advanced-cancel");assert(not state.installFor and not state.launchMessage)
action("advanced-install");assert(not state.launching,"stale install click cannot consent to a download")
result={ok=false,code="EDITOR_UPDATE_REQUIRED",error="Word 编辑组件需要更新。"};state.path=[[D:\资料\报告.doc]]
action("advanced-tern");env.drain();assert(state.installFor=="tern" and state.launchMessage==result.error and not cx.target)
local build=nil
env.process=function(argv,opts)
	if argv[1]=="python" then return {status=0,stdout=[[D:\安装目录\python.exe]]} end
	return {status=0,stdout=env.tern.json.encode({ok=true,url=url})}
end
env.tern.process.spawn=function(argv,opts) build={argv=argv,opts=opts} end
action("advanced-install");env.drain();assert(build and build.argv[4]:match("editor_setup%.py$") and build.argv[6]:match("engine$"))
build.opts.exit({status=0});env.drain();assert(cx.target==runtime.viewerScheme.."tern/"..url and not state.installFor)
-- The actual button intents differ even when Tern's link preference is the opposite.
require("../window"); local route=env.links[1];local choice,scoped,complete=nil,true,nil
local moved,closed,toasted,tab = nil,nil,nil,19
local w={hosts={current=function() return {kind="local"} end},session={pane=function(_,id) if scoped and id==1 then return {pane=1,kind="plugin",block="tern-office.doc"} end end},
	browser={call=function(_,op) choice=op;return {next=function(_,fn) complete=fn end} end},
	layout={move_to_new_tab=function(_,id,session,reveal) assert(not session and reveal.focus); moved=id;return tab end,close=function(_,id) closed=id end},
	toast=function(_,_,msg) toasted=msg end}
local function link(mode,target) return route({url=runtime.viewerScheme..mode.."/"..target,pane=1},w) end
assert(link("tern",url).handled and choice.url==url and choice.owner==1 and choice.show==false and not choice.how)
complete({ok={block=8}},nil,w);assert(moved==8 and not closed and not toasted,"only the new browser moves; the source keeps its tab")
tab=nil;link("tern",url);complete({ok={block=9}},nil,w);assert(closed==9 and toasted,"failed placement closes the parked browser")
moved=nil;link("tern",url);scoped=false;complete({ok={block=10}},nil,w);assert(not moved and closed==10,"closed source cannot leave a parked browser or reveal a stale tab");scoped=true
choice=nil
local external=0;env.process=function(argv,opts) external+=1;assert(opts.stdin==url and not string.find(table.concat(argv),url,1,true));assert(argv[1]:lower():match("system32\\windowspowershell\\v1%.0\\powershell%.exe$"));return {status=0} end
assert(link("browser",url).handled and external==1 and not choice)
for _,bad in {url.."?target=file",(url:gsub("localhost:","localhost.example.org:")),(url:gsub("49412","65536"))} do link("tern",bad);link("browser",bad) end
scoped=false;link("browser",url);link("tern",url);assert(external==1 and not choice,"foreign links and arbitrary source panes cannot launch a browser")
print("single-document launch, two browser destinations, missing-engine consent and source guards ok")
