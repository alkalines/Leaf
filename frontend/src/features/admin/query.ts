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

/// The page and search a table asks its endpoint for.
export type PageRequest = {
  page: number
  perPage: number
  search?: string
}

/// A page request with the resource's own string filters.
export type PageParams = PageRequest & {
  filters?: Record<string, string>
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

  const term = params.search?.trim().toLowerCase()
  const matching = term
    ? items.filter((item) => label(item).toLowerCase().includes(term))
    : items
  const start = (params.page - 1) * params.perPage

  return {
    data: matching.slice(start, start + params.perPage),
    meta: {
      page: params.page,
      per_page: params.perPage,
      total: matching.length,
    },
  }
}
