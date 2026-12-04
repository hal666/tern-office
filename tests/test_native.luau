-- Installation and process failures: only the renderer in this Windows x64 plugin may run.

local fake = require("./fake_tern")

local function eq(a: any, b: any, what: string)
	if a ~= b then
		error(string.format("%s: expected %s, got %s", what, tostring(b), tostring(a)), 2)
	end
end

local DIR = [[\\?\C:\Tern Data\office-preview\cache\k]]
local PATH = "C:\\My Documents\\月度报告.docx"
local OK = [[{"ok":true,"dir":"\\\\?\\C:\\Tern Data\\office-preview\\cache\\k","meta":{"kind":"docx","parts":[{"file":"part-0","label":"1"}]}}]]

local function setup(opts: any?): any
	local env = fake.new(opts)
	__fresh(env)
	env.files[DIR .. "\\part-0.json"] = [[{"node":{"k":"el","p":{"tag":"div","class":"opv opd"}},"images":[]}]]
	require("../host")
	return env
end

local function open(env: any): (any, any)
	local cx = env.cx(1)
	return env.blocks.doc.init(cx, { PATH }, nil), cx
end

-- A previous installation's data copy must neither replace the bundled exe nor mask its loss.
do
	local env = setup()
	local plugin, data = env.tern.plugin.dir, env.tern.plugin.data
	local bin = plugin .. "\\bin\\windows\\office-preview.exe"
	env.files[data .. "\\bin\\office-preview.exe"] = "untrusted old copy"
	env.files[bin] = nil
	env.process = function()
		return { status = 0, stdout = OK, stderr = "", timed_out = false }
	end
	local state, cx = open(env)
	eq(state.phase, "error", "a missing bundled renderer is reported immediately")
	assert(string.find(state.error, "tern plugin install github.com/hal666/tern-office-preview --force", 1, true), "reinstall instructions")
	eq(#env.calls.process, 0, "missing package never starts the data copy or another process")
	env.files[bin] = "restored bundled renderer"
	env.blocks.doc.key(state, { name = "r", text = "r" }, cx)
	env.drain()
	eq(state.phase, "ready", "repair and retry render the document")
	eq(#env.calls.process, 1, "one direct launch")
	local argv = env.calls.process[1].argv
	eq(argv[1], bin, "only this plugin's exe runs even when a data copy exists")
	eq(argv[2], "render", "render verb")
	eq(argv[3], PATH, "spaces and Unicode preserved in a single file argument")
	eq(argv[4], "--cache", "cache option")
	eq(argv[5], data .. "\\cache", "cache under plugin data")
	eq(#env.calls.fetch, 0, "no renderer download")
end

-- No route on unsupported clients; an explicit or restored block cannot bypass the host guard.
for _, opts in {
	{ os = "linux" }, { os = "macos" }, { os = "ios" },
	{ os = "windows", env = { PROCESSOR_ARCHITECTURE = "ARM64" } },
	{ os = "windows", env = { PROCESSOR_ARCHITECTURE = "x86" } },
} do
	local env = setup(opts)
	require("../window")
	for _, route in env.routes do
		eq(route({ path = PATH, host = "local", how = "default", origin = "files" }, {}), nil, "local open falls through")
	end
	local state, cx = open(env)
	eq(state.phase, "error", "unsupported host gets an error even with the bundled exe present")
	assert(string.find(state.error, "Windows x64", 1, true), "supported platform explained")
	env.blocks.doc.key(state, { name = "r", text = "r" }, cx)
	env.drain()
	eq(#env.calls.process, 0, "unsupported block and retry start no processes")
	eq(#env.calls.fetch, 0, "unsupported host makes no requests")
end

-- Starting can raise synchronously; a started renderer can time out or exit without valid JSON.
for _, case in {
	{ launch_error = "Access is denied", message = "Access is denied" },
	{ result = { status = -1, stdout = OK, stderr = "", timed_out = true }, message = "超时" },
	{ result = { status = 1, stdout = "not JSON", stderr = "could not read document", timed_out = false }, message = "could not read document" },
	{ result = { status = 127, stdout = "", stderr = "", timed_out = false }, message = "127" },
} do
	local env = setup()
	env.process = function()
		if case.launch_error then
			error(case.launch_error)
		end
		return case.result
	end
	local state = open(env)
	env.drain()
	eq(state.phase, "error", "render failure reported")
	assert(string.find(state.error, case.message, 1, true), "diagnostic not swallowed: " .. state.error)
	eq(#env.calls.process, 1, "failed renderer is not copied and run again")
	eq(env.files[env.tern.plugin.data .. "\\bin\\office-preview.exe"], nil, "no second executable created")
end

print("native ok")
