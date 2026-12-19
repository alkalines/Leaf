//! Render hook provider: exposes the hook registry to the tree and renders
//! the extension contributions registered at a named position.

import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useSyncExternalStore,
} from "react"
import { useExtensionPoints } from "@/lib/extensions/provider"
import { ExtensionHookContent } from "./content"
import {
  type RenderHookContext,
  type RenderHookPosition,
  type RenderHookRegistry,
  renderHookRegistry,
} from "./registry"

const RenderHookRegistryContext = createContext<RenderHookRegistry | undefined>(
  undefined,
)

export type RenderHookProviderProps = {
  children: ReactNode
  /// Registry to expose; the application registry when omitted.
  registry?: RenderHookRegistry
}

/// Provide a render hook registry to the interface.
export function RenderHookProvider({
  children,
  registry = renderHookRegistry,
}: RenderHookProviderProps) {
  return (
    <RenderHookRegistryContext.Provider value={registry}>
      {children}
    </RenderHookRegistryContext.Provider>
  )
}

/// Read the render hook registry of the nearest provider, or the application
/// registry when the tree has no provider.
export function useRenderHookRegistry(): RenderHookRegistry {
  return useContext(RenderHookRegistryContext) ?? renderHookRegistry
}

export type RenderHookProps = RenderHookContext & {
  position: RenderHookPosition
}

/// Render every extension contribution registered at a named hook position.
export function RenderHook({ position, serverId, formStep }: RenderHookProps) {
  const registry = useRenderHookRegistry()
  const extensions = useExtensionPoints()
  const subscribe = useCallback(
    (listener: () => void) => registry.subscribe(listener),
    [registry],
  )
  useSyncExternalStore(
    subscribe,
    () => registry.version(),
    () => registry.version(),
  )

  const context: RenderHookContext = {}
  if (serverId !== undefined) context.serverId = serverId
  if (formStep !== undefined) context.formStep = formStep

  return (
    <>
      {registry.content(position).map((entry) => {
        const Content = entry.component

        return <Content key={entry.key} {...context} />
      })}
      {extensions.renderHooks
        .filter((entry) => entry.position === position)
        .map((entry) => (
          <span key={entry.key} className="contents">
            <ExtensionHookContent html={entry.content} />
          </span>
        ))}
    </>
  )
}
