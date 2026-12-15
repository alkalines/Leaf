# Frontend

Vite + React + TypeScript sobre **Bun**. TanStack Router (rotas por arquivo), Query (todo estado vindo do servidor), Form + Zod (formulários), Table (listas). shadcn/ui + Tailwind v4, `lucide-react`, `sonner`, Recharts (via charts do shadcn). Consoles: `@xterm/xterm` + `@xterm/addon-fit` (containers e jogos) e `@novnc/novnc` (VMs). Biome para lint e format, Vitest e Playwright para testes.

## Estrutura

```
src/
  client/        gerado pelo openapi-ts a partir de /api/openapi.json
  features/      sessions/, users/, nodes/, servers/ (hooks, forms, componentes)
  components/ui/ shadcn (bunx shadcn@latest add <componente>)
  lib/           helper de WebSocket, utils
  routes/        composição de páginas
```

- O `src/client/` é sempre regenerado (`bun run gen:api`) a partir do OpenAPI do backend. Mudou a API? Ajuste o backend e regenere.
- `vite.config.ts`: `tanstackRouter()` antes de `react()`, `tailwindcss()`, alias `@/` → `src/`, proxy `/api` → `http://localhost:8080` com `ws: true`.

## Rotas

- `__root.tsx`: QueryClient, Toaster, devtools em dev
- `login.tsx`, `register.tsx`
- `_app.tsx`: layout autenticado com sidebar; guard em `beforeLoad` via `GET /users/me`
- `_app/index.tsx`: dashboard
- `_app/servers/index.tsx`: tabela + dialog "Novo servidor"
- `_app/servers/$serverId.tsx`: abas Visão geral (power + gráficos via WS), Console (xterm via WS; VM mostra placeholder do noVNC), Configurações
- `_app/account.tsx`: senha e 2FA (QR do TOTP)
- `_app/admin/nodes.tsx`, `_app/admin/users.tsx`
