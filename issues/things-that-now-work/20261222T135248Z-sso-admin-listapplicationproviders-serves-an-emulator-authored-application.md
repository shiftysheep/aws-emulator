Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-application-provider-describe-round-trip
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-application-provider-describe-round-trip sso-admin-catalog-list-application-providers
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*].DisplayData.IconUrl
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*]
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 0df966eda671596b34b59b0db26012686fb026a1

# sso-admin ListApplicationProviders serves an emulator-authored application-provider catalog

> _Note: this issue was identified against the code base at commit `0df966eda671596b34b59b0db26012686fb026a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplicationProviders

## Description
ListApplicationProviders answers 200 in both replayed fixtures, but the page body it serves is not the catalog IAM Identity Center publishes: the entries differ from the recorded ones from index 12 onward, and every entry carries a DisplayData.IconUrl composed by the emulator at an AWS asset host the emulator does not serve. 2 causes, both in the one catalog this service holds and in the single projection both provider reads (ListApplicationProviders and DescribeApplicationProvider) report it through.

Cause 1 of 2 — DisplayData.IconUrl announces a host the emulator does not serve (fixture sso-admin-application-provider-describe-round-trip, step task#1).
AWS: Smithy: ListApplicationProviders output ApplicationProviders -> ApplicationProviderList of ApplicationProvider; ApplicationProvider.DisplayData -> DisplayData, whose IconUrl is @length 1..768 with pattern ^(http|https)://.*$ and is documented as "A URL that points to an icon that represents the application provider." The model constrains syntax only, so WHERE an icon lives is recorded behavior only; for this recorded step the response carries NO IconUrl member on any ApplicationProviders entry.
Emulator: every entry of the page carries DisplayData.IconUrl = https://static.global.sso.amazonaws.com/app-<16 hex digits>/icons/default.png — for all 100 entries of the page ($.ApplicationProviders[0..99].DisplayData.IconUrl), flagged host_not_own (expected None, got the amazonaws.com address). The address is fixed text around a per-entry asset id, and for an entry whose published asset id is unknown the id is DERIVED from the entry id, so the emulator publishes an invented asset path under a real AWS host.
Why: a portal client that renders the provider catalog resolves and fetches every icon from static.global.sso.amazonaws.com — an address outside the emulator it is talking to. In an isolated environment every tile fetch fails or escapes to the public internet, and a client that diffs or caches the catalog against the recorded response sees a member AWS did not send.
Fix: the application-provider catalog's icon composition — the published icon address must be an address the emulator itself serves (or the member must be omitted where the recorded catalog omits it), not a fixed foreign asset host with a derived asset id.
Traces: sso-admin-application-provider-describe-round-trip#task#1.

Cause 2 of 2 — the catalog's entries themselves diverge from the published catalog (fixture sso-admin-catalog-list-application-providers, step task#1).
AWS: Smithy: ApplicationProvider.ApplicationProviderArn is @required, @length 10..1224, pattern ^arn:aws(-[a-z]{1,5}){0,3}:sso::aws:applicationProvider/[a-zA-Z0-9-/]+$ — the owner segment is pinned to the literal aws, i.e. the catalog is AWS-published data and no operation of this service creates, updates or deletes an entry. Which entries exist, and in which order a page reports them, is recorded behavior only: the recorded page contains SAML catalog/* providers (e.g. arn:aws:sso::aws:applicationProvider/catalog/AdobeSign with DisplayName "Adobe Sign", arn:aws:sso::aws:applicationProvider/catalog/Panorama9 with DisplayName "Panorama9") and service providers such as arn:aws:sso::aws:applicationProvider/transfer-webapp (FederationProtocol OAUTH, DisplayName "AWS Transfer Family Web App").
Emulator: from $.ApplicationProviders[12] onward every slot of the page differs: the recorded catalog/* and transfer-webapp entries are reported missing, and the emulator serves a different set in a different order in those slots (arn:aws:sso::aws:applicationProvider/emr, .../emr-serverless, .../lakeformation, ...). The divergence runs over the remainder of the page (keys $.ApplicationProviders[12] .. $.ApplicationProviders[396] and their DisplayData.IconUrl members), so the SAML catalog/* family of providers is absent from what the emulator publishes while extra entries occupy their positions.
Why: a client that enumerates providers to pick one (then passes the chosen ApplicationProviderArn to CreateApplication) cannot find the catalog/* providers at all — the ARNs AWS publishes are simply not in the catalog the emulator serves — and any client that pages, caches or diffs the catalog gets a different page body and a different page boundary than AWS returns for the same request.
Fix: the service's application-provider catalog data (the BUILT_IN_APPLICATION_PROVIDERS table both provider reads project, services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/application_provider_catalog.rs), not the handler's paging: the handler reports the table in the table's own order, so the entries and their published order must match the recorded catalog, including the catalog/* SAML entries and their published icon asset ids.
Traces: sso-admin-catalog-list-application-providers#task#1.

No open issue covers either cause: a search of the open issues for "sso-admin" and for "ListApplicationProviders" returns nothing.

## Evidence
Replay of trace set simparity-wire-aws-v1 (81/83 steps passed, 2 mismatched, both sso-admin ListApplicationProviders, status 200 expected and 200 actual in both):

Cause 1 — fixture sso-admin-application-provider-describe-round-trip, step task#1, verdict mismatch:
  $.ApplicationProviders[0].DisplayData.IconUrl: host_not_own (expected None, got 'https://static.global.sso.amazonaws.com/app-d77638588eff9057/icons/default.png')
  $.ApplicationProviders[1].DisplayData.IconUrl: host_not_own (expected None, got 'https://static.global.sso.amazonaws.com/app-d26e3c96d66ddb5c/icons/default.png')
  ... the same finding on every entry of the page, $.ApplicationProviders[0..99].DisplayData.IconUrl.
  Fixed text of the emitted address: 'https://static.global.sso.amazonaws.com/app-' + <asset id> + '/icons/default.png'; only the 16-hex asset id varies per entry, and it is derived from the entry id when the published one is unknown (services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/provider_icons.rs:36-74).

Cause 2 — fixture sso-admin-catalog-list-application-providers, step task#1, verdict mismatch:
  $.ApplicationProviders[12]: missing (expected {'ApplicationProviderArn': 'arn:aws:sso::aws:applicationProvider/catalog/AdobeSign', 'DisplayData': {'Description': 'Adobe Sign Application', 'DisplayName': 'Adobe Sign', 'IconUrl': '...app-f0f566e3d73bee15...'}, 'FederationProtocol': 'SAML'}, got {'ApplicationProviderArn': 'arn:aws:sso::aws:applicationProvider/emr', 'FederationProtocol': 'OAUTH', ...})
  $.ApplicationProviders[13]: missing (expected 'arn:aws:sso::aws:applicationProvider/catalog/Panorama9' / 'Panorama9' / SAML, got 'arn:aws:sso::aws:applicationProvider/emr-serverless' / OAUTH)
  $.ApplicationProviders[14]: missing (expected 'arn:aws:sso::aws:applicationProvider/transfer-webapp' / 'AWS Transfer Family Web App' / OAUTH, got 'arn:aws:sso::aws:applicationProvider/lakeformation' / OAUTH)
  Divergent keys continue through $.ApplicationProviders[396] plus the DisplayData.IconUrl of the earlier entries.

Handler under test: services/service-com-amazonaws-ssoadmin-swbexternalservice/src/ops/list_application_providers.rs:194-214 (pages crate::state::BUILT_IN_APPLICATION_PROVIDERS in the table's own order through to_shape).

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Replay fixture sso-admin-application-provider-describe-round-trip, step task#1 (sso-admin ListApplicationProviders): compare every $.ApplicationProviders[*].DisplayData.IconUrl against the recorded response — the emulator emits an https://static.global.sso.amazonaws.com/app-<hex>/icons/default.png address where the recording carries none, i.e. a host the emulator does not serve.
3. Replay fixture sso-admin-catalog-list-application-providers, step task#1 (sso-admin ListApplicationProviders): compare the ApplicationProviders page element by element — from index 12 the recorded catalog/* SAML entries (catalog/AdobeSign, catalog/Panorama9) and transfer-webapp are absent and other providers (emr, emr-serverless, lakeformation, ...) occupy those slots.
4. Both steps answer HTTP 200, so the divergence is in the body only.
