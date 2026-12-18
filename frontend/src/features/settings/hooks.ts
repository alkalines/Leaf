//! Panel-native queries and mutations for account settings and organizations.
//!
//! Every hook talks to the generated `/api/v1` client directly. The session
//! and device hooks live in `features/sessions/hooks`; this module owns the
//! settings and organization surface those screens render.

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import {
  acceptInvitation,
  type CreateApiKey,
  clearActiveOrganization,
  createApiKey,
  createOrganization,
  createOrganizationApiKey,
  createSsoProvider,
  deleteOrganization,
  deleteSsoProvider,
  getActiveOrganization,
  inviteOrganizationMember,
  linkIdentity,
  listApiKeys,
  listLinkedIdentities,
  listMyInvitations,
  listOrganizationApiKeys,
  listOrganizationInvitations,
  listOrganizationMembers,
  listOrganizations,
  listPasskeys,
  listSsoProviders,
  type MemberRoleUpdate,
  type NewOrganization,
  type OrganizationUpdate,
  type ProviderRequest,
  rejectInvitation,
  removeOrganizationMember,
  removePasskey,
  revokeApiKey,
  setActiveOrganization,
  unlinkIdentity,
  updateOrganization,
  updateOrganizationMember,
} from "@/client"

const keys = {
  organizations: ["organizations"] as const,
  activeOrganization: ["organizations", "active"] as const,
  members: (id: string) => ["organizations", id, "members"] as const,
  invitations: (id: string) => ["organizations", id, "invitations"] as const,
  myInvitations: ["invitations"] as const,
  apiKeys: (organizationId?: string) =>
    organizationId
      ? (["organizations", organizationId, "api-keys"] as const)
      : (["api-keys"] as const),
  passkeys: ["passkeys"] as const,
  linkedIdentities: ["sso", "identities"] as const,
  ssoProviders: ["sso", "providers"] as const,
}

/// The organizations the caller belongs to.
export function useOrganizations() {
  return useQuery({
    queryKey: keys.organizations,
    queryFn: async () => {
      const { data } = await listOrganizations({ throwOnError: true })

      return data.data
    },
  })
}

/// The caller's persisted active organization, when one is selected.
export function useActiveOrganization() {
  return useQuery({
    queryKey: keys.activeOrganization,
    queryFn: async () => {
      const { data } = await getActiveOrganization({ throwOnError: true })

      return data.organization_id ?? null
    },
  })
}

/// Create an organization; the creator becomes its owner.
export function useCreateOrganization() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: NewOrganization) => {
      const { data } = await createOrganization({
        body: input,
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.organizations })
    },
  })
}

/// Update an organization's name, slug, or logo.
export function useUpdateOrganization() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: { id: string; body: OrganizationUpdate }) => {
      const { data } = await updateOrganization({
        path: { id: input.id },
        body: input.body,
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      void queryClient.invalidateQueries({ queryKey: keys.organizations })
      void queryClient.invalidateQueries({
        queryKey: keys.members(data.id),
      })
    },
  })
}

/// Delete an organization.
export function useDeleteOrganization() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (id: string) => {
      await deleteOrganization({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.organizations })
      void queryClient.invalidateQueries({
        queryKey: keys.activeOrganization,
      })
    },
  })
}

/// Select the active organization for the caller.
export function useSetActiveOrganization() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (organizationId: string) => {
      await setActiveOrganization({
        body: { organization_id: organizationId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: keys.activeOrganization,
      })
    },
  })
}

/// Clear the active organization, returning to the personal account.
export function useClearActiveOrganization() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async () => {
      await clearActiveOrganization({ throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: keys.activeOrganization,
      })
    },
  })
}

/// The members of an organization.
export function useOrganizationMembers(organizationId?: string) {
  return useQuery({
    queryKey: keys.members(organizationId ?? ""),
    enabled: Boolean(organizationId),
    queryFn: async () => {
      const { data } = await listOrganizationMembers({
        path: { id: organizationId ?? "" },
        throwOnError: true,
      })

      return data.data
    },
  })
}

/// Invite an email address to an organization.
export function useInviteOrganizationMember(organizationId?: string) {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: { email: string; role: string }) => {
      const { data } = await inviteOrganizationMember({
        path: { id: organizationId ?? "" },
        body: input,
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      if (!organizationId) return
      void queryClient.invalidateQueries({
        queryKey: keys.invitations(organizationId),
      })
    },
  })
}

