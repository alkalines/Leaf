/// The allocation's displayed address: the operator alias replacing the bind
/// host with the port kept, or the resolved address alone.
export function allocationAddressLabel(allocation: {
  address: string
  alias?: string | null
  port?: number
  show_port?: boolean
}): string {
  if (!allocation.alias) {
    return allocation.address
  }
  if (allocation.show_port === false || allocation.port === undefined) {
    return allocation.alias
  }

  return `${allocation.alias}:${allocation.port}`
}
