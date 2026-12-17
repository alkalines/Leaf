/// Whether an admin capability's backend endpoints exist in the generated SDK.
///
/// Volumes, networking, and monitoring arrive in a later parity change, so
/// their navigation entries, routes, and controls stay hidden until then.
export const adminCapabilities = {
  volumes: false,
  networking: false,
  monitoring: false,
} as const

/// One capability whose availability gates an admin section.
export type AdminCapability = keyof typeof adminCapabilities

/// Whether a capability is available. An absent capability is always
/// available; a named one depends on its integration flag.
export function isCapabilityAvailable(
  capability: AdminCapability | undefined,
): boolean {
  return capability === undefined || adminCapabilities[capability]
}
