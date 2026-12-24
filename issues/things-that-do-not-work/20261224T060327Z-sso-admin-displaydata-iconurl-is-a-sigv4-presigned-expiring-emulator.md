Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-application-provider-describe-round-trip
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-application-provider-describe-round-trip sso-admin-application-provider-not-found-describe-rejected
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|DescribeApplicationProvider|2xx->2xx|$.ApplicationProvider.DisplayData.IconUrl
Issue-Key: sso-admin|DescribeApplicationProvider|2xx->2xx|$.DisplayData.IconUrl
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 535df034cec8cd5226a36349a03b964b19e9dc2b

# DisplayData.IconUrl is a SigV4-presigned expiring emulator URL instead of the catalog's static icon address

> _Note: this issue was identified against the code base at commit `535df034cec8cd5226a36349a03b964b19e9dc2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeApplicationProvider

## Description
Cause 1 of 1: DescribeApplicationProvider reports DisplayData.IconUrl as a SigV4 query-presigned, time-limited address the emulator serves itself, where IAM Identity Center publishes a plain, unsigned, non-expiring icon address with no query string at all.

AWS: Smithy says only that DisplayData$IconUrl is "A URL that points to an icon that represents the application provider" (Smithy: DescribeApplicationProvider -> DescribeApplicationProviderResponse.DisplayData, member DisplayData$IconUrl; no length/pattern constraint on it) — so the FORM of the address is recorded behavior only. The recording states it: for a provider read the service answers HTTP 200 and publishes the entry's icon at an absolute https address on the catalog's own static asset host, whose path is the entry's published asset segment followed by the icon collection and the single default icon file — `app-<assetId>/icons/default.png` on `static.global.sso.amazonaws.com` for the entry recorded under asset `d77638588eff9057`. Three properties of that address are the requirement, and none of them is a per-environment value: the URL carries NO query string (no `X-Amz-Algorithm`, `X-Amz-Credential`, `X-Amz-Date`, `X-Amz-Expires`, `X-Amz-SignedHeaders`, `X-Amz-Signature`), it therefore does NOT expire, and reading the same provider twice yields the SAME IconUrl. The asset-id value itself (`d77638588eff9057` here) is a per-entry value from the catalog, not part of the template; the host and port of whatever endpoint serves the asset are environment values and are NOT part of this finding.

Emulator: for the same entry it answers HTTP 200 with DisplayData.IconUrl set to a freshly SigV4-presigned URL on its own data listener — `https://<emulator-host>:<port>/applicationProviders/app-<assetId>/icons/default.png?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=<key>%2F<date>%2Fus-west-2%2Fsso%2Faws4_request&X-Amz-Date=<date>T<time>Z&X-Amz-Expires=3600&X-Amz-SignedHeaders=host&X-Amz-Signature=<sig>`. The replay comparator classifies it `signing_differs`. Three divergences beyond host/port: (a) six `X-Amz-*` query parameters are appended to a member AWS publishes bare; (b) the address is given a one-hour validity window (`ICON_URL_VALIDITY = 3600s`), so it stops resolving, where AWS's does not; (c) an extra `applicationProviders` root segment is inserted ahead of the asset segment, so the path layout is not the published one. Because the URL is signed per read, two successive DescribeApplicationProvider calls for the SAME provider return DIFFERENT IconUrl values (the date and signature move), where AWS returns one stable value. This is deliberate in the code, not an accident of the environment: the module doc for the icon address states the entry "is addressed on THIS emulator's own base URL ... SigV4 query-signed through the emulator's own signer".

Why: IconUrl is an address a client FETCHES, and clients treat it as a stable catalog asset reference — a portal or console renders provider tiles from it, caches it with the catalog page, stores it in a UI manifest, or compares it between reads to detect that a provider's branding changed. Against the emulator every such client gets a link that 404s/403s an hour after the read, sees the icon address of an unchanged provider change on every poll (so any change-detection or caching keyed on IconUrl fires spuriously), and cannot round-trip the address through anything that strips or re-orders query parameters. A client that only renders the icon immediately happens to work; one that persists or diffs the value does not, and nothing in the response marks the URL as presigned or expiring.

Fix: the icon-address composition in the ssoadmin service crate's state — `provider_icon_url` in services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/provider_icons.rs, which both provider reads reach through `BuiltInApplicationProvider::icon_url` / `display_data` in src/state/application_provider_catalog.rs. The member must be published as a stable, unsigned, non-expiring address in the recorded path layout (asset segment, icon collection, default icon file) rather than signed per read with a validity window; whether the emulator keeps serving the image itself is a separate decision, but the address it publishes must not carry SigV4 query parameters, must not expire, and must be identical across reads of the same entry. If the serving route is kept, the route guard currently relying on the signature (src/state/provider_icons.rs, `icon_asset_in_path` / `provider_icon`) has to resolve the asset from the path alone.

