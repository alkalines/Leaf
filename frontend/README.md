# Leaf frontend

Vite + React + TypeScript on **Bun**. TanStack Router (file-based routes), Query (all server state), Form + Zod (forms), Table (lists), shadcn/ui + Tailwind v4. See `docs/agents/frontend.md` for the structure and `docs/agents/interface-design.md` for the design contract.

## Tooling

- `bun run dev`: Vite dev server with React Compiler enabled.
- `bun run build`: TypeScript build and production bundle.
- `bun run lint`: Oxlint with the built-in plugins, the accessibility rules, and the Leaf rules in `scripts/oxlint-plugin-leaf.ts`, followed by the CSS interface style guard in `scripts/check-interface-style-css.ts` (PostCSS).
- `bun run lint:css`: run only the CSS interface style guard.
- `bun run lint:fix`: apply Oxlint fixes.
- `bun run format`: Prettier.
- `bun run format:check`: verify Prettier formatting.
- `bun run test`: Vitest.
- `bun run test:e2e`: Playwright against the stack from `just e2e`.

## React Compiler

`vite.config.ts` enables React Compiler through `@rolldown/plugin-babel` and `babel-plugin-react-compiler`. Modules marked with `"use no memo"` opt out of compilation.

## Oxlint

`.oxlintrc.json` enables the React, TypeScript, Unicorn, Oxc, Import, JSX A11y, and Promise plugins, plus the Leaf plugin rules. The Leaf rules replace the old standalone guard scripts: `leaf/interface-style`, `leaf/shared-components`, and `leaf/component-duplication`. Oxlint does not parse CSS, so `scripts/check-interface-style-css.ts` parses CSS files with PostCSS and applies the same `leaf/interface-style` patterns from `scripts/interface-style-rules.ts`. See the [Oxlint rules documentation](https://oxc.rs/docs/guide/usage/linter/rules) for the built-in rules.
