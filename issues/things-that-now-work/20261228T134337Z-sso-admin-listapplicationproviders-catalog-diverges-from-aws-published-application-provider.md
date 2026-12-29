Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-catalog-list-application-providers
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-catalog-list-application-providers
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*]
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*].DisplayData.IconUrl
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 51bcf46914d2b95d8d96317e1efb34513230b5ca

# ListApplicationProviders catalog diverges from AWS published application-provider catalog

> _Note: this issue was identified against the code base at commit `51bcf46914d2b95d8d96317e1efb34513230b5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplicationProviders

## Description
Cause 1 of 1: the built-in application-provider catalog that `ListApplicationProviders` enumerates is not AWS's published catalog. It diverges in contents from the 19th entry onward and it is truncated well short of the real catalog's length, and each entry's `DisplayData$IconUrl` is synthesized by the emulator instead of being the catalog's own published icon address.

AWS: Smithy: ssoadmin ListApplicationProviders -> ListApplicationProvidersResponse$ApplicationProviders (target ApplicationProviderList), paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults, items: ApplicationProviders}; MaxResults @range min 1 max 100; errors AccessDeniedException(403), InternalServerException(500), ThrottlingException(429), ValidationException(400). The model does not enumerate the catalog's membership, so the catalog's CONTENT is recorded behavior only. The recording shows AWS answering 200 with an application-provider catalog that is dominated by SAML catalog providers whose `ApplicationProviderArn` has the form `arn:aws:sso::aws:applicationProvider/catalog/<ProviderName>` (e.g. `.../catalog/TalentLMS`, `.../catalog/BMCRemedyforce`, `.../catalog/Honeycombio`), each with `FederationProtocol: SAML` and a `DisplayData` of `DisplayName`/`Description`/`IconUrl`, interleaved with the AWS-service providers (`.../applicationProvider/emr`, `.../emr-serverless`, `.../lakeformation`, ...) that carry `FederationProtocol: OAUTH` and, where the service publishes one, a `ResourceServerConfig.Scopes` map. In the recording the catalog runs to 397 entries, and the published `IconUrl` of every entry is an address on AWS's global SSO static asset host of the form `https://static.global.sso.amazonaws.com/<app-asset-id>/icons/default.png`, i.e. a constant, catalog-published address rather than an address of the API endpoint the caller is talking to.

Emulator: the handler answers 200 and the response shape is well formed, but the body is a different catalog. The first 18 entries line up, then from `$.ApplicationProviders[18]` onward the entries no longer correspond: where the recorded catalog has `arn:aws:sso::aws:applicationProvider/catalog/TalentLMS` (SAML) the emulator has `arn:aws:sso::aws:applicationProvider/emr` (OAUTH), at [19] `catalog/BMCRemedyforce` vs `emr-serverless`, at [20] `catalog/Honeycombio` vs `lakeformation`. The emulator's catalog ends at 134 entries, so `$.ApplicationProviders[134]` through `$.ApplicationProviders[396]` are absent entirely: every one of the recorded catalog's remaining 263 entries is unreachable through this enumeration (and, because `DescribeApplicationProvider` is documented in the handler as projecting the SAME catalog, unreachable through that operation too). In addition, for the entries that DO line up, `DisplayData.IconUrl` diverges at [7], [13], [14], [17] and for every entry from [18] to [133]: the emulator builds the URL from its own request endpoint plus a locally derived asset id (`crate::state::provider_icon_url`, served by `crate::service::provider_icon`) instead of reporting the catalog's published asset address. The recording's literal host:port is NOT the requirement here -- what is missing is that the icon address is catalog data published by the service, so it must come from the catalog entry rather than being derived from whatever endpoint the request arrived on.

Why: a client enumerating the provider catalog to pick an identity/application provider -- the normal prerequisite for `CreateApplication` -- sees the wrong providers and cannot see most of them at all. Every SAML catalog provider past the truncation point simply does not exist as far as the emulator is concerned, so a caller that looks one up by name finds nothing, and a caller that pages to the end believes the catalog is 134 entries long. Because the enumeration is paginated, a client that walks pages until `NextToken` is absent terminates having seen a third of the catalog with no signal that anything is missing. A console-style client that renders provider tiles also gets an icon address tied to the API endpoint, which is not the address AWS publishes for that provider's asset.

