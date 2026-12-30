# HGhub iOS 1.2.12 candidate – current published API protocol

## Root cause
- Real-device 1.2.11 showed a verified embedded WARP exit and HTTP 200 homepage but HTTP 503 content API.
- The installed Mac application was tested directly and returned JSON API 200. Its actual executable contains the current dx150-edge-v1 protocol marker even though its displayed version and the repository release were 1.2.8.
- An anonymous diagnostic request to the retired plaintext gateway using the same active Mac WARP connection returned HTTP 503 with "接口已停用". The public client homepage advertises the encrypted API route table, and the open-source community's current client documents retirement of the legacy entry.
- Source reference: Czerror/HGhub MIT-licensed code at revision 3a4c27f6eafd6ea066cc9fdbc6ec0e26eb520404, docs/API.md and src-tauri/src/edge.rs. License attribution included. The iOS adapter implements the site's announced same-origin authenticated-encryption protocol directly without replacing the app's original UI or local data model.

## Compatibility and security
- Only the two existing fixed HTTPS origins are supported by the encrypted adapter. Calls use only advertised route scopes; no alternate hidden routes, plaintext legacy fallback, credential bypass, or new payment/account permissions.
- Normal TLS validation, the existing app-local WARP choice and native network client are unchanged. A new ephemeral key is established with the public protocol, and request and response keys are separated; monotonically increasing nonces per session, serialized calls and dropping the session on a failed response prevent replay. No authenticated write request is automatically retried.
- Responses are bounded and decrypted only after successful authentication, and diagnostics record only stage, protocol, gateway, response status/format, never credentials, IP, raw headers or raw response content.
- Existing Mac app, its installed binary, the original main branch and 1.2.11 release are unchanged.

## Acceptance checks
- Three protocol unit tests pass (published-route allowlist, redacted errors, unique sequence nonces).
- Live host compatibility probe using the exact new Rust adapter and the existing Mac app-local WARP connection: successful handshake and authenticated response, gateway CloudFront, outer and inner HTTP 200, valid anonymous list JSON shape. No response content or user token was stored or printed.
- This is a real protocol check, not a physical iPhone runtime check; the iOS IPA must still be tested on-device.

Build checks: five embedded transport tests plus three encrypted-protocol tests passed; local frontend loading fixture passed. Real-device ARM64 Go archive, Rust release, and Xcode 27.1 link succeeded; bundle ID com.hghub.huangguo and version 1.2.12 verified; no legacy /api/edge/request string or development frontend URL remained in the iOS executable. IPA archive integrity checked and Mac executable hash unchanged. SHA-256 f13e178ff564ea08b2f05c0100f9a06bc957ca1e2fb0baba506072b5e73bd38f.
