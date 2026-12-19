//! Extension points: the active contributions of enabled extensions fetched
//! from the panel, feeding language packs, render hooks, and admin screens.

import { useQuery } from "@tanstack/react-query"
import {
  createContext,
  type ReactNode,
  useContext,
  useEffect,
  useMemo,
} from "react"
import {
  type AdminScreenView,
  type ExtensionPointsView,
  listExtensionPoints,
} from "@/client"
import { useSession } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"
import {
  type PartialMessageCatalog,
  registerLanguagePack,
} from "@/lib/i18n/registry"
import {
  normalizeRenderHookPosition,
  type RenderHookPosition,
} from "@/lib/render-hooks/registry"

/// One render hook contribution resolved to a named interface position.
export type ExtensionRenderHook = {
  key: string
  position: RenderHookPosition
  content: string
}

/// The extension point contributions the interface consumes.
export type ExtensionPointsValue = {
  adminScreens: AdminScreenView[]
  renderHooks: ExtensionRenderHook[]
}

const EMPTY: ExtensionPointsValue = { adminScreens: [], renderHooks: [] }

const EMPTY_POINTS: ExtensionPointsView = {
  admin_screens: [],
  language_packs: [],
  render_hooks: [],
}

const ExtensionPointsContext = createContext<ExtensionPointsValue | undefined>(
  undefined,
)

export type ExtensionPointsProviderProps = {
  children: ReactNode
}

/// Fetch the active extension points once a session exists and feed their
/// language packs, render hooks, and admin screens into the interface.
export function ExtensionPointsProvider({
  children,
}: ExtensionPointsProviderProps) {
  const session = useSession()
  const query = useQuery({
    queryKey: keys.extensionPoints,
    enabled: session.data != null,
    queryFn: async () => {
      try {
        const { data } = await listExtensionPoints({ throwOnError: true })

        return data
      } catch {
        // Extension points are optional chrome: a failure leaves the panel
        // with its core behavior.
        return EMPTY_POINTS
      }
    },
  })
  const data = query.data

  useEffect(() => {
    if (!data) return
    for (const pack of data.language_packs) {
      registerLanguagePack({
        code: pack.locale,
        catalog: pack.keys as PartialMessageCatalog,
      })
    }
  }, [data])

  const renderHooks = useMemo(() => {
    if (!data) return EMPTY.renderHooks
    const hooks: ExtensionRenderHook[] = []
    data.render_hooks.forEach((hook, index) => {
      const position = normalizeRenderHookPosition(hook.position)
      if (position === null) return
      hooks.push({
        key: `${position}:${index}`,
        position,
        content: hook.content,
      })
    })

    return hooks
  }, [data])

  const adminScreens = data?.admin_screens ?? EMPTY.adminScreens
  const value = useMemo<ExtensionPointsValue>(
    () => ({ adminScreens, renderHooks }),
    [adminScreens, renderHooks],
  )

  return (
    <ExtensionPointsContext.Provider value={value}>
      {children}
    </ExtensionPointsContext.Provider>
  )
}

/// Read the extension points of the nearest provider, or an empty set when
/// the tree has no provider.
export function useExtensionPoints(): ExtensionPointsValue {
  return useContext(ExtensionPointsContext) ?? EMPTY
}
