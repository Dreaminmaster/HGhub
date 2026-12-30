# HGhub 1.2.13 iOS stability candidate

The owner verified 1.2.12 on a real iPhone. The new published encrypted API protocol, app-local WARP and original app data remain unchanged.

Actual new protocol comparison: primary returned outer and inner HTTP 200 and valid anonymous list JSON; the fixed backup advertised a route on its homepage but the actual encrypted hello returned HTTP 404. The client cannot make an unavailable origin offer a supported interface. No unverified domains are added or requested as fallback.

Improvements:
- iOS line chooser is restricted to the two existing trusted fixed origins. An actual anonymous content-interface preflight is required before switching, so a failed backup cannot replace the working origin or clear the current login. A failed tested row stays visible and can be retested.
- A failing backup receives a bounded temporary cooldown, with failures never treated as success. Explicit probes are still permitted, and a successful probe clears the cooldown. Automatic recovery retries a transient transport failure at most once for anonymous read-only GET, never for authorization, TLS/integrity, server errors, or writes. It does not silently fall back to a direct connection.
- Single-flight route discovery in the existing encrypted protocol avoids duplicate homepage fetches. Existing authenticated encryption and per-origin sessions remain unchanged.
- iOS update checks select only actual compatible non-draft IPA releases from the existing repository, validate the platform-specific tag, version, filename and first-party asset URL, and explicitly label candidates. They never install automatically. Desktop release selection is unchanged.
- Diagnostics distinguish a reachable webpage from a usable API and explicitly show that a failed backup does not affect a confirmed main route.

Checks: five local embedded transport tests and seven Rust protocol/stability tests succeeded. Live host test of the exact current encrypted adapter: primary 200, backup hello 404. Actual public GitHub release metadata selected 1.2.12 rather than the macOS release. Mocked iOS viewport fixture proved the bad backup cannot be chosen, the good primary remains selected, no mirror API call is made, and probing does not mutate settings. Local API loading fixtures and TypeScript checks passed.

Keep 1.2.12 as the owner-confirmed rollback baseline until 1.2.13 is tested on a physical iPhone. No changes to the installed Mac edition or main branch.

Final artifact: Rust and Go ARM64 archive, Xcode 27.1 release link, bundle ID/version, embedded WARP and current encrypted protocol markers, absence of retired gateway/dev URL strings, ZIP integrity, and unchanged deployed Mac binary verified. No minimum deployment mismatch warnings. SHA-256 f258ab0a644c5de4bba29ce186e7f10d2197fd410516f2a41fe4fc2e7aeadc68.
