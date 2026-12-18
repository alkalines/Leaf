//! Audit ledger queries: server-side filters and cursor pages.
//!
//! The four audit views share these hooks: the global administrator feed,
//! one organization's membership-scoped log, the caller's own activity, and
//! one server's audit feed.

import { useInfiniteQuery } from "@tanstack/react-query"
import type { AuditListResponse } from "@/client"
import { client } from "@/client/client.gen"
import { toApiError } from "@/lib/api"

/// The server-side filters shared by the audit list views.
export type AuditFilters = {
  category: string
  event: string
  outcome: string
  actor_id: string
  organization_id: string
  subject_type: string
  subject_id: string
  from: string
  to: string
}

/// The empty filter set: every list starts unfiltered.
export const EMPTY_AUDIT_FILTERS: AuditFilters = {
  category: "",
  event: "",
  outcome: "",
  actor_id: "",
  organization_id: "",
  subject_type: "",
  subject_id: "",
  from: "",
  to: "",
}

/// Trim every filter value before it becomes a query parameter.
export function normalizeAuditFilters(filters: AuditFilters): AuditFilters {
  return {
    category: filters.category.trim(),
    event: filters.event.trim(),
    outcome: filters.outcome.trim(),
    actor_id: filters.actor_id.trim(),
    organization_id: filters.organization_id.trim(),
    subject_type: filters.subject_type.trim(),
    subject_id: filters.subject_id.trim(),
    from: filters.from.trim(),
    to: filters.to.trim(),
  }
}

/// The scope of an audit list: the global administrator feed, one
/// organization, the caller's own activity, or one server.
export type AuditScope =
  | { kind: "global" }
  | { kind: "organization"; organizationId: string }
  | { kind: "account" }
  | { kind: "server"; serverId: string }

function auditUrl(scope: AuditScope): string {
  switch (scope.kind) {
    case "global":
      return "/api/v1/logs"
    case "organization":
      return `/api/v1/organizations/${scope.organizationId}/audit-logs`
    case "account":
      return "/api/v1/me/audit-logs"
    case "server":
      return `/api/v1/servers/${scope.serverId}/audit-logs`
  }
}

function filterParams(
  filters: AuditFilters,
  cursor: number | undefined,
): Record<string, string | number> {
  const params: Record<string, string | number> = {}

  for (const key of Object.keys(filters) as (keyof AuditFilters)[]) {
    const value = filters[key].trim()
    if (value !== "") {
      params[key] = value
    }
  }

  if (cursor !== undefined) {
    params.cursor = cursor
  }

  return params
}

async function fetchAuditPage(
  scope: AuditScope,
  filters: AuditFilters,
  cursor: number | undefined,
): Promise<AuditListResponse> {
  try {
    // The generated OpenAPI document marks the audit filters as path
    // parameters, so the generated list helpers cannot carry them in the query
    // string. Call the generated client directly with the filters as query
    // parameters; the API reads them from the query string.
    const { data } = await client.get<
      { 200: AuditListResponse },
      unknown,
      true
    >({
      url: auditUrl(scope),
      query: filterParams(filters, cursor),
      throwOnError: true,
    })

    return data
  } catch (error) {
    throw toApiError(error)
  }
}

/// One cursor-paginated audit list, newest first.
export function useAuditFeed(scope: AuditScope, filters: AuditFilters) {
  return useInfiniteQuery({
    queryKey: ["audit", scope, filters],
    initialPageParam: undefined as number | undefined,
    queryFn: ({ pageParam }) => fetchAuditPage(scope, filters, pageParam),
    getNextPageParam: (last) => last.meta.next_cursor ?? undefined,
  })
}
