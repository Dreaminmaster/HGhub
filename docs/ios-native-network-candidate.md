# HGhub iOS 1.2.10 candidate

This is an iOS-only candidate derived from the 1.2.9 branch. The released Mac app and main branch are unchanged. Same app identifier: com.hghub.huangguo.

- Reuses the pinned MIT-licensed usque MASQUE core (6aa03fc97d12848dce34eedbd187fb1077b5d1ea) as an ARM64 static library, not a subprocess or VPN profile.
- User must accept Cloudflare terms before first registration. Credentials are in a separate app-owned 0700 directory, 0600 files; no original data or certificates are migrated, overwritten or exported. No account changes during build.
- Proxy listener is localhost-only on an ephemeral port and uses per-session random authentication. Requests use the userspace network stack only. No silent direct fallback in the selected WARP mode, no unknown sources or changes to service entitlements.
- The initial connection tries QUIC, then HTTP/2 TCP; it must verify WARP egress against Cloudflare before switching mode. Diagnostics additionally check current egress. Source availability is a separate result.
- Tested: iOS ARM64 Go static archive and Rust release build; Xcode 27.1 unsigned real-device package; zip integrity, bundle identifier, version, native entry point, no dev frontend URL, third-party notices. Three local Go tests pass (authentication, credential permissions, external proxy auth stripping). Frontend API-loading fixture passed.
- No real iPhone launch, LiveContainer compatibility, registration, egress or content API success has been verified yet. This is a pre-release for the owner's test, not a production fix. Source endpoints and existing data are unchanged. If rejected, use previous 1.2.9 or system mode.
- Build from a Mac with Xcode, Rust 1.96.0 including aarch64-apple-ios target, Go 1.26.3, Node/pnpm, XcodeGen 2.49.1: scripts/build-ios-native-unsigned.sh. The script constructs the native project without launching Xcode or changing Homebrew packages. It does not sign the IPA.
- Playback fixture: seek, legacy, lifecycle and MMS passed; stall timed out on candidate twice and also on unchanged 1.2.9 baseline under the same local Chrome, therefore no new regression established. The playback stall scenario is still unverified.
- Build output hash: SHA-256 11d0dd169a84bb85f52434b340362ad3b778f2e593a0d74bd5506ea1101cfc5b.
