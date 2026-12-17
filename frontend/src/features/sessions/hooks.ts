//! Panel-native authentication and session hooks.
//!
//! Every hook talks to the generated `/api/v1` client directly. The panel
//! session is `GET /users/me`; login either starts a session or returns a
//! two-factor challenge that `useVerifyLogin` completes.

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import {
  beginTwoFactor,
  type ChallengeView,
  changeEmail,
  changePassword,
  changeUsername,
  completePasswordReset,
  confirmTwoFactor,
  type DeviceSessionView,
  disableEmailTwoFactor,
  disableTwoFactor,
  enableEmailTwoFactor,
  getMe,
  listSessions,
  login,
  logout,
  regenerateRecoveryCodes,
  registerUser,
  renameSession,
  requestEmailVerification,
  requestPasswordReset,
  revokeOtherSessions,
  revokeSession,
  type SessionView,
  type UserView,
  updateMe,
  verifyEmail,
  verifyLogin,
} from "@/client"
import { ApiError, keys, toApiError } from "@/lib/api"

/// The account behind the current session, as `GET /users/me` returns it.
export type PanelSession = SessionView

/// One account as the panel renders it.
export type PanelUser = UserView

/// A two-factor challenge that must be completed before a session exists.
export type PanelChallenge = ChallengeView

/// One tracked device session.
export type DeviceSession = DeviceSessionView

/// Device-session query key, separate from the current-session key.
const sessionsKey = ["sessions"] as const

/// Whether a login response is a two-factor challenge rather than a session.
export function isChallengeView(
  response: PanelSession | PanelChallenge,
): response is PanelChallenge {
  return "methods" in response && "token" in response
}

/// The account behind the current session, or `null` when nobody is logged in.
///
/// A `401` is not an error here: it is the answer "no session", which the route
/// guard reads to decide whether to render the authenticated layout.
export function useSession() {
  return useQuery({
    queryKey: keys.me,
    queryFn: async () => {
      try {
        const { data } = await getMe({ throwOnError: true })

        return data
      } catch (error) {
        const apiError = toApiError(error)

        if (apiError.isUnauthenticated) {
          return null
        }

        throw apiError
      }
    },
  })
}

/// Register an account. The first account of a fresh panel administers it.
export function useRegister() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: {
      email: string
      password: string
      username?: string
      displayName?: string
      captchaResponse?: string
    }) => {
      const { data } = await registerUser({
        body: {
          email: input.email,
          password: input.password,
          username: input.username,
          display_name: input.displayName,
          captcha_response: input.captchaResponse,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })
}

/// Log in with an email or username.
///
/// Resolves with a [`PanelSession`] when the account has no second factor, or
/// a [`PanelChallenge`] that must be passed to [`useVerifyLogin`].
export function useLogin() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: {
      identifier: string
      password: string
      rememberMe?: boolean
      captchaResponse?: string
    }) => {
      const { data } = await login({
        body: {
          identifier: input.identifier,
          password: input.password,
          remember_me: input.rememberMe,
          captcha_response: input.captchaResponse,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      if (!isChallengeView(data)) {
        void queryClient.invalidateQueries({ queryKey: keys.me })
      }
    },
  })
}

/// Complete a two-factor login challenge and start the session.
export function useVerifyLogin() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: { token: string; code: string }) => {
      const { data } = await verifyLogin({
        body: { token: input.token, code: input.code },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Log out and drop the cached session.
export function useLogout() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async () => {
      await logout({ throwOnError: true })
    },
    onSuccess: () => {
      queryClient.removeQueries({ queryKey: keys.me })
      queryClient.removeQueries({ queryKey: sessionsKey })
    },
  })
}

/// Request a password-reset link. The panel answers uniformly for unknown
/// addresses, so the screen always reports that mail was sent.
export function useRequestPasswordReset() {
  return useMutation({
    mutationFn: async (email: string) => {
      await requestPasswordReset({
        body: { email },
        throwOnError: true,
      })
    },
  })
}

