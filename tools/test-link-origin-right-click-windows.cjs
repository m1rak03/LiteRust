'use strict';
// Separate hosted-runner diagnostic, never run as a retry/fallback of UIA.
require('./test-link-origin-uia-windows.cjs').runRightClickDiagnostic().catch(e=>{console.error(e.message);process.exitCode=1;});
