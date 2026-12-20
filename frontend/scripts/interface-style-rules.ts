export type InterfaceStyleRule = {
  name: string
  pattern: RegExp
}

export const INTERFACE_STYLE_RULES: readonly InterfaceStyleRule[] = [
  { name: "backdrop blur", pattern: /backdrop-blur/ },
  { name: "gradient background", pattern: /\bbg-gradient-/ },
  { name: "gradient text clip", pattern: /\bbg-clip-text\b/ },
  { name: "transparent text", pattern: /\btext-transparent\b/ },
  {
    name: "oversized radius",
    pattern: /\brounded-(?:[a-z]+-)?(?:xl|2xl|3xl|4xl)\b/,
  },
  {
    name: "shadow outside floating overlays",
    pattern: /\bshadow-(?!none\b)[a-z0-9][\w-]*/,
  },
  {
    name: "tinted semantic background",
    pattern: /\bbg-(?:success|warning|info|destructive)(?:\/|\b)/,
  },
]

export const INTERFACE_STYLE_ESCAPE = /interface-style:\s*allowed\s*[—–-]\s*\S/
