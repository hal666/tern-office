--!strict
-- Route supported Word / Excel paths to the Office block on Windows x64.

local native = require("./lib/native")

local KIND = "tern-office.doc"

-- Lower-cased extensions the renderer reads.
local EXTENSIONS = {
	doc = true,
	docx = true,
	docm = true,
	dotx = true,
	dotm = true,
	xls = true,
	xlsx = true,
	xlsm = true,
	xltx = true,
	xltm = true,
}

local function previewable(path: string): boolean
	local name = string.match(path, "([^/\\]+)$") or path
	-- Office's lock files (~$report.docx) are not documents.
	if string.sub(name, 1, 2) == "~$" then
		return false
	end
	local ext = string.match(name, "%.([%w]+)$")
	return ext ~= nil and EXTENSIONS[string.lower(ext)] == true
end

tern.route.open(function(req, _cx)
	if not native.supported or not previewable(req.path) then
		return nil
	end
	return { block = KIND, args = { req.path } }
end)

require("./lib/office-window").install()
