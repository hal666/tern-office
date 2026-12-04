--!strict
local runtime = require("./office-runtime")
local t = require("./office-text")
local M = {}
export type Job = { running: boolean, ok: boolean?, log: {string}, error: string? }
local active = false

-- This is deliberately not an Office CLI/tool operation. Only an interactive confirm button
-- calls it. Discover an existing interpreter (including uv-managed CPython on Windows);
-- the probes do not install Python, depend on the user's shell, or read workspace contents.
function M.start(changed: (Job) -> ())
	local job: Job = { running = true, log = {} }
	if active then
		job.running, job.error = false, t("An engine build is already running in another pane.", "另一个窗格正在构建引擎。")
		changed(job); return
	end
	active = true
	changed(job)
	local timer: TimerHandle? = nil
	local function finish(ok: boolean, err: string?)
		if timer then timer:cancel(); timer = nil end
		job.running, job.ok, job.error, active = false, ok, err, false
		changed(job)
	end
	local function line(text: string)
		if #text == 0 then return end
		if #text > 1024 then
			local edge = utf8.offset(text, 0, 1025) or 1025
			text = string.sub(text, 1, edge - 1) .. "…"
		end
		if #job.log >= 18 then table.remove(job.log, 1) end
		table.insert(job.log, text)
		if not timer then timer = tern.timer(350, function() timer = nil; changed(job) end) end
	end
	local function build(python: string)
		local argv = runtime.setupArgs(python)
		local spawned = pcall(tern.process.spawn, argv, {
			env = { PYTHONUTF8 = "1" }, split = "lines", stdout = line, stderr = line,
			exit = function(result)
				finish(result.status == 0, if result.status == 0 then nil else t("Build failed, exit code ", "构建失败，退出码 ") .. tostring(result.status))
			end,
		})
		if not spawned then finish(false, t("Cannot start the Python installer. Put Python 3.12+ on PATH, restart Tern and try again.", "无法启动 Python 安装程序。请将 Python 3.12+ 加入 PATH，重启 Tern 后重试。")) end
	end
	local identify = "import os,sys; print(os.path.abspath(sys.executable)); sys.exit(0 if hasattr(__import__('tarfile'), 'data_filter') else 1)"
	local cmds = { {"python", "-I", "-c", identify}, {"py", "-3", "-I", "-c", identify}, {"uv", "python", "find", "--no-python-downloads", "--system", ">=3.12"} }
	local function probe(index: number)
		local argv = cmds[index]
		if not argv then finish(false, t("No suitable Python found. Install Python 3.12+ on PATH (or use py/uv with an installed interpreter), then try again.", "未找到可用的 Python。请安装 Python 3.12+ 并加入 PATH，或让 py / uv 指向已安装的解释器，然后重试。")); return end
		local spawned = pcall(tern.process.run, argv, { timeout_ms = 8000 }, function(result)
			local path = if not result.timed_out and result.status == 0 then runtime.path(string.match(result.stdout, "^%s*(.-)%s*$")) else nil
			if path and runtime.ext(path) == "exe" then build(path) else probe(index + 1) end
		end)
		if not spawned then probe(index + 1) end
	end
	probe(1)
end
return M