/// The pending invitations of an organization.
export function useOrganizationInvitations(organizationId?: string) {
  return useQuery({
    queryKey: keys.invitations(organizationId ?? ""),
    enabled: Boolean(organizationId),
    queryFn: async () => {
      const { data } = await listOrganizationInvitations({
        path: { id: organizationId ?? "" },
        throwOnError: true,
      })

      return data.data
    },
  })
}

/// Change a member's role.
export function useUpdateOrganizationMember(organizationId?: string) {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: { userId: string; body: MemberRoleUpdate }) => {
      await updateOrganizationMember({
        path: { id: organizationId ?? "", user_id: input.userId },
        body: input.body,
        throwOnError: true,
      })
    },
    onSuccess: () => {
      if (!organizationId) return
      void queryClient.invalidateQueries({
        queryKey: keys.members(organizationId),
      })
    },
  })
}

/// Remove a member from an organization.
export function useRemoveOrganizationMember(organizationId?: string) {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (userId: string) => {
      await removeOrganizationMember({
        path: { id: organizationId ?? "", user_id: userId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      if (!organizationId) return
      void queryClient.invalidateQueries({
        queryKey: keys.members(organizationId),
      })
    },
  })
}

/// Invitations addressed to the caller's email.
export function useMyInvitations() {
  return useQuery({
    queryKey: keys.myInvitations,
    queryFn: async () => {
      const { data } = await listMyInvitations({ throwOnError: true })

      return data.data
    },
  })
}

/// Accept an invitation addressed to the caller.
export function useAcceptInvitation() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (id: string) => {
      await acceptInvitation({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.myInvitations })
      void queryClient.invalidateQueries({ queryKey: keys.organizations })
    },
  })
}

/// Reject an invitation addressed to the caller.
export function useRejectInvitation() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (id: string) => {
      await rejectInvitation({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.myInvitations })
    },
  })
}

/// Personal API keys, or an organization's keys when `organizationId` is set.
export function useApiKeys(organizationId?: string) {
  return useQuery({
    queryKey: keys.apiKeys(organizationId),
    queryFn: async () => {
      const { data } = organizationId
        ? await listOrganizationApiKeys({
            path: { id: organizationId },
            throwOnError: true,
          })
        : await listApiKeys({ throwOnError: true })

      return data.data
    },
  })
}

/// Create a personal or organization-owned API key.
export function useCreateApiKey(organizationId?: string) {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: CreateApiKey) => {
      const { data } = organizationId
        ? await createOrganizationApiKey({
            path: { id: organizationId },
            body: input,
            throwOnError: true,
          })
        : await createApiKey({
            body: input,
            throwOnError: true,
          })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: keys.apiKeys(organizationId),
      })
    },
  })
}

/// Revoke an API key.
export function useRevokeApiKey(organizationId?: string) {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (id: string) => {
      await revokeApiKey({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: keys.apiKeys(organizationId),
      })
    },
  })
}

/// The caller's registered passkeys.
export function usePasskeys() {
  return useQuery({
    queryKey: keys.passkeys,
    queryFn: async () => {
      const { data } = await listPasskeys({ throwOnError: true })

      return data?.data ?? []
    },
  })
}

/// Remove a passkey.
export function useRemovePasskey() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (id: string) => {
      await removePasskey({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.passkeys })
    },
  })
}

/// The caller's linked external identities.
export function useLinkedIdentities() {
  return useQuery({
    queryKey: keys.linkedIdentities,
    queryFn: async () => {
      const { data } = await listLinkedIdentities({ throwOnError: true })

      return data?.data ?? []
    },
  })
}

/// Link an external identity to the caller's account.
export function useLinkIdentity() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: {
      provider_id: string
      subject: string
      email?: string
    }) => {
      const { data } = await linkIdentity({
        body: input,
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.linkedIdentities })
    },
  })
}

/// Unlink an external identity from the caller's account.
export function useUnlinkIdentity() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (subject: string) => {
      await unlinkIdentity({
        path: { subject },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.linkedIdentities })
    },
  })
}

/// Every SSO provider configuration the caller may read.
export function useSsoProviders() {
  return useQuery({
    queryKey: keys.ssoProviders,
    queryFn: async () => {
      const { data } = await listSsoProviders({ throwOnError: true })

      return data.data
    },
  })
}

/// Create an organization-scoped SSO provider configuration.
export function useCreateSsoProvider() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: ProviderRequest) => {
      const { data } = await createSsoProvider({
        body: input,
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.ssoProviders })
    },
  })
}

/// Remove an SSO provider configuration.
export function useDeleteSsoProvider() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (id: string) => {
      await deleteSsoProvider({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.ssoProviders })
    },
  })
}
