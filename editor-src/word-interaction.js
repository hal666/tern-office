import { ICommandService } from '@univerjs/core';
import { DocSkeletonManagerService } from '@univerjs/docs';
import {
  BreakLineCommand, DeleteLeftCommand, DeleteRightCommand, DocRenderController, DocTableTabCommand,
  EnterCommand, MoveCursorOperation, MoveSelectionOperation, TabCommand,
} from '@univerjs/docs-ui';
import { IRenderManagerService } from '@univerjs/engine-render';

// Pinned 1.6.2: the foreground scheduler can yield after four work units, while the
// previous page's glyph positions are still published. Never hit-test or move a caret
// against that old page (e.g. End immediately after committing an IME inside a table).
export function bindWordInteraction(univer, unitId) {
  const injector = univer.__getInjector(), renders = injector.get(IRenderManagerService);
  function ensureEditGeometry() {
    const render = renders.getRenderUnitById(unitId);
    if (!render) return;
    // There is no public coordinator flush. Go through the scheduler's own slice, not
    // skeleton.stepIncrementalLayout: selection/viewport publication callbacks must run.
    const coordinator = render.with(DocRenderController)._layoutCoordinator;
    const task = coordinator._scheduledLayout;
    if (task?.executor !== 'main-thread') return;
    const progress = task.skeleton.getLayoutProgress();
    if (progress?.reason !== 'edit' || progress.publicationRevision !== 0) return;
    coordinator._runSlice(8, false, false); // one normal SDK foreground slice
    if (coordinator._scheduledLayout === task && task.skeleton.getLayoutProgress()?.publicationRevision === 0) {
      // A complex row or an asynchronously loading dictionary can still block the
      // edit anchor. Finish with the SDK's synchronous layout only at this boundary.
      coordinator.cancel();
      render.with(DocSkeletonManagerService).recalculate();
    }
  }
  // The SDK can dispatch a shortcut before a later window keydown listener runs.
  // Synchronize before the command reads geometry; never intercept/replay key or IME events.
  const geometryCommands = new Set([
    MoveCursorOperation.id, MoveSelectionOperation.id, DeleteLeftCommand.id, DeleteRightCommand.id,
    EnterCommand.id, BreakLineCommand.id, TabCommand.id, DocTableTabCommand.id,
  ]);
  const commandHook = injector.get(ICommandService).beforeCommandExecuted(({ id }) => {
    if (geometryCommands.has(id)) ensureEditGeometry();
  });
  const listeners = new AbortController();
  const options = { capture: true, signal: listeners.signal };
  // Pointer selection hit-tests directly on the canvas, outside the command service.
  document.getElementById('editor').addEventListener('pointerdown', ensureEditGeometry, options);
  univer.onDispose(() => { commandHook.dispose(); listeners.abort(); });
}
