//! Session-scoped storage for the opaque two-factor challenge token.
//!
//! Only the token returned by `POST /sessions` lives here; it is cleared once
//! verification succeeds or the user returns to sign-in.

const CHALLENGE_TOKEN_KEY = "panel.two-factor-token"

/// Store the challenge token returned by a 202 login response.
export function storeChallengeToken(token: string) {
  try {
    sessionStorage.setItem(CHALLENGE_TOKEN_KEY, token)
  } catch {
    // Storage unavailable: the challenge screen asks for sign-in again.
  }
}

/// Read the pending challenge token, if any.
export function readChallengeToken(): string | null {
  try {
    return sessionStorage.getItem(CHALLENGE_TOKEN_KEY)
  } catch {
    return null
  }
}

/// Drop the pending challenge token.
export function clearChallengeToken() {
  try {
    sessionStorage.removeItem(CHALLENGE_TOKEN_KEY)
  } catch {
    // Nothing to clear when storage is unavailable.
  }
}
