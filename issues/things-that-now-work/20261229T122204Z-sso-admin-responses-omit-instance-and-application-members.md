Issue-Source: trace-sweep-divergence
Issue-Trace: permission-set-policy-operations-rejected-on-account-instance
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: permission-set-policy-operations-rejected-on-account-instance list-applications-filter-account-pattern sso-admin-update-application-name-whitespace-and-unicode-kept sso-admin-add-region-instance-arn-off-pattern-rejected sso-admin-add-region-region-name-off-pattern-rejected
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|DescribeInstance|2xx->2xx|$.CreatedDate
Issue-Key: sso-admin|DescribeInstance|2xx->2xx|$.Instance.CreatedDate
Issue-Key: sso-admin|DescribeInstance|2xx->2xx|$.Instance.Regions[*].AddedDate
Issue-Key: sso-admin|DescribeInstance|2xx->2xx|$.Regions[*].AddedDate
Issue-Key: sso-admin|DescribeInstance|2xx->2xx|$.SimplifiedTrustedIdentityPropagationEnabled
Issue-Key: sso-admin|ListApplications|2xx->2xx|$.Applications[*].AssignmentConfig
Issue-Key: sso-admin|ListApplications|2xx->2xx|$.Applications[*].CreatedDate
Issue-Key: sso-admin|ListApplications|2xx->2xx|$.Applications[*].PortalOptions.Visible
Issue-Key: sso-admin|DescribeApplication|2xx->2xx|$.Application
Issue-Key: sso-admin|DescribeApplication|2xx->2xx|$.CreatedDate
Issue-Key: sso-admin|DescribeApplication|2xx->2xx|$.PortalOptions.Visible
Issue-Key: sso-admin|ListRegions|2xx->2xx|$.Regions[*].AddedDate
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 30a91ed268d3f709d49de21b35bec091b3d36ad0

# sso-admin responses omit instance and application members and misshape timestamps