/// Complete a password reset with the token from the emailed link.
export function useResetPassword() {
  return useMutation({
    mutationFn: async (input: { token: string; newPassword: string }) => {
      await completePasswordReset({
        body: { token: input.token, new_password: input.newPassword },
        throwOnError: true,
      })
    },
  })
}

/// Verify an email address with the token from the emailed link.
export function useVerifyEmail() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (token: string) => {
      await verifyEmail({
        body: { token },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Send a fresh verification link to the current address.
export function useSendVerificationEmail() {
  return useMutation({
    mutationFn: async () => {
      await requestEmailVerification({ throwOnError: true })
    },
  })
}

/// Change the current account's profile preferences.
export function useUpdateMe() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: {
      displayName?: string | null
      avatar?: string | null
      appearance?: string | null
      language?: string | null
      timezone?: string | null
      customization?: unknown
    }) => {
      const { data } = await updateMe({
        body: {
          display_name: input.displayName,
          avatar: input.avatar,
          appearance: input.appearance,
          language: input.language,
          timezone: input.timezone,
          customization: input.customization,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Change the current account's email. The panel requires the current
/// password for this operation.
export function useChangeEmail() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: {
      newEmail: string
      currentPassword: string
    }) => {
      const { data } = await changeEmail({
        body: {
          new_email: input.newEmail,
          current_password: input.currentPassword,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Change the current account's username. The panel requires the current
/// password for this operation.
export function useChangeUsername() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: {
      username: string
      currentPassword: string
    }) => {
      const { data } = await changeUsername({
        body: {
          username: input.username,
          current_password: input.currentPassword,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Change the current account's password.
export function useChangePassword() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: {
      currentPassword: string
      newPassword: string
    }) => {
      await changePassword({
        body: {
          current_password: input.currentPassword,
          new_password: input.newPassword,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: sessionsKey })
    },
  })
}

/// The caller's tracked device sessions.
export function useDeviceSessions() {
  return useQuery({
    queryKey: sessionsKey,
    queryFn: async () => {
      const { data } = await listSessions({ throwOnError: true })

      return data.data
    },
  })
}

/// Rename one of the caller's device sessions.
export function useRenameSession() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: { id: string; name: string }) => {
      const { data } = await renameSession({
        path: { id: input.id },
        body: { name: input.name },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: sessionsKey })
    },
  })
}

/// Revoke one of the caller's device sessions.
export function useRevokeSession() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (id: string) => {
      await revokeSession({
        path: { id },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: sessionsKey })
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Revoke every other device session of the caller.
export function useRevokeOtherSessions() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async () => {
      await revokeOtherSessions({ throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: sessionsKey })
    },
  })
}

/// Start 2FA activation, which returns the secret and its `otpauth` URI.
export function useBeginTwoFactor() {
  return useMutation({
    mutationFn: async () => {
      const { data } = await beginTwoFactor({ throwOnError: true })

      return data
    },
  })
}

/// Confirm activation with a code from the authenticator app, returning the
/// recovery codes once.
export function useConfirmTwoFactor() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (code: string) => {
      const { data } = await confirmTwoFactor({
        body: { code },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Turn 2FA off, which also needs a code.
export function useDisableTwoFactor() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (code: string) => {
      await disableTwoFactor({ body: { code }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Enable the emailed-code second factor.
export function useEnableEmailTwoFactor() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async () => {
      await enableEmailTwoFactor({ throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Disable the emailed-code second factor.
export function useDisableEmailTwoFactor() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (code: string) => {
      await disableEmailTwoFactor({ body: { code }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.me })
    },
  })
}

/// Replace the recovery codes, returning the new plaintext codes once.
export function useRegenerateRecoveryCodes() {
  return useMutation({
    mutationFn: async (code: string) => {
      const { data } = await regenerateRecoveryCodes({
        body: { code },
        throwOnError: true,
      })

      return data
    },
  })
}

/// The message a form shows for a failure, naming the field the API blamed.
export function errorMessage(error: unknown): string {
  const apiError = error instanceof ApiError ? error : toApiError(error)

  return apiError.message
}
