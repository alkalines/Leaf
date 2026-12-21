/// How long ago a duration in seconds was, in one unit.
///
/// The panel computes observation ages, so the screen formats the server's
/// reading instead of comparing timestamps against the browser clock.
export function formatAgeSeconds(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 5) {
    return "just now"
  }

  if (seconds < 60) {
    return `${seconds} ${plural(seconds, "second")} ago`
  }

  const minutes = Math.floor(seconds / 60)
  if (minutes < 60) {
    return `${minutes} ${plural(minutes, "minute")} ago`
  }

  const hours = Math.floor(minutes / 60)
  if (hours < 24) {
    return `${hours} ${plural(hours, "hour")} ago`
  }

  const days = Math.floor(hours / 24)

  return `${days} ${plural(days, "day")} ago`
}

/// How long ago a timestamp was, in one unit.
///
/// The admin screens read a node's liveness from this: an ISO timestamp tells a
/// reader nothing at a glance, and "3 minutes ago" is the fact they want. One
/// unit, never two, so the column stays narrow.
export function formatAge(
  timestamp: string | null | undefined,
  now: Date = new Date(),
): string {
  if (!timestamp) {
    return "never"
  }

  const seconds = Math.floor((now.getTime() - Date.parse(timestamp)) / 1000)

  return formatAgeSeconds(seconds)
}

function plural(count: number, unit: string): string {
  return count === 1 ? unit : `${unit}s`
}
