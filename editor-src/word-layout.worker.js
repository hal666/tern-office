import { Univer } from '@univerjs/core';
import { UniverDocsWorkerPlugin } from '@univerjs/docs/worker';

// The plugin starts the SDK layout RPC service; editing and selection stay on the UI thread.
new Univer().registerPlugin(UniverDocsWorkerPlugin);
