--!strict
-- Tern has distinct host/window VMs; both supply their current BCP-47 locale.
return function(en: string, zh: string): string
	return if tern.i18n and string.sub(tern.i18n.locale(), 1, 2) ~= "zh" then en else zh
end
