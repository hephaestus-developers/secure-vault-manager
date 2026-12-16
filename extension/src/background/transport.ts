/**
 * @file extension/src/background/transport.ts
 * @brief Bộ điều phối giao vận hợp nhất qua Native Messaging và bộ đệm trạng thái ngoại tuyến.
 */

import { BridgeRequest, BridgeResponse, extensionVersion } from "../services/protocol";
import { rememberPrefsFromStatus } from "../services/prefs";
import { NativeMessagingClient } from "./native_client";

/**
 * Sends requests to the desktop app over native messaging. The extension keeps
 * no copy of vault state: when the app cannot be reached, requests get an
 * offline answer instead.
 */
export class BridgeTransport {
  private readonly nativeClient = new NativeMessagingClient();

  public async dispatch<TPayload = Record<string, unknown>>(
    request: BridgeRequest<any>,
  ): Promise<BridgeResponse<TPayload>> {
    const nativeResp = await this.nativeClient.send<TPayload>(request);
    if (nativeResp) {
      if ((request.action === "get_vault_status" || request.action === "ping") && nativeResp.ok) {
        // The app reports its language and theme here; the extension follows.
        void rememberPrefsFromStatus(nativeResp.payload);
      }
      return nativeResp;
    }
    return offlineResponse(request) as BridgeResponse<TPayload>;
  }
}

/** The answer when the desktop app is not running or does not respond. */
function offlineResponse(request: BridgeRequest<any>): BridgeResponse<any> {
  switch (request.action) {
    case "ping":
    case "get_vault_status":
      return {
        requestId: request.requestId,
        type: "vault_status",
        ok: true,
        payload: {
          unlocked: false,
          desktopRunning: false,
          configured: false,
          version: extensionVersion(),
          bridgeListening: false,
        },
      };

    case "get_credentials":
    case "fill_credential":
    case "save_credential":
    case "get_totp":
      return {
        requestId: request.requestId,
        type: "error",
        ok: false,
        error: {
          code: "VAULT_LOCKED",
          message: "Vault is locked or Desktop App is not connected.",
        },
      };

    default:
      return {
        requestId: request.requestId,
        type: "error",
        ok: false,
        error: {
          code: "DESKTOP_DISCONNECTED",
          message: "Desktop App is not running or not responding.",
        },
      };
  }
}
