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
Issue-Commit: 25b94693cca4193dc2a3077d3080cb8a6cb63b15

# ListApplicationProviders publishes a different application-provider catalog than AWS

> _Note: this issue was identified against the code base at commit `25b94693cca4193dc2a3077d3080cb8a6cb63b15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplicationProviders

## Description
Cause 1 of 1: the built-in application-provider catalog the emulator enumerates diverges from the catalog IAM Identity Center publishes, in both MEMBERSHIP and PUBLICATION ORDER, from the 16th entry onward.

AWS: recorded behavior only. The Smithy model declares no catalog — ApplicationProviderArn is only a pattern (`^arn:aws(-[a-z]{1,5}){0,3}:sso::aws:applicationProvider/[a-zA-Z0-9-/]+$`), ApplicationProvider only the per-entry structure, and ListApplicationProviders is modelled as `@paginated(items: ApplicationProviders, inputToken/outputToken: NextToken, pageSize: MaxResults)` with no ordering trait (Smithy: ListApplicationProviders, ApplicationProviderList, ApplicationProvider, DisplayData). So the catalog's contents and the order they are published in are service behavior, and the recording is the only statement of it: for a request that names no MaxResults, the service answers HTTP 200 with a provider list whose entries appear in the catalog's own published order, and in that order the 16th, 17th and 18th entries are `arn:aws:sso::aws:applicationProvider/catalog/TargetProcess` (SAML, DisplayName `TargetProcess`), `arn:aws:sso::aws:applicationProvider/custom` (OAUTH, DisplayName `SSO Custom Application Provider`) and `arn:aws:sso::aws:applicationProvider/appstudio`. The recorded list holds 132 entries in total.

Emulator: the first 15 entries agree with the recording, and from index 15 on the list is the emulator's own: index 15 is `arn:aws:sso::aws:applicationProvider/emr` (OAUTH, `Amazon EMR`), index 16 `arn:aws:sso::aws:applicationProvider/emr-serverless`, and so on, and the single page carries 397 entries instead of 132. The emulator's catalog is a hard-coded slice whose head is deliberately the recorded head and whose tail is in an order it chose — `crate::state::BUILT_IN_APPLICATION_PROVIDERS` even documents this ("the entries after them are the ones this emulator publishes, in the order written here, which is not the published order of any larger catalog"). The status (200), the envelope and every entry's shape are correct; only which providers are published, and in what order, diverge.

Why: a client that enumerates providers to pick one to federate with — the console flow, or any caller resolving a provider ARN before CreateApplication / DescribeApplicationProvider — reads a different catalog than AWS's. Because the list is paginated, the ordering divergence also moves providers between pages: a caller that reads only the first page (or passes MaxResults, modelled range 1..100) sees providers AWS does not put there and misses ones AWS does, and a caller that counts entries or asserts on a provider's presence gets 397 entries where AWS publishes 132. Nothing in the response tells the client the catalog is not AWS's.

Fix: the catalog data in the ssoadmin service crate's state — `BUILT_IN_APPLICATION_PROVIDERS` in `services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/application_provider_catalog.rs`, which both provider reads project through `BuiltInApplicationProvider::to_shape`. The membership and the written order are the thing to correct; the ListApplicationProviders handler (which pages the slice as written, without sorting) needs no change once the slice matches the published catalog.

Traces: sso-admin-catalog-list-application-providers#task#1 (ListApplicationProviders, expected 200 / actual 200, body diverges from $.ApplicationProviders[15] onward).

Not part of this issue: the same step also reports every entry's $.DisplayData.IconUrl differing, because the emulator deliberately serves provider icons itself and announces a SigV4-presigned URL on its own host/port instead of the recorded `https://static.global.sso.amazonaws.com/<asset>/icons/default.png`. That difference is host, port, credential, date and signature — per-environment values — so it is reported here for context only and is not filed as a defect.

## Evidence
Fixture sso-admin-catalog-list-application-providers, step task#1, operation ListApplicationProviders.

Expected HTTP 200, actual HTTP 200 — the divergence is in the body.

- $.ApplicationProviders[15]: expected {"ApplicationProviderArn": "arn:aws:sso::aws:applicationProvider/catalog/TargetProcess", "FederationProtocol": "SAML", "DisplayData": {"DisplayName": "TargetProcess", "Description": "TargetProcess Application", "IconUrl": "https://static.global.sso.amazonaws.com/app-bc7e47720a0ae23a/icons/default.png"}}; actual {"ApplicationProviderArn": "arn:aws:sso::aws:applicationProvider/emr", "FederationProtocol": "OAUTH", "DisplayData": {"DisplayName": "Amazon EMR", "Description": "Amazon EMR Application", ...}}.
- $.ApplicationProviders[16]: expected "arn:aws:sso::aws:applicationProvider/custom" (OAUTH, DisplayName "SSO Custom Application Provider"); actual "arn:aws:sso::aws:applicationProvider/emr-serverless".
- $.ApplicationProviders[17]: expected "arn:aws:sso::aws:applicationProvider/appstudio"; actual a further emulator-ordered entry.
- Length: the comparator reports mismatching elements through index 131 and elements present only in the actual response from index 132 through index 396 — 132 recorded entries against 397 served ones.
- Indices 0..14 agree entry for entry (apart from IconUrl, excluded above), i.e. only the catalog head is faithful.

Source of the emulator behavior: `BUILT_IN_APPLICATION_PROVIDERS` in services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/application_provider_catalog.rs (doc comment: "The order written here leads with the entries the recorded catalog publishes first ... the entries after them are the ones this emulator publishes, in the order written here, which is not the published order of any larger catalog"), enumerated unsorted by src/ops/list_application_providers.rs.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture sso-admin-catalog-list-application-providers, step task#1 — a ListApplicationProviders call against the sso-admin endpoint carrying no MaxResults and no NextToken (POST with the ssoadmin JSON-RPC target, empty body `{}`).
3. Compare the returned $.ApplicationProviders array against the recorded one: elements 0..14 match, element 15 is `arn:aws:sso::aws:applicationProvider/emr` where the recording has `arn:aws:sso::aws:applicationProvider/catalog/TargetProcess`, element 16 is `.../emr-serverless` where the recording has `.../custom`, and the array carries 397 entries where the recording carries 132.
4. Ignore every $..DisplayData.IconUrl difference when comparing — those are the emulator's own host/port and signature.
