//! Language registry: core catalogs, plugin language pack merging, locale
//! validation, user-language resolution, and English fallback.

import {
  enUS,
  type MessageKey,
  type PartialMessageCatalog,
  ptBR,
} from "./catalog"

export type { MessageKey, PartialMessageCatalog } from "./catalog"

/// The installation default when no other language is configured.
export const DEFAULT_LOCALE = "en-US"

/// BCP 47 language tags with an optional script and region, such as `pt-BR`,
/// `es-419`, or `zh-Hant-TW`.
const LOCALE_PATTERN =
  /^[a-z]{2,3}(?:-[A-Z][a-z]{3})?(?:-(?:[A-Z]{2}|[0-9]{3}))?$/

/// Whether a locale code matches the allowed pattern.
export function isValidLocaleCode(code: string): boolean {
  return LOCALE_PATTERN.test(code)
}

/// A language pack supplied by a plugin. A pack can add a new language or
/// fill missing translations for a core language; core keys always win.
export type LanguagePack = {
  code: string
  name?: string
  catalog: PartialMessageCatalog
}

/// One selectable language.
export type LanguageOption = {
  code: string
  label: string
}

type CoreLanguage = {
  code: string
  label: string
  catalog: PartialMessageCatalog
}

const CORE_LANGUAGES: readonly CoreLanguage[] = [
  { code: "en-US", label: "English", catalog: enUS },
  { code: "pt-BR", label: "Português (Brasil)", catalog: ptBR },
]

const CORE_CATALOGS = new Map(
  CORE_LANGUAGES.map((language) => [language.code, language.catalog]),
)

/// Interpolate `{name}` placeholders with the supplied parameters.
function interpolate(
  template: string,
  params?: Record<string, string | number>,
): string {
  if (!params) return template

  return template.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name]

    return value === undefined ? match : String(value)
  })
}

/// The set of available languages and their merged catalogs.
export class LanguageRegistry {
  private readonly catalogs = new Map<string, PartialMessageCatalog>()
  private readonly labels = new Map<string, string>()
  private readonly listeners = new Set<() => void>()
  private cachedLanguages: LanguageOption[] | null = null
  private revision = 0

  constructor(packs: readonly LanguagePack[] = []) {
    this.reset()
    for (const pack of packs) {
      this.registerPack(pack)
    }
  }

  /// Merge a plugin language pack into the registry. Returns false when the
  /// locale code is malformed. Core translations take precedence over a
  /// plugin's keys for the same locale.
  registerPack(pack: LanguagePack): boolean {
    if (!isValidLocaleCode(pack.code)) return false

    const core = CORE_CATALOGS.get(pack.code)
    const current = this.catalogs.get(pack.code) ?? {}
    const merged = core
      ? { ...current, ...pack.catalog, ...core }
      : { ...current, ...pack.catalog }

    this.catalogs.set(pack.code, merged)
    if (!this.labels.has(pack.code)) {
      this.labels.set(pack.code, pack.name ?? pack.code)
    }
    this.bump()

    return true
  }

  /// Restore the core catalogs and drop every plugin language pack.
  reset(): void {
    this.catalogs.clear()
    this.labels.clear()
    for (const language of CORE_LANGUAGES) {
      this.catalogs.set(language.code, language.catalog)
      this.labels.set(language.code, language.label)
    }
    this.bump()
  }

  /// Monotonic version of the registry, used as the React store snapshot.
  version(): number {
    return this.revision
  }

  /// Listen for catalog changes so mounted selectors re-render.
  subscribe(listener: () => void): () => void {
    this.listeners.add(listener)

    return () => {
      this.listeners.delete(listener)
    }
  }

  private bump(): void {
    this.revision += 1
    this.cachedLanguages = null
    for (const listener of this.listeners) {
      listener()
    }
  }

  /// Whether the locale matches the allowed pattern and has a catalog.
  accepts(code: string): boolean {
    return isValidLocaleCode(code) && this.catalogs.has(code)
  }

  /// Every selectable language: core catalogs first, then plugin packs.
  languages(): LanguageOption[] {
    if (this.cachedLanguages) return this.cachedLanguages
    this.cachedLanguages = [...this.catalogs.keys()].map((code) => ({
      code,
      label: this.labels.get(code) ?? code,
    }))
    return this.cachedLanguages
  }

  /// Translate a key in the given locale, falling back to English when the
  /// locale or the key is missing.
  translate(
    locale: string,
    key: MessageKey,
    params?: Record<string, string | number>,
  ): string {
    const catalog = this.catalogs.get(locale)
    const template = catalog?.[key] || enUS[key]

    return interpolate(template, params)
  }
}

/// Build a registry from the core catalogs and optional plugin packs.
export function createLanguageRegistry(
  packs: readonly LanguagePack[] = [],
): LanguageRegistry {
  return new LanguageRegistry(packs)
}

/// The application registry. Plugins register their language packs here.
export const languageRegistry = new LanguageRegistry()

/// Register a plugin language pack on the application registry.
export function registerLanguagePack(pack: LanguagePack): boolean {
  return languageRegistry.registerPack(pack)
}

/// Drop plugin language packs from the application registry.
export function resetLanguagePacks(): void {
  languageRegistry.reset()
}

/// Translate a key through a registry.
export function translate(
  registry: LanguageRegistry,
  locale: string,
  key: MessageKey,
  params?: Record<string, string | number>,
): string {
  return registry.translate(locale, key, params)
}

/// Resolve the locale for a request: a supported user preference wins, then
/// the installation default, then English.
export function resolveLocale(
  requested: string | null | undefined,
  installationDefault: string,
  registry: LanguageRegistry,
): string {
  if (requested && registry.accepts(requested)) return requested
  if (registry.accepts(installationDefault)) return installationDefault

  return DEFAULT_LOCALE
}

/// Apply a locale choice, keeping the previous locale when the requested one
/// is malformed or has no catalog.
export function chooseLocale(
  current: string,
  requested: string,
  registry: LanguageRegistry,
): string {
  return registry.accepts(requested) ? requested : current
}
