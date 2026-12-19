//! Language provider: resolves the active locale from the signed-in account
//! (or the installation default for anonymous visitors) and persists changes
//! through the profile preferences endpoint.

import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react"
import { useSession, useUpdateMe } from "@/features/sessions/hooks"
import { useOptionalBranding } from "@/lib/branding"
import type { MessageKey } from "./catalog"
import {
  DEFAULT_LOCALE,
  type LanguageOption,
  type LanguageRegistry,
  languageRegistry,
  resolveLocale,
} from "./registry"

/// Translation function and active locale.
export type LanguageContextValue = {
  locale: string
  languages: LanguageOption[]
  t: (key: MessageKey, params?: Record<string, string | number>) => string
  setLanguage: (code: string) => Promise<boolean>
  accepts: (code: string) => boolean
}

const LanguageContext = createContext<LanguageContextValue | undefined>(
  undefined,
)

export type LanguageProviderProps = {
  children: ReactNode
  registry?: LanguageRegistry
  defaultLocale?: string
}

/// Provide the active language and its catalog to the interface.
export function LanguageProvider({
  children,
  registry = languageRegistry,
  defaultLocale = DEFAULT_LOCALE,
}: LanguageProviderProps) {
  const session = useSession()
  const update = useUpdateMe()
  const updateRef = useRef(update)
  updateRef.current = update
  const branding = useOptionalBranding()?.branding
  const subscribe = useCallback(
    (listener: () => void) => registry.subscribe(listener),
    [registry],
  )
  useSyncExternalStore(
    subscribe,
    () => registry.version(),
    () => registry.version(),
  )
  const [override, setOverride] = useState<string | null>(null)
  const accountLanguage = session.data?.language ?? undefined
  const installationDefault = branding?.default_language || defaultLocale
  const sessionLocale = resolveLocale(
    accountLanguage,
    installationDefault,
    registry,
  )
  const locale =
    override !== null && registry.accepts(override) ? override : sessionLocale

  // Clear the optimistic choice once the server reports it, or when the
  // visitor signs out and the installation default applies again.
  useEffect(() => {
    if (!session.data) {
      if (override !== null) setOverride(null)
      return
    }
    if (override !== null && session.data.language === override) {
      setOverride(null)
    }
  }, [session.data, override])

  useEffect(() => {
    document.documentElement.lang = locale
  }, [locale])

  const sessionRef = useRef(session.data)
  sessionRef.current = session.data
  const localeRef = useRef(locale)
  localeRef.current = locale
  const overrideRef = useRef(override)
  overrideRef.current = override

  const setLanguage = useCallback(
    async (code: string) => {
      if (!registry.accepts(code)) return false
      if (!sessionRef.current) return false
      if (code === localeRef.current) return true

      const previous = overrideRef.current
      setOverride(code)
      try {
        await updateRef.current.mutateAsync({ language: code })

        return true
      } catch {
        setOverride(previous)

        return false
      }
    },
    [registry],
  )

  const t = useCallback(
    (key: MessageKey, params?: Record<string, string | number>) =>
      registry.translate(locale, key, params),
    [locale, registry],
  )

  const languages = registry.languages()

  const value = useMemo<LanguageContextValue>(
    () => ({
      locale,
      languages,
      t,
      setLanguage,
      accepts: (code: string) => registry.accepts(code),
    }),
    [locale, languages, t, setLanguage, registry],
  )

  return (
    <LanguageContext.Provider value={value}>
      {children}
    </LanguageContext.Provider>
  )
}

/// Read the active language context.
export function useLanguage(): LanguageContextValue {
  const context = useContext(LanguageContext)
  if (!context) {
    throw new Error("useLanguage must be used within a LanguageProvider")
  }

  return context
}

/// Read the active translator and locale.
export function useTranslation() {
  const { t, locale } = useLanguage()

  return { t, locale }
}
