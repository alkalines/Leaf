import { describe, expect, it } from "vitest"
import {
  chooseLocale,
  createLanguageRegistry,
  DEFAULT_LOCALE,
  isValidLocaleCode,
  resolveLocale,
  translate,
} from "./index"

describe("language catalogs", () => {
  it("uses the catalog of a known locale", () => {
    const registry = createLanguageRegistry()

    expect(translate(registry, "pt-BR", "shell.nav.settings")).toBe(
      "Configurações",
    )
  })

  it("rejects an unknown locale and keeps the previous one", () => {
    const registry = createLanguageRegistry()

    expect(isValidLocaleCode("xx-XX")).toBe(true)
    expect(registry.accepts("xx-XX")).toBe(false)
    expect(chooseLocale("pt-BR", "xx-XX", registry)).toBe("pt-BR")
    expect(chooseLocale("pt-BR", "../pt-BR", registry)).toBe("pt-BR")
    expect(registry.accepts("pt-BR")).toBe(true)
  })

  it("falls back to English when a translation is missing", () => {
    const registry = createLanguageRegistry()

    expect(translate(registry, "pt-BR", "settings.changeEmail.updated")).toBe(
      "Email updated.",
    )
  })

  it("resolves a user language and falls back to the installation default then English", () => {
    const registry = createLanguageRegistry()

    expect(resolveLocale("pt-BR", "en-US", registry)).toBe("pt-BR")
    expect(resolveLocale(null, "pt-BR", registry)).toBe("pt-BR")
    expect(resolveLocale("xx-XX", "pt-BR", registry)).toBe("pt-BR")
    expect(resolveLocale(undefined, "xx-XX", registry)).toBe(DEFAULT_LOCALE)
  })

  it("interpolates parameters", () => {
    const registry = createLanguageRegistry()

    expect(translate(registry, "pt-BR", "dashboard.total", { count: 3 })).toBe(
      "3 no total",
    )
  })
})

describe("plugin language packs", () => {
  it("adds a selectable language and falls back to English for missing keys", () => {
    const registry = createLanguageRegistry([
      {
        code: "es-ES",
        name: "Español",
        catalog: {
          "shell.nav.servers": "Servidores",
          "shell.nav.settings": "Ajustes",
        },
      },
    ])

    expect(registry.languages()).toContainEqual({
      code: "es-ES",
      label: "Español",
    })
    expect(translate(registry, "es-ES", "shell.nav.settings")).toBe("Ajustes")
    expect(translate(registry, "es-ES", "shell.nav.label")).toBe("Main")
  })

  it("keeps core strings when a plugin redefines a core key", () => {
    const registry = createLanguageRegistry([
      {
        code: "pt-BR",
        catalog: {
          "shell.nav.settings": "Ajustes",
          "settings.changeEmail.updated": "E-mail atualizado.",
        },
      },
    ])

    expect(translate(registry, "pt-BR", "shell.nav.settings")).toBe(
      "Configurações",
    )
    expect(translate(registry, "pt-BR", "settings.changeEmail.updated")).toBe(
      "E-mail atualizado.",
    )
  })

  it("rejects a plugin pack with a malformed locale code", () => {
    const registry = createLanguageRegistry([{ code: "../evil", catalog: {} }])

    expect(registry.languages().map((language) => language.code)).not.toContain(
      "../evil",
    )
  })
})