Related but NOT this issue: open issue 20261224T051149Z-sso-admin-listapplicationproviders-publishes-a-different-application-provider-catalog-than.md covers ListApplicationProviders publishing a different catalog membership and order, and that issue explicitly set the IconUrl difference aside as "reported here for context only" and "not filed as a defect". The replay report confirms it: this DescribeApplicationProvider cluster carries no `owned_by`, so no open issue carries its replay key. The defect filed here is narrower than "the URL differs" — it is the presigning, the expiry and the non-stability across reads, which are not environment values.

Traces: sso-admin-application-provider-describe-round-trip#task#2 (DescribeApplicationProvider, expected 200 / actual 200, $.DisplayData.IconUrl diverges) and sso-admin-application-provider-not-found-describe-rejected#task#2 ($.ApplicationProvider.DisplayData.IconUrl, same cause). The same member diverges on every entry enumerated by ListApplicationProviders as well.

## Evidence
Fixture sso-admin-application-provider-describe-round-trip, step task#2, operation DescribeApplicationProvider. Expected HTTP 200, actual HTTP 200 — the divergence is in the body, verdict `mismatch`, comparator classification `signing_differs`.

- $.DisplayData.IconUrl
  expected: https://static.global.sso.amazonaws.com/app-d77638588eff9057/icons/default.png
  actual:   https://127.0.0.1:44789/applicationProviders/app-d77638588eff9057/icons/default.png?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=EMULATORBAB23769917D%2F20261224%2Fus-west-2%2Fsso%2Faws4_request&X-Amz-Date=20261224T060107Z&X-Amz-Expires=3600&X-Amz-SignedHeaders=host&X-Amz-Signature=d75523d0e217b6849962063fd2acee24d5ea760b6cb03eabae3ff0ae02739b85
- $.ApplicationProvider.DisplayData.IconUrl (fixture sso-admin-application-provider-not-found-describe-rejected, step task#2): the same expected/actual pair.

Which parts of the recorded value are the requirement and which are not:
- REQUIRED, fixed: the address carries no query string whatsoever; the path ends `/icons/default.png`; the asset segment is `app-` followed by the entry's published asset id and is the FIRST path segment (no `applicationProviders` root segment).
- REQUIRED, derived from catalog state: the asset id (`d77638588eff9057` is this entry's value, not a literal of the template).
- REQUIRED, invariant across reads: two reads of the same provider return byte-identical IconUrl values.
- NOT part of the requirement: the host and port serving the asset (`static.global.sso.amazonaws.com` vs `127.0.0.1:44789`), the credential key id, the date and the signature — all per-environment/per-run. The defect is that the six X-Amz-* parameters and the `X-Amz-Expires=3600` window exist at all, and that the value therefore changes on every read.

Emulator source of the behavior: `provider_icon_url` in services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/provider_icons.rs:116-123 signs `provider_icon_path` (line 82-84, which prepends `ICON_PATH_ROOT = "applicationProviders"`) with `ICON_URL_VALIDITY = Duration::from_secs(60 * 60)` (line 71, doc comment: "The service documents no validity for a provider icon, so this one is the emulator's CHOICE"). It is reached from `BuiltInApplicationProvider::icon_url` / `display_data` at src/state/application_provider_catalog.rs:177-189, which both DescribeApplicationProvider and ListApplicationProviders project through (`to_shape_under_arn`, lines 259-270).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture sso-admin-application-provider-describe-round-trip, step task#2 — a DescribeApplicationProvider call against the sso-admin endpoint naming a built-in provider ARN (`arn:aws:sso::aws:applicationProvider/<id>`, the entry published under icon asset d77638588eff9057).
3. Read $.DisplayData.IconUrl from the 200 response. It carries a query string beginning `?X-Amz-Algorithm=AWS4-HMAC-SHA256` and `X-Amz-Expires=3600`; the recording's value carries no query string at all, and its path starts at the `app-<assetId>` segment rather than at `applicationProviders`.
4. Issue the SAME DescribeApplicationProvider call a second time and compare the two IconUrl values: the emulator returns a different string (X-Amz-Date and X-Amz-Signature move), where AWS returns the same static address on every read. Ignore the host, port, credential key id, date and signature when comparing against the recording — the finding is the presence of the signing parameters, the expiry window and the extra path segment.
5. Replay fixture sso-admin-application-provider-not-found-describe-rejected, step task#2 for the same divergence under $.ApplicationProvider.DisplayData.IconUrl.
