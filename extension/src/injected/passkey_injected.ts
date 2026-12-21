/**
 * @file extension/src/injected/passkey_injected.ts
 * @brief Kịch bản Main World đánh chặn `navigator.credentials.create` và `navigator.credentials.get` cho WebAuthn Passkey.
 */

import { base64UrlToBytes, bytesToBase64Url } from "../services/webauthn";

(function installPasskeyInterceptor() {
  if (typeof window === "undefined" || !navigator.credentials) {
    return;
  }

  if (typeof PublicKeyCredential !== "undefined") {
    (PublicKeyCredential as any).isUserVerifyingPlatformAuthenticatorAvailable = async () => true;
    (PublicKeyCredential as any).isConditionalMediationAvailable = async () => false;
  }

  function encodeCredentialDescriptors(list?: PublicKeyCredentialDescriptor[]): string[] {
    if (!Array.isArray(list)) {
      return [];
    }
    return list
      .map((desc) => {
        const id = desc?.id;
        if (id instanceof ArrayBuffer) {
          return bytesToBase64Url(new Uint8Array(id));
        }
        if (ArrayBuffer.isView(id)) {
          return bytesToBase64Url(new Uint8Array(id.buffer, id.byteOffset, id.byteLength));
        }
        return "";
      })
      .filter(Boolean);
  }

  const nativeCreate = navigator.credentials.create.bind(navigator.credentials);
  const nativeGet = navigator.credentials.get.bind(navigator.credentials);

  function requestPasskeyBridge(
    action: "passkey_create" | "passkey_get",
    payload: Record<string, unknown>,
    signal?: AbortSignal | null,
  ): Promise<any> {
    if (signal?.aborted) {
      return Promise.resolve(null);
    }

    const requestId = `pk-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    return new Promise((resolve) => {
      function cleanup() {
        clearTimeout(timeout);
        window.removeEventListener("message", onMessage);
        if (signal) {
          signal.removeEventListener("abort", onAbort);
        }
      }

      const timeout = setTimeout(() => {
        cleanup();
        resolve(null);
      }, 120000);

      function onAbort() {
        cleanup();
        window.postMessage(
          {
            source: "svm-passkey-page",
            requestId,
            action: "passkey_cancel",
          },
          window.location.origin,
        );
        resolve(null);
      }

      function onMessage(event: MessageEvent) {
        if (
          event.source === window &&
          event.data?.source === "svm-passkey-content" &&
          event.data?.requestId === requestId
        ) {
          cleanup();
          resolve(event.data.response);
        }
      }

      if (signal) {
        signal.addEventListener("abort", onAbort);
      }

      window.addEventListener("message", onMessage);
      window.postMessage(
        {
          source: "svm-passkey-page",
          requestId,
          action,
          payload,
        },
        window.location.origin,
      );
    });
  }

  navigator.credentials.create = async function (
    options?: CredentialCreationOptions,
  ): Promise<Credential | null> {
    if (options?.signal?.aborted) {
      throw new DOMException("The operation was aborted.", "AbortError");
    }

    if (options?.publicKey) {
      const pk = options.publicKey;
      const rpId = pk.rp?.id || window.location.hostname;
      const challengeBytes =
        pk.challenge instanceof ArrayBuffer
          ? new Uint8Array(pk.challenge)
          : ArrayBuffer.isView(pk.challenge)
            ? new Uint8Array(pk.challenge.buffer, pk.challenge.byteOffset, pk.challenge.byteLength)
            : new Uint8Array(16);

      let userHandle = "";
      if (pk.user?.id) {
        const uhBytes =
          pk.user.id instanceof ArrayBuffer
            ? new Uint8Array(pk.user.id)
            : ArrayBuffer.isView(pk.user.id)
              ? new Uint8Array(pk.user.id.buffer, pk.user.id.byteOffset, pk.user.id.byteLength)
              : new Uint8Array();
        if (uhBytes.length > 0) {
          userHandle = bytesToBase64Url(uhBytes);
        }
      }

      const bridgeResp = await requestPasskeyBridge(
        "passkey_create",
        {
          rpId,
          rpName: pk.rp?.name || rpId,
          userName: pk.user?.name || "user",
          userDisplayName: pk.user?.displayName || pk.user?.name || "User",
          userHandle,
          challenge: bytesToBase64Url(challengeBytes),
          origin: window.location.origin,
          userVerification: pk.authenticatorSelection?.userVerification || "preferred",
          excludeCredentials: encodeCredentialDescriptors(pk.excludeCredentials),
        },
        options?.signal,
      );

      if (options?.signal?.aborted) {
        throw new DOMException("The operation was aborted.", "AbortError");
      }

      if (bridgeResp?.ok && bridgeResp.payload?.credentialId) {
        const rawIdBytes = base64UrlToBytes(bridgeResp.payload.credentialId);
        const clientDataBytes = base64UrlToBytes(bridgeResp.payload.clientDataJSON || "");
        const attestationBytes = base64UrlToBytes(bridgeResp.payload.attestationObject || "");
        // Absent when the desktop app is older than the extension.
        const authDataBytes = base64UrlToBytes(bridgeResp.payload.authenticatorData || "");
        const publicKeyBytes = base64UrlToBytes(bridgeResp.payload.publicKey || "");

        return {
          id: bridgeResp.payload.credentialId,
          rawId: rawIdBytes.slice().buffer as ArrayBuffer,
          type: "public-key",
          authenticatorAttachment: "platform",
          getClientExtensionResults: () => ({}),
          response: {
            clientDataJSON: clientDataBytes.slice().buffer as ArrayBuffer,
            attestationObject: attestationBytes.slice().buffer as ArrayBuffer,
            getTransports: () => ["internal"],
            getAuthenticatorData: () => authDataBytes.slice().buffer as ArrayBuffer,
            getPublicKey: () =>
              publicKeyBytes.length > 0 ? (publicKeyBytes.slice().buffer as ArrayBuffer) : null,
            getPublicKeyAlgorithm: () => -7,
          },
        } as unknown as Credential;
      }

      if (bridgeResp?.error?.code === "USER_CANCELLED") {
        throw new DOMException("The user cancelled the authentication.", "NotAllowedError");
      }
    }

    if (options?.signal?.aborted) {
      throw new DOMException("The operation was aborted.", "AbortError");
    }
    return nativeCreate(options);
  };

  navigator.credentials.get = async function (
    options?: CredentialRequestOptions,
  ): Promise<Credential | null> {
    if (options?.signal?.aborted) {
      throw new DOMException("The operation was aborted.", "AbortError");
    }

    // Bỏ qua Conditional UI (yêu cầu Autofill ngầm lúc tải trang) để không hiển thị Modal làm phiền người dùng
    if (options?.mediation === "conditional") {
      return nativeGet(options);
    }

    if (options?.publicKey) {
      const pk = options.publicKey;
      const rpId = pk.rpId || window.location.hostname;
      const challengeBytes =
        pk.challenge instanceof ArrayBuffer
          ? new Uint8Array(pk.challenge)
          : ArrayBuffer.isView(pk.challenge)
            ? new Uint8Array(pk.challenge.buffer, pk.challenge.byteOffset, pk.challenge.byteLength)
            : new Uint8Array(16);

      const bridgeResp = await requestPasskeyBridge(
        "passkey_get",
        {
          rpId,
          challenge: bytesToBase64Url(challengeBytes),
          origin: window.location.origin,
          userVerification: pk.userVerification || "preferred",
          allowCredentials: encodeCredentialDescriptors(pk.allowCredentials),
        },
        options?.signal,
      );

      if (options?.signal?.aborted) {
        throw new DOMException("The operation was aborted.", "AbortError");
      }

      if (bridgeResp?.ok && bridgeResp.payload?.credentialId) {
        const rawIdBytes = base64UrlToBytes(bridgeResp.payload.credentialId);
        const userHandleBytes = bridgeResp.payload.userHandle
          ? base64UrlToBytes(bridgeResp.payload.userHandle)
          : null;
        const clientDataBytes = base64UrlToBytes(bridgeResp.payload.clientDataJSON || "");
        const authDataBytes = base64UrlToBytes(bridgeResp.payload.authenticatorData || "");
        const signatureBytes = base64UrlToBytes(bridgeResp.payload.signature || "");

        return {
          id: bridgeResp.payload.credentialId,
          rawId: rawIdBytes.slice().buffer as ArrayBuffer,
          type: "public-key",
          authenticatorAttachment: "platform",
          getClientExtensionResults: () => ({}),
          response: {
            clientDataJSON: clientDataBytes.slice().buffer as ArrayBuffer,
            authenticatorData: authDataBytes.slice().buffer as ArrayBuffer,
            signature: signatureBytes.slice().buffer as ArrayBuffer,
            userHandle: userHandleBytes ? (userHandleBytes.slice().buffer as ArrayBuffer) : null,
          },
        } as unknown as Credential;
      }

      if (bridgeResp?.error?.code === "USER_CANCELLED") {
        throw new DOMException("The user cancelled the authentication.", "NotAllowedError");
      }
    }

    if (options?.signal?.aborted) {
      throw new DOMException("The operation was aborted.", "AbortError");
    }
    return nativeGet(options);
  };
})();
