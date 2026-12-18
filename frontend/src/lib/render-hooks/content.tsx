//! Render hook content: an extension supplies an HTML fragment, which is
//! parsed and rendered through an allowlist of safe elements.

import { createElement, type ReactNode } from "react"

const ALLOWED_TAGS: Record<string, true> = {
  a: true,
  b: true,
  br: true,
  code: true,
  div: true,
  em: true,
  i: true,
  li: true,
  ol: true,
  p: true,
  small: true,
  span: true,
  strong: true,
  ul: true,
}

function renderNode(node: Node, key: string): ReactNode {
  if (node.nodeType === Node.TEXT_NODE) {
    return node.textContent
  }
  if (node.nodeType !== Node.ELEMENT_NODE) {
    return null
  }
  const element = node as HTMLElement
  const tag = element.tagName.toLowerCase()
  if (ALLOWED_TAGS[tag] !== true) {
    return element.textContent
  }
  if (tag === "br") {
    return createElement("br", { key })
  }
  const children = Array.from(element.childNodes).map((child, index) =>
    renderNode(child, `${key}-${index}`),
  )
  if (tag === "a") {
    const href = element.getAttribute("href") ?? ""
    const safe =
      /^https?:\/\//iu.test(href) || href.startsWith("/") ? href : undefined

    return createElement(
      "a",
      { key, href: safe, rel: "noreferrer", target: "_blank" },
      ...children,
    )
  }

  return createElement(tag, { key }, ...children)
}

/// Render an extension HTML fragment as safe React nodes.
export function ExtensionHookContent({ html }: { html: string }) {
  const parsed = new DOMParser().parseFromString(html, "text/html")
  const nodes = Array.from(parsed.body.childNodes).map((node, index) =>
    renderNode(node, `hook-${index}`),
  )

  return <>{nodes}</>
}
