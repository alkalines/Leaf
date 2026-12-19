//! Render hook registry: named positions in the layout and server screens
//! where enabled extensions contribute interface content.

import type { ComponentType } from "react"

/// The named positions where extension content can render: the layout and
/// server screen areas the extension specification lists. Server pages are
/// routes, so `server-tabs` renders in the server layout for extensions that
/// registered against the old tab bar.
export const RENDER_HOOK_POSITIONS = [
  "footer-start",
  "footer-end",
  "header-actions",
  "header-widgets",
  "page-components",
  "server-tabs",
  "console-widgets",
  "form-steps",
] as const

/// One named render hook position.
export type RenderHookPosition = (typeof RENDER_HOOK_POSITIONS)[number]

const KNOWN_POSITIONS: ReadonlySet<string> = new Set(RENDER_HOOK_POSITIONS)

/// Resolve a wire position such as `footer_start` to its interface name.
export function normalizeRenderHookPosition(
  position: string,
): RenderHookPosition | null {
  const normalized = position.replaceAll("_", "-")

  return KNOWN_POSITIONS.has(normalized)
    ? (normalized as RenderHookPosition)
    : null
}

/// Context passed to hook content for the screen it renders in.
export type RenderHookContext = {
  /// The server the position belongs to, on server screens.
  serverId?: string
  /// The form step currently shown, at the form steps position.
  formStep?: string
}

/// The component an extension contributes at a hook position.
export type RenderHookComponent = ComponentType<RenderHookContext>

/// One extension contribution at a named hook position.
export type RenderHookContribution = {
  /// Identifier of the extension that contributes the content.
  extension: string
  position: RenderHookPosition
  component: RenderHookComponent
  /// Lower values render first; equal values keep registration order.
  order?: number
}

/// A contribution stored in the registry, carrying a stable render key.
export type RenderHookEntry = RenderHookContribution & {
  readonly key: string
}

/// The set of extension contributions at every hook position.
export class RenderHookRegistry {
  private readonly contributions = new Map<
    RenderHookPosition,
    RenderHookEntry[]
  >()
  private readonly listeners = new Set<() => void>()
  private sequence = 0
  private revision = 0

  constructor(contributions: readonly RenderHookContribution[] = []) {
    for (const contribution of contributions) {
      this.register(contribution)
    }
  }

  /// Register one contribution. Returns false when the position is not a
  /// named hook position or the extension identifier is empty.
  register(contribution: RenderHookContribution): boolean {
    if (!KNOWN_POSITIONS.has(contribution.position)) return false
    if (contribution.extension.trim() === "") return false

    this.sequence += 1
    const entry: RenderHookEntry = {
      ...contribution,
      key: `${contribution.extension}:${contribution.position}:${this.sequence}`,
    }
    const entries = this.contributions.get(contribution.position) ?? []
    entries.push(entry)
    entries.sort((left, right) => (left.order ?? 0) - (right.order ?? 0))
    this.contributions.set(contribution.position, entries)

    this.revision += 1
    this.notify()

    return true
  }

  /// Contributions registered at a position, in render order.
  content(position: RenderHookPosition): readonly RenderHookEntry[] {
    return this.contributions.get(position) ?? []
  }

  /// Drop every contribution and return to the empty registry.
  reset(): void {
    this.contributions.clear()
    this.revision += 1
    this.notify()
  }

  /// Monotonic version of the registry, used as the React store snapshot.
  version(): number {
    return this.revision
  }

  /// Listen for registrations and resets so mounted positions re-render.
  subscribe(listener: () => void): () => void {
    this.listeners.add(listener)

    return () => {
      this.listeners.delete(listener)
    }
  }

  private notify(): void {
    for (const listener of this.listeners) {
      listener()
    }
  }
}

/// Build a registry from optional contributions.
export function createRenderHookRegistry(
  contributions: readonly RenderHookContribution[] = [],
): RenderHookRegistry {
  return new RenderHookRegistry(contributions)
}

/// The application registry. Extensions register their hook content here.
export const renderHookRegistry = new RenderHookRegistry()

/// Register one extension contribution on the application registry.
export function registerRenderHook(
  contribution: RenderHookContribution,
): boolean {
  return renderHookRegistry.register(contribution)
}

/// Drop every extension contribution from the application registry.
export function resetRenderHooks(): void {
  renderHookRegistry.reset()
}
