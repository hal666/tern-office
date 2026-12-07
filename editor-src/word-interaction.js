import { ICommandService } from '@univerjs/core';
import { DocSkeletonManagerService } from '@univerjs/docs';
import { BreakLineCommand, DeleteLeftCommand, DeleteRightCommand, DocRenderController, DocTableTabCommand, EnterCommand, MoveCursorOperation, MoveSelectionOperation, TabCommand } from '@univerjs/docs-ui';
import { IRenderManagerService } from '@univerjs/engine-render';

export function bindWordInteraction(univer, unitId) {
  const inj = univer.__getInjector(), renders = inj.get(IRenderManagerService);
  function ensureEditGeometry() {
    const render = renders.getRenderUnitById(unitId); if (!render) return;
    const coord = render.with(DocRenderController)._layoutCoordinator, task = coord._scheduledLayout;
    if (task?.executor !== 'main-thread') return;
    const prog = task.skeleton.getLayoutProgress();
    if (prog?.reason !== 'edit' || prog.publicationRevision !== 0) return;
    coord._runSlice(8, false, false);
    if (coord._scheduledLayout === task && task.skeleton.getLayoutProgress()?.publicationRevision === 0) {
      coord.cancel(); render.with(DocSkeletonManagerService).recalculate();
    }
  }
  const cmds = new Set([MoveCursorOperation.id, MoveSelectionOperation.id, DeleteLeftCommand.id, DeleteRightCommand.id, EnterCommand.id, BreakLineCommand.id, TabCommand.id, DocTableTabCommand.id]);
  const hook = inj.get(ICommandService).beforeCommandExecuted(({ id }) => { if (cmds.has(id)) ensureEditGeometry(); });
  const ac = new AbortController();
  document.getElementById('editor').addEventListener('pointerdown', ensureEditGeometry, { capture: true, signal: ac.signal });
  univer.onDispose(() => { hook.dispose(); ac.abort(); });
}
