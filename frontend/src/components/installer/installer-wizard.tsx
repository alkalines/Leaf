import { useMutation, useQuery } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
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
import { Checkbox } from "@/components/ui/checkbox"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { errorMessage } from "@/features/sessions/hooks"
import { ApiError, toApiError } from "@/lib/api"

/// The first-run web installer walk: requirements, environment, database,
/// initial content, cache, queue, session, and the first administrator.
export function InstallerWizard() {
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
        <PageHeader title="Installer" />
        <Surface className="p-4">
          <p role="alert" className="text-sm">
            {unavailable
              ? "The installer is not available on this panel."
              : errorMessage(status.error)}
          </p>
        </Surface>
      </main>
    )
  }

  if (completed) {
    return (
      <main className="mx-auto flex min-h-dvh max-w-2xl flex-col gap-4 p-6">
        <PageHeader title="Installer" description="Installation complete" />
        <Surface className="flex flex-col gap-2 p-4 text-sm">
          <p>The panel is ready. Sign in with the administrator account.</p>
          <p className="text-muted-foreground">
            Administrator id: {completed.admin_user_id}
          </p>
          <p className="text-muted-foreground">
            Eggs started: {completed.eggs.join(", ") || "None"}
          </p>
          <Link
            to="/auth/sign-in"
            className="text-sm underline underline-offset-4"
          >
            Sign in
          </Link>
        </Surface>
      </main>
    )
  }

  if (!status.data) {
    return (
      <main className="mx-auto flex min-h-dvh max-w-2xl flex-col gap-4 p-6">
        <PageHeader title="Installer" />
        <p className="text-sm text-muted-foreground">Loading installer…</p>
      </main>
    )
  }

  const steps = status.data.steps
  const requirements = status.data.requirements
  const failure = advance.error ?? complete.error

  return (
    <main className="mx-auto flex min-h-dvh max-w-2xl flex-col gap-6 p-6">
      <PageHeader
        title="Installer"
        description="Configure the panel for first use."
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
            <h2 className="text-sm font-medium">Requirements</h2>
            <ul className="flex flex-col gap-2 text-sm">
              {requirements.requirements.map((requirement) => (
                <li key={requirement.key} className="flex items-start gap-2">
                  <Badge
                    variant={requirement.passed ? "secondary" : "destructive"}
                  >
                    {requirement.passed ? "OK" : "Missing"}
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
                Missing requirements: {requirements.missing.join(", ")}
              </p>
            ) : null}
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending || !requirements.passed}
                onClick={() => advance.mutate(step)}
              >
                Continue
              </Button>
            </div>
          </div>
        ) : null}

        {step === "environment" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">Environment</h2>
            <Field>
              <FieldLabel htmlFor="installer-panel-name">Panel name</FieldLabel>
              <Input
                id="installer-panel-name"
                value={panelName}
                onChange={(event) => setPanelName(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-panel-url">Panel URL</FieldLabel>
              <Input
                id="installer-panel-url"
                value={panelUrl}
                onChange={(event) => setPanelUrl(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-environment">
                Environment
              </FieldLabel>
              <Select value={environment} onValueChange={setEnvironment}>
                <SelectTrigger id="installer-environment" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="production">Production</SelectItem>
                  <SelectItem value="development">Development</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <div className="flex items-center gap-2 text-sm">
              <Switch
                id="installer-debug"
                checked={debug}
                onCheckedChange={setDebug}
              />
              <Label htmlFor="installer-debug">Debug mode</Label>
            </div>
            <Field>
              <FieldLabel htmlFor="installer-timezone">Timezone</FieldLabel>
              <Input
                id="installer-timezone"
                value={timezone}
                onChange={(event) => setTimezone(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-language">Language</FieldLabel>
              <Select value={language} onValueChange={setLanguage}>
                <SelectTrigger id="installer-language" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {status.data.languages.map((code) => (
                    <SelectItem key={code} value={code}>
                      {code}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                Continue
              </Button>
            </div>
          </div>
        ) : null}

        {step === "database" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">Database</h2>
            <Field>
              <FieldLabel htmlFor="installer-db-host">Host</FieldLabel>
              <Input
                id="installer-db-host"
                value={dbHost}
                onChange={(event) => setDbHost(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-db-port">Port</FieldLabel>
              <Input
                id="installer-db-port"
                type="number"
                value={dbPort}
                onChange={(event) => setDbPort(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-db-name">Database name</FieldLabel>
              <Input
                id="installer-db-name"
                value={dbName}
                onChange={(event) => setDbName(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-db-username">Username</FieldLabel>
              <Input
                id="installer-db-username"
                value={dbUsername}
                onChange={(event) => setDbUsername(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-db-password">Password</FieldLabel>
              <Input
                id="installer-db-password"
                type="password"
                value={dbPassword}
                onChange={(event) => setDbPassword(event.target.value)}
              />
            </Field>
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                Continue
              </Button>
            </div>
          </div>
        ) : null}

        {step === "content" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">Initial content</h2>
            <p className="text-sm text-muted-foreground">
              Choose the eggs to install.
            </p>
            {(catalog.data?.categories ?? []).map((category) => (
              <div key={category.name} className="flex flex-col gap-2">
                <h3 className="text-sm font-medium">{category.name}</h3>
                {category.eggs.map((egg) => (
                  <Field
                    key={egg.id}
                    orientation="horizontal"
                    className="items-start"
                  >
                    <Checkbox
                      id={`installer-egg-${egg.id}`}
                      checked={selectedEggs.includes(egg.id)}
                      onCheckedChange={() => toggleEgg(egg.id)}
                    />
                    <div className="flex flex-col gap-0.5">
                      <FieldLabel htmlFor={`installer-egg-${egg.id}`}>
                        {egg.name}
                      </FieldLabel>
                      <p className="text-xs text-muted-foreground">
                        {egg.description}
                      </p>
                    </div>
                  </Field>
                ))}
              </div>
            ))}
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                Continue
              </Button>
            </div>
          </div>
        ) : null}

        {step === "cache" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">Cache</h2>
            <Field>
              <FieldLabel htmlFor="installer-cache-driver">Driver</FieldLabel>
              <Select value={cacheDriver} onValueChange={setCacheDriver}>
                <SelectTrigger id="installer-cache-driver" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="database">Database</SelectItem>
                  <SelectItem value="file">File</SelectItem>
                  <SelectItem value="memory">Memory</SelectItem>
                  <SelectItem value="redis">Redis</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            {cacheDriver === "redis" ? (
              <>
                <Field>
                  <FieldLabel htmlFor="installer-cache-host">Host</FieldLabel>
                  <Input
                    id="installer-cache-host"
                    value={cacheHost}
                    onChange={(event) => setCacheHost(event.target.value)}
                    required
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="installer-cache-port">Port</FieldLabel>
                  <Input
                    id="installer-cache-port"
                    type="number"
                    value={cachePort}
                    onChange={(event) => setCachePort(event.target.value)}
                    required
                  />
                </Field>
              </>
            ) : null}
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                Continue
              </Button>
            </div>
          </div>
        ) : null}

        {step === "queue" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">Queue</h2>
            <Field>
              <FieldLabel htmlFor="installer-queue-driver">Driver</FieldLabel>
              <Select value={queueDriver} onValueChange={setQueueDriver}>
                <SelectTrigger id="installer-queue-driver" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="database">Database</SelectItem>
                  <SelectItem value="redis">Redis</SelectItem>
                  <SelectItem value="sync">Sync</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            {queueDriver === "redis" ? (
              <>
                <Field>
                  <FieldLabel htmlFor="installer-queue-host">Host</FieldLabel>
                  <Input
                    id="installer-queue-host"
                    value={queueHost}
                    onChange={(event) => setQueueHost(event.target.value)}
                    required
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="installer-queue-port">Port</FieldLabel>
                  <Input
                    id="installer-queue-port"
                    type="number"
                    value={queuePort}
                    onChange={(event) => setQueuePort(event.target.value)}
                    required
                  />
                </Field>
              </>
            ) : null}
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                Continue
              </Button>
            </div>
          </div>
        ) : null}

        {step === "session" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">Session</h2>
            <Field>
              <FieldLabel htmlFor="installer-session-driver">Driver</FieldLabel>
              <Select value={sessionDriver} onValueChange={setSessionDriver}>
                <SelectTrigger id="installer-session-driver" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="database">Database</SelectItem>
                  <SelectItem value="file">File</SelectItem>
                  <SelectItem value="cookie">Cookie</SelectItem>
                  <SelectItem value="redis">Redis</SelectItem>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-session-lifetime">
                Lifetime (minutes)
              </FieldLabel>
              <Input
                id="installer-session-lifetime"
                type="number"
                value={sessionLifetime}
                onChange={(event) => setSessionLifetime(event.target.value)}
                required
              />
            </Field>
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={advance.isPending}
                onClick={() => advance.mutate(step)}
              >
                Continue
              </Button>
            </div>
          </div>
        ) : null}

        {step === "admin" ? (
          <div className="flex flex-col gap-3">
            <h2 className="text-sm font-medium">Administrator</h2>
            <Field>
              <FieldLabel htmlFor="installer-admin-email">Email</FieldLabel>
              <Input
                id="installer-admin-email"
                type="email"
                value={adminEmail}
                onChange={(event) => setAdminEmail(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-admin-username">
                Username
              </FieldLabel>
              <Input
                id="installer-admin-username"
                value={adminUsername}
                onChange={(event) => setAdminUsername(event.target.value)}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-admin-password">
                Password
              </FieldLabel>
              <Input
                id="installer-admin-password"
                type="password"
                value={adminPassword}
                onChange={(event) => setAdminPassword(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="installer-admin-display-name">
                Display name
              </FieldLabel>
              <Input
                id="installer-admin-display-name"
                value={adminDisplayName}
                onChange={(event) => setAdminDisplayName(event.target.value)}
              />
            </Field>
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={complete.isPending}
                onClick={() => complete.mutate(undefined)}
              >
                {complete.isPending ? "Installing…" : "Complete"}
              </Button>
            </div>
          </div>
        ) : null}
      </Surface>
    </main>
  )
}
