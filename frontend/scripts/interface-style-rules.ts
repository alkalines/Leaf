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
  { name: "zoom animation", pattern: /\bzoom-(?:in|out)\b/ },
  { name: "slide animation", pattern: /\bslide-(?:in-from|out-to)-/ },
  { name: "transform transition", pattern: /\btransition-transform\b/ },
  { name: "press scale animation", pattern: /\bactive:scale-/ },
  { name: "drawer easing", pattern: /\bease-drawer\b/ },
]

export const INTERFACE_STYLE_ESCAPE = /interface-style:\s*allowed\s*[—–-]\s*\S/
