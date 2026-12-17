//! Browser WebAuthn registration over the panel's passkey endpoints.
//!
//! The panel hands out the ceremony options as `challenge_json` and expects the
//! browser credential JSON back. Base64url values travel as strings on both
//! sides so the browser code only converts the binary fields WebAuthn requires.

import { finishPasskeyRegistration, startPasskeyRegistration } from "@/client"
import { toApiError } from "@/lib/api"

type Challenge = {
  challenge_id: string
  challenge_json: string
}

type Descriptor = {
  id: string
  type: string
  transports?: string[]
}

type CreationOptions = {
  rp: { id?: string; name: string }
  user: { id: string; name: string; displayName: string }
  challenge: string
  pubKeyCredParams: Array<{ alg: number; type: string }>
  timeout?: number
  excludeCredentials?: Descriptor[]
  authenticatorSelection?: Record<string, unknown>
  attestation?: string
  extensions?: Record<string, unknown>
}

function fromBase64Url(value: string): Uint8Array<ArrayBuffer> {
  const base64 = value.replaceAll("-", "+").replaceAll("_", "/")
  const padded = base64.padEnd(Math.ceil(base64.length / 4) * 4, "=")
  const binary = atob(padded)
  const bytes = new Uint8Array(new ArrayBuffer(binary.length))
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index)
  }
  return bytes
}

function toBase64Url(value: ArrayBuffer): string {
  const bytes = new Uint8Array(value)
  let binary = ""
  for (const byte of bytes) binary += String.fromCharCode(byte)
  return btoa(binary)
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(/=+$/u, "")
}

function toDescriptor(descriptor: Descriptor): PublicKeyCredentialDescriptor {
  return {
    id: fromBase64Url(descriptor.id),
    type: descriptor.type as PublicKeyCredentialType,
    ...(descriptor.transports
      ? { transports: descriptor.transports as AuthenticatorTransport[] }
      : {}),
  }
}

/// Run the browser registration ceremony and return the stored passkey.
export async function registerPasskey(name: string) {
  if (typeof navigator === "undefined" || !navigator.credentials) {
    throw new Error("This browser does not support passkeys.")
  }

  let challenge: Challenge
  try {
    const { data } = await startPasskeyRegistration({
      body: { name },
      throwOnError: true,
    })
    // The generated client reuses the login ChallengeView name here, while
    // the passkey endpoints answer challenge_id and challenge_json.
    challenge = data as unknown as Challenge
  } catch (error) {
    throw toApiError(error)
  }

  const options = JSON.parse(challenge.challenge_json) as CreationOptions
  const publicKey: PublicKeyCredentialCreationOptions = {
    rp: options.rp,
    user: {
      ...options.user,
      id: fromBase64Url(options.user.id),
    },
    challenge: fromBase64Url(options.challenge),
    pubKeyCredParams: options.pubKeyCredParams.map((param) => ({
      alg: param.alg,
      type: param.type as PublicKeyCredentialType,
    })),
    ...(options.timeout ? { timeout: options.timeout } : {}),
    ...(options.excludeCredentials
      ? { excludeCredentials: options.excludeCredentials.map(toDescriptor) }
      : {}),
    ...(options.authenticatorSelection
      ? {
          authenticatorSelection:
            options.authenticatorSelection as AuthenticatorSelectionCriteria,
        }
      : {}),
    ...(options.attestation
      ? { attestation: options.attestation as AttestationConveyancePreference }
      : {}),
    ...(options.extensions ? { extensions: options.extensions } : {}),
  }

  const credential = await navigator.credentials.create({ publicKey })
  if (!(credential instanceof PublicKeyCredential)) {
    throw new Error("Passkey registration was cancelled.")
  }
  const response = credential.response
  if (!(response instanceof AuthenticatorAttestationResponse)) {
    throw new Error("The browser returned an unexpected credential.")
  }

  try {
    const { data } = await finishPasskeyRegistration({
      body: {
        challenge_id: challenge.challenge_id,
        name,
        response: {
          id: credential.id,
          rawId: toBase64Url(credential.rawId),
          type: credential.type,
          response: {
            clientDataJSON: toBase64Url(response.clientDataJSON),
            attestationObject: toBase64Url(response.attestationObject),
            transports: response.getTransports?.() ?? [],
          },
          clientExtensionResults: credential.getClientExtensionResults(),
        },
      },
      throwOnError: true,
    })
    return data
  } catch (error) {
    throw toApiError(error)
  }
}
