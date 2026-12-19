//! Address helpers for the IP group and IPv6 subnet sheets.

const MAX_RANGE_ADDRESSES = 5000

/// Parse a dotted IPv4 address into an unsigned 32-bit number.
export function parseIpv4(value: string): number | null {
  const parts = value.trim().split(".")
  if (parts.length !== 4) {
    return null
  }
  let result = 0
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) {
      return null
    }
    const octet = Number(part)
    if (octet > 255) {
      return null
    }
    result = result * 256 + octet
  }
  return result
}

/// Render an unsigned 32-bit number as a dotted IPv4 address.
export function formatIpv4(value: number): string {
  return [
    value >>> 24,
    (value >>> 16) & 255,
    (value >>> 8) & 255,
    value & 255,
  ].join(".")
}

/// Expand an inclusive IPv4 range into addresses not already staged.
export function expandIpv4Range(
  first: string,
  last: string,
  existing: readonly string[],
): { added: string[]; error: string | null } {
  const start = parseIpv4(first)
  const end = parseIpv4(last)
  if (start === null || end === null) {
    return { added: [], error: "Enter valid IPv4 addresses." }
  }
  if (start > end) {
    return { added: [], error: "First IP must not follow last IP." }
  }
  if (end - start + 1 > MAX_RANGE_ADDRESSES) {
    return {
      added: [],
      error: `At most ${MAX_RANGE_ADDRESSES} addresses per range.`,
    }
  }
  const present = new Set(existing)
  const added: string[] = []
  for (let value = start; value <= end; value += 1) {
    const address = formatIpv4(value)
    if (!present.has(address)) {
      added.push(address)
      present.add(address)
    }
  }
  return { added, error: null }
}

/// Derive the dotted IPv4 or compressed IPv6 netmask from a CIDR value.
export function netmaskFromCidr(cidr: string): string {
  const [address, prefixText] = cidr.trim().split("/")
  if (address === undefined || prefixText === undefined) {
    return ""
  }
  const prefix = Number(prefixText)
  if (!Number.isInteger(prefix) || prefix < 0) {
    return ""
  }
  if (address.includes(":")) {
    if (prefix > 128) {
      return ""
    }
    const groups: string[] = []
    for (let index = 0; index < 8; index += 1) {
      const remaining = prefix - index * 16
      let value = 0
      if (remaining >= 16) {
        value = 0xffff
      } else if (remaining > 0) {
        value = (0xffff << (16 - remaining)) & 0xffff
      }
      groups.push(value.toString(16))
    }
    return compressIpv6(groups)
  }
  if (prefix > 32) {
    return ""
  }
  const mask = prefix === 0 ? 0 : (0xffffffff << (32 - prefix)) >>> 0
  return formatIpv4(mask)
}

function compressIpv6(groups: readonly string[]): string {
  let bestStart = -1
  let bestLength = 0
  for (let index = 0; index < groups.length; ) {
    if (groups[index] !== "0") {
      index += 1
      continue
    }
    let end = index
    while (end < groups.length && groups[end] === "0") {
      end += 1
    }
    if (end - index > bestLength) {
      bestStart = index
      bestLength = end - index
    }
    index = end
  }
  if (bestLength < 2) {
    return groups.join(":")
  }
  const before = groups.slice(0, bestStart).join(":")
  const after = groups.slice(bestStart + bestLength).join(":")
  return `${before}::${after}`
}
