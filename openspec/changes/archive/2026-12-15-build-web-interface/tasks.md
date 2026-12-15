# Tasks

## 1. Foundation

- [x] 1.1 Generate the API client from the backend OpenAPI and wire the authenticated layout with the `beforeLoad` guard, and verify an unauthenticated visit lands on the login screen in a component test
- [x] 1.2 Add the WebSocket helper with reconnection in `lib/`, and verify its unit tests pass

## 2. Screens

- [x] 2.1 Build the login and registration screens, and verify the success and generic-failure flows in component tests
- [x] 2.2 Build the account screen (password, 2FA QR + code), and verify the password change and 2FA activation flows in component tests
- [x] 2.3 Build the admin nodes and users screens behind the admin guard, and verify non-admins cannot reach them in component tests
- [x] 2.4 Build the servers list and creation dialog, and verify creation reflects the provisioning→running states in a component test
- [x] 2.5 Build the server detail (power, live charts, console tab with xterm and the VM placeholder), and verify the console echoes typed input and the VM shows the placeholder in component tests

## 3. Browser E2E

- [x] 3.1 Write the Playwright suite driving the full flow (register, login, create server, see the chart, type in the console), and verify it passes against the `just e2e` stack
- [x] 3.2 Add Playwright to `just e2e`, and verify a full run including the browser suite is green
