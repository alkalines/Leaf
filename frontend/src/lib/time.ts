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

function plural(count: number, unit: string): string {
  return count === 1 ? unit : `${unit}s`
}
