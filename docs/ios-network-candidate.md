# iOS network candidate 1.2.9

This branch keeps the original UI, source configuration, bundle identifier, and local data format. iOS now asks Apple's CFNetwork for a system-configured fixed HTTP proxy per origin rather than assuming desktop proxy discovery exists. Explicit direct/custom modes remain available. Unsupported dynamic/SOCKS/authenticated system proxy settings fail visibly; no PAC execution, certificate exceptions, automatic VPN registration, new source domains, or credential transfer is added. Diagnostic output distinguishes a system proxy from an OS-managed VPN and detects changes during a check.

Observed legacy service errors: primary HTTP 503 on iPhone (403 in independent cloud test), backup HTTP 404. Those upstream failures are **not verified repaired** by this client-side network compatibility change. A successful build validates packaging, not a real iPhone connection or upstream availability. Do not replace the stable release until device acceptance. Use only your own trusted network and content sources.

Candidate Actions builds upload an artifact; the branch does not publish a release.