Fix: the operation's state -- the seeded catalog `crate::state::BUILT_IN_APPLICATION_PROVIDERS` that `ops/list_application_providers.rs` enumerates and projects through `to_shape`. The catalog must hold the full published set of application providers (the `applicationProvider/catalog/<Name>` SAML entries alongside the AWS-service OAUTH entries) in the service's published order, and each entry must carry its own published `DisplayData.IconUrl` instead of one derived from the request endpoint in `to_shape(&endpoint)`. The handler's paging and cursor logic is not implicated: it reported 200 with a well-formed page, it just paged over the wrong data. No open issue covers this operation (a search of the open issues for "sso-admin" and "ApplicationProvider" returns nothing).

Traces: fixture `sso-admin-catalog-list-application-providers`, step `task#1` (expected status 200, actual 200; diverging body keys `$.ApplicationProviders[18]`..`$.ApplicationProviders[396]` and `$.ApplicationProviders[N].DisplayData.IconUrl` for N in 7, 13, 14, 17 and 18..133). Source: services/service-com-amazonaws-ssoadmin-swbexternalservice/src/ops/list_application_providers.rs:199-219, services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state.rs.

## Evidence
Expected (recorded AWS response, 200): 397 entries in ApplicationProviders. $.ApplicationProviders[18] = {"ApplicationProviderArn": "arn:aws:sso::aws:applicationProvider/catalog/TalentLMS", "FederationProtocol": "SAML", "DisplayData": {"DisplayName": "TalentLMS", "Description": "TalentLMS Application", "IconUrl": "https://static.global.sso.amazonaws.com/app-2ac36751420def3d/icons/default.png"}}; [19] = catalog/BMCRemedyforce (SAML); [20] = catalog/Honeycombio (SAML).

Actual (emulator, 200): 134 entries. $.ApplicationProviders[18] = {"ApplicationProviderArn": "arn:aws:sso::aws:applicationProvider/emr", "FederationProtocol": "OAUTH", "DisplayData": {"DisplayName": "Amazon EMR", "Description": "Amazon EMR Application", "IconUrl": "https://<emulator-endpoint>/app-8ca22233efdf6191/icons/default.png"}}; [19] = applicationProvider/emr-serverless (OAUTH); [20] = applicationProvider/lakeformation (OAUTH, with ResourceServerConfig.Scopes); [134]..[396] absent.

IconUrl form: expected `https://static.global.sso.amazonaws.com/<published-asset-id>/icons/default.png` -- fixed text is the published static-asset host and the `/icons/default.png` suffix, the variable part is the provider's published asset id. Actual: host is the emulator's own data endpoint and the asset id is locally derived, so both the fixed and the variable part come from the environment rather than the catalog.

Status and error code do not diverge: both sides are 200 with no error. The divergence is entirely in the response body.

## Steps to Reproduce
1. Boot the emulator and replay fixture `sso-admin-catalog-list-application-providers`, step `task#1`.
2. That step issues sso-admin `ListApplicationProviders` with no `NextToken` and pages the enumeration to exhaustion.
3. Compare the returned `ApplicationProviders` list against the recorded one: count the entries (emulator 134 vs recorded 397), then diff element by element -- the lists agree for indices 0..17 apart from `DisplayData.IconUrl`, diverge in identity from index 18 (`arn:aws:sso::aws:applicationProvider/catalog/TalentLMS` expected, `arn:aws:sso::aws:applicationProvider/emr` returned), and the emulator has nothing at indices 134..396.
4. Equivalent manual check: `aws sso-admin list-application-providers --max-results 100` and page through with the returned `NextToken`; no `arn:aws:sso::aws:applicationProvider/catalog/*` SAML provider is ever returned, and the enumeration ends after 134 entries.
