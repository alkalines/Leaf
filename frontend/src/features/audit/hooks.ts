//! Audit ledger queries: server-side filters, search, and page-numbered pages.
//!
//! The four audit views share this helper: the global administrator feed,
//! one organization's membership-scoped log, the caller's own activity, and
//! one server's audit feed.

import type { AuditEntryView, AuditListResponse } from "@/client"
import { client } from "@/client/client.gen"
import type { Page, PageRequest } from "@/features/admin/query"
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

function filterParams(filters: AuditFilters): Record<string, string> {
  const params: Record<string, string> = {}

  for (const key of Object.keys(filters) as (keyof AuditFilters)[]) {
    const value = filters[key].trim()
    if (value !== "") {
      params[key] = value
    }
  }

  return params
}

/// One page of the audit ledger, newest first.
export async function fetchAuditPage(
  scope: AuditScope,
  filters: AuditFilters,
  request: PageRequest,
): Promise<Page<AuditEntryView>> {
  const search = request.search?.trim()
  const searchParam: Record<string, string> = search ? { search } : {}
  const cursorLimit = Math.min(request.perPage, 100)
  const first = await requestAuditPage(scope, filters, {
    page: request.page,
    per_page: request.perPage,
    limit: cursorLimit,
    ...searchParam,
  })

  if (first.meta.total != null) {
    return {
      data: first.data,
      meta: {
        page: request.page,
        per_page: request.perPage,
        total: first.meta.total,
      },
    }
  }

  // Cursor-only audit endpoints do not return a total; walk from the first
  // cursor until the requested page is filled so page controls still work.
  const entries = [...first.data]
  let nextCursor = first.meta.next_cursor ?? undefined
  const target = request.page * request.perPage
  while (entries.length < target && nextCursor !== undefined) {
    const current = await requestAuditPage(scope, filters, {
      limit: cursorLimit,
      cursor: nextCursor,
      ...searchParam,
    })
    entries.push(...current.data)
    nextCursor = current.meta.next_cursor ?? undefined
  }

  const start = (request.page - 1) * request.perPage
  const end = start + request.perPage
  return {
    data: entries.slice(start, end),
    meta: {
      page: request.page,
      per_page: request.perPage,
      total: entries.length + (nextCursor !== undefined ? 1 : 0),
    },
  }
}

async function requestAuditPage(
  scope: AuditScope,
  filters: AuditFilters,
  extra: Record<string, string | number>,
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
      query: { ...filterParams(filters), ...extra },
      throwOnError: true,
    })

    return data
  } catch (error) {
    throw toApiError(error)
  }
}
