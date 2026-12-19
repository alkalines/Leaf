import { useMutation, useQuery } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import {
  advanceInstallerRequirements,
  completeInstaller,
  getInstaller,
  getInstallerEggs,
  type InstallerCompletionView,
  validateInstallerCache,
  validateInstallerContent,
  validateInstallerDatabase,
  validateInstallerEnvironment,
  validateInstallerQueue,
  validateInstallerSession,
} from "@/client"
import { PageHeader, Surface } from "@/components/interface/primitives"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import { errorMessage } from "@/features/sessions/hooks"
import { ApiError, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

/// The first-run web installer walk: requirements, environment, database,
/// initial content, cache, queue, session, and the first administrator.
export function InstallerWizard() {
  const { t } = useTranslation()
  const [step, setStep] = useState("requirements")
  const [panelName, setPanelName] = useState("Leaf")
  const [panelUrl, setPanelUrl] = useState("http://localhost:8080")
  const [environment, setEnvironment] = useState("production")
  const [debug, setDebug] = useState(false)
  const [timezone, setTimezone] = useState("UTC")
  const [language, setLanguage] = useState("en-US")
  const [dbHost, setDbHost] = useState("localhost")
  const [dbPort, setDbPort] = useState("5432")
  const [dbName, setDbName] = useState("leaf")
  const [dbUsername, setDbUsername] = useState("leaf")
  const [dbPassword, setDbPassword] = useState("")
  const [selectedEggs, setSelectedEggs] = useState<string[]>([])
  const [cacheDriver, setCacheDriver] = useState("database")
  const [cacheHost, setCacheHost] = useState("localhost")
  const [cachePort, setCachePort] = useState("6379")
  const [queueDriver, setQueueDriver] = useState("database")
  const [queueHost, setQueueHost] = useState("localhost")
  const [queuePort, setQueuePort] = useState("6379")
  const [sessionDriver, setSessionDriver] = useState("database")
  const [sessionLifetime, setSessionLifetime] = useState("120")
  const [adminEmail, setAdminEmail] = useState("")
  const [adminUsername, setAdminUsername] = useState("")
  const [adminPassword, setAdminPassword] = useState("")
  const [adminDisplayName, setAdminDisplayName] = useState("")
  const [completed, setCompleted] = useState<InstallerCompletionView | null>(
    null,
  )

  const status = useQuery({
    queryKey: ["installer"],
    retry: false,
    queryFn: async () => {
      try {
        const { data } = await getInstaller({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
  const catalog = useQuery({
    queryKey: ["installer", "eggs"],
    enabled: status.isSuccess,
    queryFn: async () => {
      try {
        const { data } = await getInstallerEggs({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  useEffect(() => {
    const languages = status.data?.languages ?? []
    if (languages.length > 0 && !languages.includes(language)) {
      setLanguage(languages[0])
    }
  }, [status.data, language])

  const advance = useMutation({
    mutationFn: async (current: string) => {
      if (current === "requirements") {
        const { data } = await advanceInstallerRequirements({
          throwOnError: true,
        })
        return data?.next ?? "environment"
      }
      if (current === "environment") {
        const { data } = await validateInstallerEnvironment({
          body: {
            panel_name: panelName,
            panel_url: panelUrl,
            environment,
            debug,
            timezone,
            language,
          },
          throwOnError: true,
        })
        return data?.next ?? "database"
      }
      if (current === "database") {
        const { data } = await validateInstallerDatabase({
          body: {
            host: dbHost,
            port: Number(dbPort),
            database: dbName,
            username: dbUsername,
            password: dbPassword,
          },
          throwOnError: true,
        })
        return data?.next ?? "content"
      }
      if (current === "content") {
        const { data } = await validateInstallerContent({
          body: { eggs: selectedEggs },
          throwOnError: true,
        })
        return data?.next ?? "cache"
      }
      if (current === "cache") {
        const { data } = await validateInstallerCache({
          body: {
            driver: cacheDriver,
            host: cacheDriver === "redis" ? cacheHost : null,
            port: cacheDriver === "redis" ? Number(cachePort) : null,
          },
          throwOnError: true,
        })
        return data?.next ?? "queue"
      }
      if (current === "queue") {
        const { data } = await validateInstallerQueue({
          body: {
            driver: queueDriver,
            host: queueDriver === "redis" ? queueHost : null,
            port: queueDriver === "redis" ? Number(queuePort) : null,
          },
          throwOnError: true,
        })
        return data?.next ?? "session"
      }
      const { data } = await validateInstallerSession({
        body: {
          driver: sessionDriver,
          lifetime_minutes: Number(sessionLifetime),
        },
        throwOnError: true,
      })
      return data?.next ?? "admin"
    },
    onSuccess: (next) => setStep(next),
  })

  const complete = useMutation({
    mutationFn: async () => {
      const { data } = await completeInstaller({
        body: {
          environment: {
            panel_name: panelName,
            panel_url: panelUrl,
            environment,
            debug,
            timezone,
            language,
          },
          database: {
            host: dbHost,
            port: Number(dbPort),
            database: dbName,
            username: dbUsername,
            password: dbPassword,
          },
          eggs: selectedEggs,
          cache: {
            driver: cacheDriver,
            host: cacheDriver === "redis" ? cacheHost : null,
            port: cacheDriver === "redis" ? Number(cachePort) : null,
          },
          queue: {
            driver: queueDriver,
            host: queueDriver === "redis" ? queueHost : null,
            port: queueDriver === "redis" ? Number(queuePort) : null,
          },
          session: {
            driver: sessionDriver,
            lifetime_minutes: Number(sessionLifetime),
          },
          admin: {
            email: adminEmail,
            username: adminUsername.trim() === "" ? null : adminUsername,
            password: adminPassword,
            display_name:
              adminDisplayName.trim() === "" ? null : adminDisplayName,
          },
        },
        throwOnError: true,
      })
      return data
    },
    onSuccess: (data) => setCompleted(data ?? null),
  })

  function toggleEgg(identifier: string) {
    setSelectedEggs((previous) =>
      previous.includes(identifier)
        ? previous.filter((item) => item !== identifier)
        : [...previous, identifier],
    )
  }

  if (status.isError) {
    const error = toApiError(status.error)
    const unavailable = error instanceof ApiError && error.status === 404
    return (
      <main className="mx-auto flex min-h-dvh max-w-2xl flex-col gap-4 p-6">
        <PageHeader title={t("installer.title")} />
        <Surface className="p-4">
          <p role="alert" className="text-sm">
            {unavailable
              ? t("installer.unavailable")
              : errorMessage(status.error)}
          </p>
        </Surface>
      </main>
    )
  }

  if (completed) {
    return (
      <main className="mx-auto flex min-h-dvh max-w-2xl flex-col gap-4 p-6">
        <PageHeader
          title={t("installer.title")}
          description={t("installer.completeTitle")}
        />
        <Surface className="flex flex-col gap-2 p-4 text-sm">
          <p>{t("installer.completeBody")}</p>
          <p className="text-muted-foreground">
            {t("installer.adminId", { id: completed.admin_user_id })}
          </p>
          <p className="text-muted-foreground">
            {t("installer.eggsStarted", {
              eggs: completed.eggs.join(", ") || t("common.none"),
            })}
          </p>
          <a className="underline underline-offset-4" href="/auth/sign-in">
            {t("installer.signIn")}
          </a>
        </Surface>
      </main>
    )
  }

  if (!status.data) {
    return (
      <main className="mx-auto flex min-h-dvh max-w-2xl flex-col gap-4 p-6">
        <PageHeader title={t("installer.title")} />
        <p className="text-sm text-muted-foreground">
          {t("installer.loading")}
        </p>
      </main>
    )
  }

  const steps = status.data.steps
  const requirements = status.data.requirements
  const failure = advance.error ?? complete.error

  return (
    <main className="mx-auto flex min-h-dvh max-w-2xl flex-col gap-6 p-6">
      <PageHeader
        title={t("installer.title")}
        description={t("installer.description")}
      />

      <ol className="flex flex-wrap gap-2 text-xs text-muted-foreground">
        {steps.map((entry) => (
          <li
            key={entry.id}
            className={
              entry.id === step ? "font-medium text-foreground" : undefined
            }
          >
            {entry.title}
          </li>
        ))}
      </ol>

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      <Surface className="flex flex-col gap-4 p-4">
        {step === "requirements" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">
              {t("installer.requirements")}
            </h2>
            <ul className="flex flex-col gap-2 text-sm">
              {requirements.requirements.map((requirement) => (
                <li key={requirement.key} className="flex items-start gap-2">
                  <Badge
                    variant={requirement.passed ? "secondary" : "destructive"}
                  >
                    {requirement.passed
                      ? t("installer.ok")
                      : t("installer.missing")}
                  </Badge>
                  <span>
                    {requirement.label}
                    {requirement.detail ? `: ${requirement.detail}` : ""}
                  </span>
                </li>
              ))}
            </ul>
            {!requirements.passed ? (
              <p className="text-sm text-destructive">
                {t("installer.missingRequirements", {
                  list: requirements.missing.join(", "),
                })}
              </p>
            ) : null}
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending || !requirements.passed}
                onClick={() => advance.mutate(step)}
              >
                {t("installer.continue")}
              </Button>
            </div>
          </div>
        ) : null}

        {step === "environment" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">
              {t("installer.environment")}
            </h2>
            <Field
              id="installer-panel-name"
              label={t("installer.panelName")}
              value={panelName}
              onChange={setPanelName}
              required
            />
            <Field
              id="installer-panel-url"
              label={t("installer.panelUrl")}
              value={panelUrl}
              onChange={setPanelUrl}
              required
            />
            <div className="flex flex-col gap-1.5">
              <label
                htmlFor="installer-environment"
                className="text-sm font-medium"
              >
                {t("installer.environment")}
              </label>
              <SelectInput
                id="installer-environment"
                value={environment}
                onChange={setEnvironment}
              >
                <SelectOption value="production">
                  {t("installer.production")}
                </SelectOption>
                <SelectOption value="development">
                  {t("installer.development")}
                </SelectOption>
              </SelectInput>
            </div>
            <div className="flex items-center gap-2 text-sm">
              <Switch
                id="installer-debug"
                checked={debug}
                onCheckedChange={setDebug}
              />
              <label htmlFor="installer-debug">
                {t("installer.debugMode")}
              </label>
            </div>
            <Field
              id="installer-timezone"
              label={t("installer.timezone")}
              value={timezone}
              onChange={setTimezone}
              required
            />
            <div className="flex flex-col gap-1.5">
              <label
                htmlFor="installer-language"
                className="text-sm font-medium"
              >
                {t("installer.language")}
              </label>
              <SelectInput
                id="installer-language"
                value={language}
                onChange={setLanguage}
              >
                {status.data.languages.map((code) => (
                  <SelectOption key={code} value={code}>
                    {code}
                  </SelectOption>
                ))}
              </SelectInput>
            </div>
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                {t("installer.continue")}
              </Button>
            </div>
          </div>
        ) : null}

        {step === "database" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">{t("installer.database")}</h2>
            <Field
              id="installer-db-host"
              label={t("installer.host")}
              value={dbHost}
              onChange={setDbHost}
              required
            />
            <Field
              id="installer-db-port"
              label={t("installer.port")}
              type="number"
              value={dbPort}
              onChange={setDbPort}
              required
            />
            <Field
              id="installer-db-name"
              label={t("installer.databaseName")}
              value={dbName}
              onChange={setDbName}
              required
            />
            <Field
              id="installer-db-username"
              label={t("installer.username")}
              value={dbUsername}
              onChange={setDbUsername}
              required
            />
            <Field
              id="installer-db-password"
              label={t("installer.password")}
              type="password"
              value={dbPassword}
              onChange={setDbPassword}
            />
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                {t("installer.continue")}
              </Button>
            </div>
          </div>
        ) : null}

        {step === "content" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">
              {t("installer.initialContent")}
            </h2>
            <p className="text-sm text-muted-foreground">
              {t("installer.chooseEggs")}
            </p>
            {(catalog.data?.categories ?? []).map((category) => (
              <div key={category.name} className="flex flex-col gap-2">
                <h3 className="text-sm font-medium">{category.name}</h3>
                {category.eggs.map((egg) => (
                  <label
                    key={egg.id}
                    className="flex items-start gap-2 text-sm"
                  >
                    <input
                      type="checkbox"
                      checked={selectedEggs.includes(egg.id)}
                      onChange={() => toggleEgg(egg.id)}
                    />
                    <span>
                      {egg.name}
                      <span className="block text-xs text-muted-foreground">
                        {egg.description}
                      </span>
                    </span>
                  </label>
                ))}
              </div>
            ))}
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                {t("installer.continue")}
              </Button>
            </div>
          </div>
        ) : null}

        {step === "cache" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">{t("installer.cache")}</h2>
            <div className="flex flex-col gap-1.5">
              <label
                htmlFor="installer-cache-driver"
                className="text-sm font-medium"
              >
                {t("installer.driver")}
              </label>
              <SelectInput
                id="installer-cache-driver"
                value={cacheDriver}
                onChange={setCacheDriver}
              >
                <SelectOption value="database">
                  {t("installer.database")}
                </SelectOption>
                <SelectOption value="file">{t("installer.file")}</SelectOption>
                <SelectOption value="memory">
                  {t("installer.memory")}
                </SelectOption>
                <SelectOption value="redis">
                  {t("installer.redis")}
                </SelectOption>
              </SelectInput>
            </div>
            {cacheDriver === "redis" ? (
              <>
                <Field
                  id="installer-cache-host"
                  label={t("installer.host")}
                  value={cacheHost}
                  onChange={setCacheHost}
                  required
                />
                <Field
                  id="installer-cache-port"
                  label={t("installer.port")}
                  type="number"
                  value={cachePort}
                  onChange={setCachePort}
                  required
                />
              </>
            ) : null}
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                {t("installer.continue")}
              </Button>
            </div>
          </div>
        ) : null}

        {step === "queue" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">{t("installer.queue")}</h2>
            <div className="flex flex-col gap-1.5">
              <label
                htmlFor="installer-queue-driver"
                className="text-sm font-medium"
              >
                {t("installer.driver")}
              </label>
              <SelectInput
                id="installer-queue-driver"
                value={queueDriver}
                onChange={setQueueDriver}
              >
                <SelectOption value="database">
                  {t("installer.database")}
                </SelectOption>
                <SelectOption value="redis">
                  {t("installer.redis")}
                </SelectOption>
                <SelectOption value="sync">{t("installer.sync")}</SelectOption>
              </SelectInput>
            </div>
            {queueDriver === "redis" ? (
              <>
                <Field
                  id="installer-queue-host"
                  label={t("installer.host")}
                  value={queueHost}
                  onChange={setQueueHost}
                  required
                />
                <Field
                  id="installer-queue-port"
                  label={t("installer.port")}
                  type="number"
                  value={queuePort}
                  onChange={setQueuePort}
                  required
                />
              </>
            ) : null}
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                {t("installer.continue")}
              </Button>
            </div>
          </div>
        ) : null}

        {step === "session" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">{t("installer.session")}</h2>
            <div className="flex flex-col gap-1.5">
              <label
                htmlFor="installer-session-driver"
                className="text-sm font-medium"
              >
                {t("installer.driver")}
              </label>
              <SelectInput
                id="installer-session-driver"
                value={sessionDriver}
                onChange={setSessionDriver}
              >
                <SelectOption value="database">
                  {t("installer.database")}
                </SelectOption>
                <SelectOption value="file">{t("installer.file")}</SelectOption>
                <SelectOption value="cookie">
                  {t("installer.cookie")}
                </SelectOption>
                <SelectOption value="redis">
                  {t("installer.redis")}
                </SelectOption>
              </SelectInput>
            </div>
            <Field
              id="installer-session-lifetime"
              label={t("installer.lifetime")}
              type="number"
              value={sessionLifetime}
              onChange={setSessionLifetime}
              required
            />
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                {t("installer.continue")}
              </Button>
            </div>
          </div>
        ) : null}

        {step === "admin" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">
              {t("installer.administrator")}
            </h2>
            <Field
              id="installer-admin-email"
              label={t("installer.email")}
              type="email"
              value={adminEmail}
              onChange={setAdminEmail}
              required
            />
            <Field
              id="installer-admin-username"
              label={t("installer.username")}
              value={adminUsername}
              onChange={setAdminUsername}
            />
            <Field
              id="installer-admin-password"
              label={t("installer.password")}
              type="password"
              value={adminPassword}
              onChange={setAdminPassword}
              required
            />
            <Field
              id="installer-admin-display-name"
              label={t("installer.displayName")}
              value={adminDisplayName}
              onChange={setAdminDisplayName}
            />
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={complete.isPending}
                onClick={() => complete.mutate(undefined)}
              >
                {complete.isPending
                  ? t("installer.installing")
                  : t("installer.complete")}
              </Button>
            </div>
          </div>
        ) : null}
      </Surface>
    </main>
  )
}
