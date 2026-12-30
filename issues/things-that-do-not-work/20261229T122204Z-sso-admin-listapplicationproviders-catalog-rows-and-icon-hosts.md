Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-catalog-list-application-providers
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-catalog-list-application-providers sso-admin-application-provider-describe-round-trip
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*]
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*].DisplayData.IconUrl
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 30a91ed268d3f709d49de21b35bec091b3d36ad0

# sso-admin ListApplicationProviders catalog rows and icon hosts diverge from AWS

> _Note: this issue was identified against the code base at commit `30a91ed268d3f709d49de21b35bec091b3d36ad0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplicationProviders

## Description
2 causes. The application-provider catalog ListApplicationProviders serves is generated rather than served from the published catalog, so both its ROWS and the hosts its icon URLs name diverge from the recording.

Cause 1 of 2: the catalog's rows, their display data and their ordering do not match the published catalog.
  AWS: recorded behavior only — the Smithy model (com.amazonaws.ssoadmin) declares the `ApplicationProvider`/`DisplayData` shapes but not the catalog's contents, so the recording is the authority. The recorded ListApplicationProviders 200 body is a specific, ordered list of SAML and OAUTH providers: e.g. position 19 is {ApplicationProviderArn: arn:aws:sso::aws:applicationProvider/catalog/BMCRemedyforce, FederationProtocol: SAML, DisplayData: {DisplayName: "BMCRemedyforce", Description: "BMC Remedyforce Application", IconUrl: ...}}, position 21 is the catalog/Salesforce row and position 22 the catalog/SumoLogic row.
  Emulator: serves a differently-populated and differently-ordered list — at position 19 the same BMC Remedyforce provider ARN but with DisplayName "BMC Remedyforce" (a space AWS does not have) and a different IconUrl; at positions 21 and 22 it serves applicationProvider/emr and applicationProvider/emr-serverless where AWS serves the catalog/Salesforce and catalog/SumoLogic rows; and it serves rows at indices (through 396) past the end of the recorded list while omitting recorded rows.
  Why: the catalog is the input to "which provider do I create an application against": a caller that looks a provider up by display name or by position gets the wrong provider ARN or none at all, and CreateApplication against a provider ARN this emulator does not list fails even though the real service lists it.
  Fix: the application-provider catalog in the sso-admin crate's state (the seeded provider table that ListApplicationProviders projects), not the handler's paging.
  Traces: fixture sso-admin-catalog-list-application-providers, step task#1.

Cause 2 of 2: every provider's `DisplayData.IconUrl` names a host the emulator does not serve.
  AWS: recorded behavior only — the recording carries no absolute URL at this member for an emulated endpoint; Smithy constrains IconUrl to @length 1..768 and @pattern ^(http|https):\/\/.*$ but says nothing about the authority.
  Emulator: emits an absolute URL on `static.global.sso.amazonaws.com` for all ~200 providers (every ApplicationProviders[i].DisplayData.IconUrl), i.e. it announces an address other than the one it is reached on.
  Why: a client or portal that renders the access-portal icons follows these URLs off the emulator and out to the public internet — an egress the emulated environment is meant to contain, and one that fails closed in an isolated network while the real service's icons resolve.
  Fix: the application-provider catalog's icon-URL construction in the sso-admin crate — the authority must be the emulator's own serving address (or the member must be omitted, as the recording has it).
  Traces: fixture sso-admin-application-provider-describe-round-trip, step task#1.

No open issue covered either cause before this sweep; the nearest filed analogues are in other services (the launchwizard seeded-catalogue and cloudextensions documentation-link issues), which do not cover sso-admin.

## Evidence
Both clusters: verdict `mismatch`, expected_status 200 / actual_status 200.

Cause 1 (sso-admin-catalog-list-application-providers#task#1), diverging keys span $.ApplicationProviders[19] through $.ApplicationProviders[396]:
  $.ApplicationProviders[19]: expected {'ApplicationProviderArn': 'arn:aws:sso::aws:applicationProvider/catalog/BMCRemedyforce', 'FederationProtocol': 'SAML', 'DisplayData': {'DisplayName': 'BMCRemedyforce', 'Description': 'BMC Remedyforce Application', 'IconUrl': ...}}, got the same ARN with DisplayName 'BMC Remedyforce' and a different IconUrl
  $.ApplicationProviders[21]: expected 'arn:aws:sso::aws:applicationProvider/catalog/Salesforce' (DisplayName 'Salesforce', Description 'Salesforce.com'), got 'arn:aws:sso::aws:applicationProvider/emr' (DisplayName 'Amazon EMR', OAUTH)
  $.ApplicationProviders[22]: expected 'arn:aws:sso::aws:applicationProvider/catalog/SumoLogic', got 'arn:aws:sso::aws:applicationProvider/emr-serverless'

Cause 2 (sso-admin-application-provider-describe-round-trip#task#1), verdict key `host_not_own` on every element:
  $.ApplicationProviders[0].DisplayData.IconUrl: host_not_own (expected None, got 'https://static.global.sso.amazonaws.com/app-d77638588eff9057/icons/default.png')
  ... identical finding for ApplicationProviders[1] through [99]+ (every provider in the served list).

The specific app-<hex> path segments are generated per provider and are not part of the requirement; the host is.

## Steps to Reproduce
1. Boot the emulator and point an sso-admin client at it.
2. Call ListApplicationProviders with no filter.
3. Cause 1: compare the returned list against the recorded catalog — the BMC Remedyforce row's DisplayName carries an extra space, the rows at positions 21/22 are applicationProvider/emr and /emr-serverless instead of catalog/Salesforce and catalog/SumoLogic, and the list runs past the recorded length while omitting recorded catalog rows.
4. Cause 2: read any ApplicationProviders[].DisplayData.IconUrl and observe an absolute URL on static.global.sso.amazonaws.com rather than the emulator's own serving authority.
5. Replay fixture sso-admin-catalog-list-application-providers step task#1 and sso-admin-application-provider-describe-round-trip step task#1.
