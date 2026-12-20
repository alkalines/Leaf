import { cn } from "cn"

/** Fixed segment identities, so the bars keep their own React keys. */
const STRENGTH_SEGMENTS = [1, 2, 3, 4] as const

type FilledLevel = "weak" | "fair" | "good" | "strong"

const segmentColors: Record<FilledLevel, string> = {
  // interface-style: allowed — password strength status segment
  weak: "bg-destructive",
  // interface-style: allowed — password strength status segment
  fair: "bg-warning",
  // interface-style: allowed — password strength status segment
  good: "bg-info",
  // interface-style: allowed — password strength status segment
  strong: "bg-success",
}

const LEVEL_LABELS: Record<FilledLevel, string> = {
  weak: "Weak",
  fair: "Fair",
  good: "Good",
  strong: "Strong",
}

const MIN_LENGTH = 8

/// Score a candidate password from 0 to 4 for the strength hint.
function scorePassword(password: string) {
  if (password === "") return { score: 0, level: null }
  if (password.length < MIN_LENGTH) return { score: 1, level: "weak" as const }

  let score = 1
  if (password.length >= 12) score += 1
  if (/[a-z]/u.test(password) && /[A-Z]/u.test(password)) score += 1
  if (/\d/u.test(password) && /[^A-Za-z0-9]/u.test(password)) score += 1

  const level: FilledLevel =
    score >= 4 ? "strong" : score === 3 ? "good" : score === 2 ? "fair" : "weak"

  return { score: Math.min(score, 4), level }
}

export type PasswordStrengthMeterProps = {
  /** The password as typed. Renders nothing while it is empty. */
  password: string
  className?: string
}

/**
 * Four-segment strength hint shown while someone picks a new password.
 *
 * The score never gates submission: the panel stays the authority on what is
 * acceptable.
 */
export function PasswordStrengthMeter({
  password,
  className,
}: PasswordStrengthMeterProps) {
  const { score, level } = scorePassword(password)

  if (level === null) return null

  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      {/* Decorative: the live region below is what gets announced. */}
      <div aria-hidden="true" className="flex gap-1">
        {STRENGTH_SEGMENTS.map((segment) => (
          <span
            key={segment}
            className={cn(
              "h-1 flex-1 rounded-full bg-muted transition-colors",
              segment <= score && segmentColors[level],
            )}
          />
        ))}
      </div>

      <p aria-live="polite" className="text-xs text-muted-foreground">
        Password strength:{" "}
        <span className="font-medium text-foreground">
          {LEVEL_LABELS[level]}
        </span>
      </p>
    </div>
  )
}
