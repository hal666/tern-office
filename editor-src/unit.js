import { ICommandService, IResourceManagerService, LocaleType, Univer, UniverInstanceType } from '@univerjs/core';
import { FUniver } from '@univerjs/core/facade';

// All packs here are trusted SDK imports, never document data.
function merge(target, source) {
  for (const [key, value] of Object.entries(source)) {
    if (value && typeof value === 'object' && !Array.isArray(value)) {
      merge(target[key] ??= {}, value);
    } else target[key] = value;
  }
  return target;
}

export function mount(session, packs, plugins, changed, cellEditing, bindInteraction) {
  const sheet = session.kind === 'sheet';
  const type = sheet ? UniverInstanceType.UNIVER_SHEET : UniverInstanceType.UNIVER_DOC;
  const univer = new Univer({ locale: LocaleType.ZH_CN, locales: { [LocaleType.ZH_CN]: packs.reduce(merge, {}) } });
  try {
    for (const [name, plugin, options] of plugins) {
      const config = name === '@univerjs/ui' ? { container: 'editor', ribbonType: 'grid' }
        : name === '@univerjs-pro/license' ? { license: session.browserLicense }
        : name === '@univerjs-pro/engine-formula' ? { notExecuteFormula: false } : options;
      univer.registerPlugin(plugin, config);
    }
    const api = FUniver.newAPI(univer);
    const originalResources = session.snapshot.resources ?? [];
    const unit = sheet ? api.createWorkbook(session.snapshot) : api.createDocument(session.snapshot);
    const unitId = unit.getId();
    bindInteraction?.(univer, unitId);
    const injector = univer.__getInjector();
    const resourceManager = injector.get(IResourceManagerService);
    injector.get(ICommandService).onMutationExecutedForCollab(({ params }, options) => {
      if (params?.unitId === unitId && !options?.fromChangeset && !options?.onlyLocal) changed();
    });
    if (sheet) {
      api.addEvent(api.Event.SheetEditChanging, () => cellEditing(true));
      api.addEvent(api.Event.SheetEditEnded, () => cellEditing(false));
    }
    return {
      async snapshot() {
        if (sheet && unit.isCellEditing()) await unit.endEditingAsync(true);
        const data = unit.save(); // Includes all registered image, drawing, chart and style resource hooks.
        if (originalResources.length) {
          // Opaque resources have no serializer. Preserve only unowned names; never resurrect a deleted drawing.
          const owned = new Set(resourceManager.getAllResourceHooks().filter(h => h.businesses.includes(type)).map(h => h.pluginName));
          for (const resource of originalResources) if (!owned.has(resource.name)) data.resources.push(resource);
        }
        return data;
      },
    };
  } catch (error) {
    univer.dispose();
    throw error;
  }
}
