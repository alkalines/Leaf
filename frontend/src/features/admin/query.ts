//! Paged list queries for the administration tables.
//!
//! Each screen passes the path of its own resource endpoint; the helper adds the
//! page, page size, and search parameters and reads the page metadata the API
//! returns. There is no shared query endpoint: the endpoint, its filters, and
//! its permission checks stay with the resource.

import type { PageMeta } from "@/client"
import { client } from "@/client/client.gen"
import { toApiError } from "@/lib/api"

/// One page of a list response.
export type Page<T> = {
  data: T[]
  meta: PageMeta
}

/// The filter operators a table may ask an endpoint for.
export type FilterOperator =
  "eq" | "ne" | "contains" | "starts_with" | "gt" | "gte" | "lt" | "lte"

/// One validated filter rule a table sends to its endpoint.
export type FilterRule = {
  field: string
  op: FilterOperator
  value: string
}

/// A group of filter rules combined with one combinator.
export type FilterGroup = {
  combinator: "and" | "or"
  rules: FilterRule[]
}

/// The page, search, and structured filter a table asks its endpoint for.
export type PageRequest = {
  page: number
  perPage: number
  search?: string
  filter?: FilterGroup
}

/// A page request with the resource's own string filters.
export type PageParams = PageRequest & {
  filters?: Record<string, string>
}

function valueAtPath(item: unknown, path: string): unknown {
  return path.split(".").reduce<unknown>((current, part) => {
    if (current && typeof current === "object" && part in current) {
      return (current as Record<string, unknown>)[part]
    }

    return undefined
  }, item)
}

function matchesRuleValue(value: unknown, rule: FilterRule): boolean {
  if (value === null || value === undefined) {
    return false
  }
  if (Array.isArray(value)) {
    return value.some((entry) => matchesRuleValue(entry, rule))
  }
  if (typeof value === "object") {
    return Object.values(value as Record<string, unknown>).some((entry) =>
      matchesRuleValue(entry, rule),
    )
  }

  const actual = String(value).toLowerCase()
  const expected = rule.value.toLowerCase()
  switch (rule.op) {
    case "eq":
      return actual === expected
    case "ne":
      return actual !== expected
    case "contains":
      return actual.includes(expected)
    case "starts_with":
      return actual.startsWith(expected)
    case "gt":
      return actual > expected
    case "gte":
      return actual >= expected
    case "lt":
      return actual < expected
    case "lte":
      return actual <= expected
  }
}

/// Narrow an already-authorized list with a structured filter.
export function filterItems<T>(items: T[], filter?: FilterGroup): T[] {
  if (!filter || filter.rules.length === 0) {
    return items
  }

  return items.filter((item) => {
    const results = filter.rules.map((rule) =>
      matchesRuleValue(valueAtPath(item, rule.field), rule),
    )

    return filter.combinator === "and"
      ? results.every(Boolean)
      : results.some(Boolean)
  })
}

function buildQuery(params: PageParams, includePage: boolean) {
  const query: Record<string, string | number> = {}

  if (includePage) {
    query.page = params.page
    query.per_page = params.perPage
  }

  const search = params.search?.trim()
  if (search) {
    query.search = search
  }

  if (params.filter && params.filter.rules.length > 0) {
    query.filter = JSON.stringify(params.filter)
  }

  for (const [key, value] of Object.entries(params.filters ?? {})) {
    const trimmed = value.trim()
    if (trimmed !== "") {
      query[key] = trimmed
    }
  }

  return query
}

/// Read one page from a dedicated list endpoint.
export async function fetchPage<T>(
  path: string,
  params: PageParams,
): Promise<Page<T>> {
  try {
    const { data } = await client.get<{ 200: Page<T> }, unknown, true>({
      url: path,
      query: buildQuery(params, true),
      throwOnError: true,
    })

    return data
  } catch (error) {
    throw toApiError(error)
  }
}

/// Slice an already-authorized list into one client-paged page, applying the
/// structured filter and the search label before the offset.
export function clientPage<T>(
  items: T[],
  request: PageRequest,
  searchLabel: (item: T) => string,
): Page<T> {
  const filtered = filterItems(items, request.filter)
  const term = request.search?.trim().toLowerCase() ?? ""
  const matching =
    term === ""
      ? filtered
      : filtered.filter((item) =>
          searchLabel(item).toLowerCase().includes(term),
        )
  const start = (request.page - 1) * request.perPage

  return {
    data: matching.slice(start, start + request.perPage),
    meta: {
      page: request.page,
      per_page: request.perPage,
      total: matching.length,
    },
  }
}

/// Read every page of a dedicated list endpoint.
export async function fetchAllPages<T>(
  path: string,
  params: Omit<PageParams, "page">,
): Promise<T[]> {
  const first = await fetchPage<T>(path, { ...params, page: 1 })
  const items = [...first.data]
  const pageSize =
    first.meta.per_page > 0 ? first.meta.per_page : params.perPage
  const pages = Math.ceil(first.meta.total / pageSize)

  for (let page = 2; page <= pages; page += 1) {
    const next = await fetchPage<T>(path, { ...params, page })
    items.push(...next.data)
  }

  return items
}

/// Adapt a dedicated endpoint that returns the full list into one client-paged
/// slice, for small resources the API does not page yet.
export async function fetchArrayPage<T>(
  path: string,
  params: PageParams,
  label: (item: T) => string,
): Promise<Page<T>> {
  let items: T[]
  try {
    const { data } = await client.get<{ 200: T[] }, unknown, true>({
      url: path,
      query: buildQuery(params, false),
      throwOnError: true,
    })
    items = data ?? []
  } catch (error) {
    throw toApiError(error)
  }

  return clientPage(items, params, label)
}