> _Note: this issue was identified against the code base at commit `30a91ed268d3f709d49de21b35bec091b3d36ad0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstance

## Description
4 causes. The sso-admin success-response serializers drop members that the recorded AWS responses carry, and render the service's `Date` timestamps in a shape the recordings do not use. Every one of these is a 200 response whose BODY is short of AWS's.

Cause 1 of 4: DescribeInstance omits the `Instance` member and `SimplifiedTrustedIdentityPropagationEnabled`.
  AWS: recorded behavior only — the checked-in Smithy model (com.amazonaws.ssoadmin, awsJson1_1) declares neither member on DescribeInstanceResponse, so the recordings are the authority. The recorded DescribeInstance 200 body carries, alongside the flattened instance fields, an `Instance` structure repeating the same instance record (InstanceArn, CreatedDate, Regions[] with RegionName/Status/AddedDate/IsPrimaryRegion, etc.) and a boolean `SimplifiedTrustedIdentityPropagationEnabled` (recorded false).
  Emulator: both are absent (`null`).
  Why: a client reading the instance through the `Instance` member — the shape newer SDKs deserialize into — gets nothing at all, and code that gates trusted-identity-propagation behaviour on `SimplifiedTrustedIdentityPropagationEnabled` cannot tell "disabled" from "member not served" and defaults to the wrong branch.
  Fix: the DescribeInstance response serializer (and the instance record in state that it projects from).
  Traces: fixture permission-set-policy-operations-rejected-on-account-instance, step task#2 (cluster also covers task#14).

Cause 2 of 4: ListApplications omits `AssignmentConfig` and `PortalOptions.Visible` on each returned application.
  AWS: recorded behavior only — the model's `Application` shape declares neither, and `PortalOptions` declares only SignInOptions and Visibility. The recorded ListApplications 200 body carries `Applications[].AssignmentConfig` = {"AssignmentRequired": <bool>} and `Applications[].PortalOptions.Visible` = <bool> alongside `Visibility`.
  Emulator: both absent.
  Why: a caller that decides whether an application requires explicit assignment, or whether it appears in the access portal, reads a missing member and falls back to a default that contradicts the stored application.
  Fix: the `Application` / `PortalOptions` serializer shared by the application listings and reads.
  Traces: fixture list-applications-filter-account-pattern, step task#4.

Cause 3 of 4: DescribeApplication omits the `Application` member and `PortalOptions.Visible`.
  AWS: recorded behavior only — the recorded DescribeApplication 200 body carries, alongside the flattened fields, an `Application` structure with the full application record (ApplicationArn, ApplicationAccount, ApplicationProviderArn, InstanceArn, Name, Status, CreatedFrom, CreatedDate, AssignmentConfig, PortalOptions with both Visibility and Visible), and `PortalOptions.Visible` at the top level too.
  Emulator: `Application` absent entirely; `PortalOptions.Visible` absent.
  Why: same as Cause 1 — the wrapper is what a current SDK deserializes, so a describe round-trip reads empty even though the create succeeded. The fixture that exercises it is specifically checking that a name containing tab, newline and non-ASCII characters survives the round-trip; it cannot be checked at all when the record is not served.
  Fix: the DescribeApplication response serializer.
  Traces: fixture sso-admin-update-application-name-whitespace-and-unicode-kept, step task#5 (cluster also covers task#7).

Cause 4 of 4: `Date` timestamps are serialized with full sub-second float precision, in a shape the recorded responses do not use.
  AWS: recorded behavior only — the fixtures do not assert these timestamps' VALUES (they are marked not-asserted, correctly, because a creation clock differs per run), but they do assert their SHAPE, and the emulator's rendering fails that shape check on every `Date`-typed member: DescribeInstance `CreatedDate` / `Instance.CreatedDate` / `Regions[].AddedDate` / `Instance.Regions[].AddedDate`, ListRegions `Regions[].AddedDate`, and DescribeApplication `CreatedDate`. Hypothesis: AWS renders these epoch values without microsecond precision (the emulator emits a raw f64 such as 1798544908.6519308, 7 fractional digits), so the recorded shape is a differently-precise or string-typed timestamp.
  Why: a client whose deserializer is strict about the service's timestamp rendering cannot read the instance, region or application creation times at all; everything downstream of "when was this created" is unavailable. This is NOT a per-run clock-value difference — the value is deliberately unasserted and the divergence is in the rendering itself.
  Fix: the shared timestamp serializer for the ssoadmin `Date` shape (the response serializers, not the clock in state).
  Traces: fixture sso-admin-add-region-instance-arn-off-pattern-rejected, step task#5 (ListRegions; cluster also covers sso-admin-add-region-region-name-off-pattern-rejected#task#5); the same rendering is flagged inside Causes 1-3.

No open issue covered any of these before this sweep.

## Evidence
All four clusters: verdict `mismatch`, expected_status 200 / actual_status 200 — the status is right, the body is not.

Cause 1 (permission-set-policy-operations-rejected-on-account-instance#task#2, DescribeInstance):
  $.SimplifiedTrustedIdentityPropagationEnabled: missing (expected False, got None)
  $.Instance.CreatedDate / $.Instance.Regions[0].AddedDate / $.CreatedDate / $.Regions[0].AddedDate: value_mismatch (expected '<shaped-not-asserted>', got 1798544908.6519308)

Cause 2 (list-applications-filter-account-pattern#task#4, ListApplications):
  $.Applications[0].AssignmentConfig: missing (expected {'AssignmentRequired': True}, got None)
  $.Applications[0].PortalOptions.Visible: missing (expected True, got None)
  $.Applications[0].CreatedDate: value_mismatch (expected '<shaped-not-asserted>', got 1798544860.085138)

Cause 3 (sso-admin-update-application-name-whitespace-and-unicode-kept#task#5, DescribeApplication):
  $.Application: missing (expected the full application structure — ApplicationAccount, ApplicationArn, ApplicationProviderArn, AssignmentConfig {'AssignmentRequired': True}, CreatedDate, CreatedFrom, InstanceArn, Name, PortalOptions {'Visibility': 'ENABLED', 'Visible': True}, Status 'ENABLED' — got None)
  $.PortalOptions.Visible: missing (expected True, got None)
  $.CreatedDate: value_mismatch (expected '<shaped-not-asserted>', got 1798544883.3277247)

Cause 4 (sso-admin-add-region-instance-arn-off-pattern-rejected#task#5, ListRegions):
  $.Regions[0].AddedDate: value_mismatch (expected '<shaped-not-asserted>', got 1798545927.3527744)

The epoch numbers above are this run's clock filling an unasserted slot; the finding is the rendering, not the instant. ARNs and application names quoted from the expected structure are likewise this environment's values.

## Steps to Reproduce
1. Boot the emulator and point an sso-admin client at it.
2. Cause 1: create an instance, then DescribeInstance; observe no `Instance` member and no `SimplifiedTrustedIdentityPropagationEnabled`.
3. Cause 2: CreateApplication, then ListApplications for the instance; observe each Applications[] entry has no `AssignmentConfig` and no `PortalOptions.Visible`.
4. Cause 3: CreateApplication with a Name containing a tab, a newline and non-ASCII characters, UpdateApplication, then DescribeApplication; observe no `Application` member and no `PortalOptions.Visible`.
5. Cause 4: ListRegions (and the DescribeInstance/DescribeApplication responses above); observe every Date member rendered as a raw epoch float with microsecond precision.
6. Replay fixture permission-set-policy-operations-rejected-on-account-instance step task#2 plus the three fixture#step bindings in trace_ids.
