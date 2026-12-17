import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import {
  beginTwoFactor,
  changePassword,
  confirmTwoFactor,
  disableTwoFactor,
  getMe,
  logout,
  registerUser,
  secureLogin,
  updateMe,
} from "@/client"
import { ApiError, keys, toApiError } from "@/lib/api"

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
    mutationFn: async (input: { email: string; password: string }) => {
      const { data } = await registerUser({
        body: { email: input.email, password: input.password },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })
}

/// Log in and refresh the session the layout reads.
///
/// Uses the secure endpoint so email second factors, directory login, and
/// login throttling apply. A result of `email_code_required` means the panel
/// mailed a code and the form asks for it before the session opens.
export function useLogin() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: {
      email: string
      password: string
      totpCode?: string
      emailCode?: string
    }) => {
      const { data } = await secureLogin({
        body: {
          email: input.email,
          password: input.password,
          totp_code: input.totpCode,
          email_code: input.emailCode,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      if (data.status === "authenticated") {
        void queryClient.invalidateQueries({ queryKey: keys.me })
      }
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
    },
  })
}

/// Change the current account's email.
export function useUpdateMe() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (email: string) => {
      const { data } = await updateMe({
        body: { email },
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

/// Confirm activation with a code from the authenticator app.
export function useConfirmTwoFactor() {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (code: string) => {
      await confirmTwoFactor({ body: { code }, throwOnError: true })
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

/// The message a form shows for a failure, naming the field the API blamed.
export function errorMessage(error: unknown): string {
  const apiError = error instanceof ApiError ? error : toApiError(error)

  return apiError.message
}
