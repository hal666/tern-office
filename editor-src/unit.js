import { ICommandService, IResourceManagerService, LocaleType, Univer, UniverInstanceType } from '@univerjs/core';
import { FUniver } from '@univerjs/core/facade';

function merge(dst, src) {
  for (const [k, v] of Object.entries(src)) { if (v && typeof v === 'object' && !Array.isArray(v)) merge(dst[k] ??= {}, v); else dst[k] = v; }
  return dst;
}
export function mount(session, packs, plugins, changed, cellEditing, bindInteraction) {
  const sheet = session.kind === 'sheet', type = sheet ? UniverInstanceType.UNIVER_SHEET : UniverInstanceType.UNIVER_DOC;
  const univer = new Univer({ locale: LocaleType.ZH_CN, locales: { [LocaleType.ZH_CN]: packs.reduce(merge, {}) } });
  try {
    for (const [name, plugin, options] of plugins) {
      univer.registerPlugin(plugin, name === '@univerjs/ui' ? { container: 'editor', ribbonType: 'grid' } : name === '@univerjs-pro/license' ? { license: session.browserLicense } : name === '@univerjs-pro/engine-formula' ? { notExecuteFormula: false } : options);
    }
    const api = FUniver.newAPI(univer), origRes = session.snapshot.resources ?? [];
    const unit = sheet ? api.createWorkbook(session.snapshot) : api.createDocument(session.snapshot), unitId = unit.getId();
    bindInteraction?.(univer, unitId);
    const inj = univer.__getInjector(), resMgr = inj.get(IResourceManagerService);
    inj.get(ICommandService).onMutationExecutedForCollab(({ params }, opt) => { if (params?.unitId === unitId && !opt?.fromChangeset && !opt?.onlyLocal) changed(); });
    if (sheet) { api.addEvent(api.Event.SheetEditChanging, () => cellEditing(true)); api.addEvent(api.Event.SheetEditEnded, () => cellEditing(false)); }
    return {
      async snapshot() {
        if (sheet && unit.isCellEditing()) await unit.endEditingAsync(true);
        const data = unit.save();
        if (origRes.length) {
          const owned = new Set(resMgr.getAllResourceHooks().filter(h => h.businesses.includes(type)).map(h => h.pluginName));
          for (const r of origRes) if (!owned.has(r.name)) data.resources.push(r);
        }
        return data;
      },
    };
  } catch (e) { univer.dispose(); throw e; }
}
