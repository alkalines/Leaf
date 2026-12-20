# Tasks

## 1. Console controls

- [x] 1.1 Extend `frontend/src/novnc.d.ts` and the noVNC test stand-in with `sendCtrlAltDel`, `sendKey`, `clipboardPasteFrom`, and `disconnect`; write red tests in `frontend/src/features/servers/console.test.tsx` for shortcuts, clipboard send, fullscreen toggle, and reconnect after disconnect and open failure, then run `bun run test -- src/features/servers/console.test.tsx` and confirm they fail for the missing controls.
- [x] 1.2 Implement the VNC shortcut menu, clipboard send, fullscreen toggle, header Reconnect action, and error-state Reconnect in `frontend/src/features/servers/console.tsx`; run `bun run test -- src/features/servers/console.test.tsx` and confirm the console tests pass.
- [x] 1.3 Update the console description in `docs/agents/frontend.md` and run `bun run lint`, `bun run format:check`, and the console test file.
- [x] 1.4 Align the mode action ButtonGroups to the right of the console header, label every button, and add automatic VNC reconnect with 10 retries at 3-second intervals while disabling both Reconnect buttons until the budget is exhausted; extend `console.test.tsx` and run it.
- [x] 1.5 Hide the header Reconnect button while the VNC session is connected; update `console.test.tsx` and run it.

## Workflow follow-up

- Archive the change after review and `openspec validate --all --strict`.
