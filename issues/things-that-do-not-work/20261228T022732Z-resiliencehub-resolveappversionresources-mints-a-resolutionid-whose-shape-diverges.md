Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-app-version-draft-composition
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-app-version-draft-composition resiliencehub-app-version-publish
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|ResolveAppVersionResources|2xx->2xx|$.resolutionId
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: 30ea5d554dfd6a975ccf11e15fc915b6f2ed0978

# resiliencehub ResolveAppVersionResources mints a resolutionId whose shape diverges from AWS

> _Note: this issue was identified against the code base at commit `30ea5d554dfd6a975ccf11e15fc915b6f2ed0978`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
One cause: the `resolutionId` this service hands back when a resource resolution is started is spelled as a bare hyphenated UUID, and that spelling does not match the shape of the resolution handle the recorded AWS response carries. Status (200), `appArn`, `appVersion` and `status` all agree with the recording on every step of the cluster — `$.resolutionId` is the ONLY diverging key — so the fault is in how the handle is MINTED, not in the handler's decision, its state transitions or its serializer.

Cause 1 of 1: ResolveAppVersionResources on an existing app version answers a resolution handle in the wrong shape (representative fixture resiliencehub-app-version-draft-composition, step task#12; same cause recorded again at resiliencehub-app-version-publish#task#6).
  AWS: Smithy: ResolveAppVersionResources (restJson1, POST /resolve-app-version-resources, success 200) requires output members appArn (Arn, pattern ^arn:...$), appVersion (EntityVersion, ^\S{1,50}$), status (ResourceResolutionStatusType: Failed|InProgress|Pending|Success) and resolutionId (String255, @length 1..255, documented only as "The identifier for a specific resolution."). The model therefore states NO @pattern for the handle — length alone. Recorded behavior only for its shape: the recorded AWS 200 for this call carries a resolutionId the harness classifies as a shaped, non-asserted generated value, and the emulator's value is reported as NOT matching that shape class, so AWS's resolution handles are not spelled as a bare 36-character 8-4-4-4-12 UUID. Hypothesis: Resilience Hub mints resolution handles with a service-specific prefix/segmentation (the API documentation's examples show prefixed handles such as `sl-...`) rather than a raw UUID, which is why a bare UUID falls outside the recorded shape class. The required parts of the response are otherwise unchanged: HTTP 200, the request's appArn and appVersion echoed, status the non-terminal `Pending` for a resolution that has just been started.
  Emulator: answers 200 with `$.resolutionId` = a plain hyphenated UUID (replay detail: `$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got '6093dcaf-b6b5-4d0a-bd9a-68173afda820')` — the UUID itself is a per-run value, the SHAPE is the requirement). The handle comes from `ResourceResolution::started_at`, which calls the service-wide `mint_identifier()` (`uuid::Uuid::new_v4().hyphenated()`), i.e. a resolution handle is minted exactly like an ARN id segment.
  Why: a client that stores, logs, pattern-matches or round-trips resolution handles (and any recorder or body-schema validator comparing against a recorded AWS response) sees an identifier in a shape AWS never issues; code that distinguishes a resolution handle from an application/assessment id by its spelling, or validates it before passing it to DescribeAppVersionResourcesResolutionStatus / the resolution-scoped listings, mis-classifies or rejects it.
  Fix: the resolution-handle minting — `ResourceResolution::started_at` in the service state (where `mint_identifier()` is used for `resolution_id`), not the general ARN id minter: the ARN id segments that same minter produces agree with the recording on every other step, so only the resolution handle's spelling has to change, and the handle must stay stable for the life of the resolution so later reads of it keep resolving.
  Traces: resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6.

Not owned by any existing issue: the open resiliencehub-family issues are 20261225T131021Z-resiliencehub-resourcenotfoundexception-body-carries-a-type-discriminator-that (404 `$.__type` body discriminator; it carries the replay keys for the two 404 clusters in this same replay, which are therefore NOT re-filed here) and 20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length (a different service), neither of which carries a replay key for these 200 steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up — /__admin/health 200 and the data listener accepts; 9 fixtures replayed, 99 steps, 87 passed, 12 mismatched, 0 errored, 0 blocked, score 87.9%).

divergence_key: service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId
  representative: fixture resiliencehub-app-version-draft-composition, step task#12
  affected (2): resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6
  expected_status 200, actual_status 200
  verdict mismatch
  detail: $.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got '6093dcaf-b6b5-4d0a-bd9a-68173afda820')

`$.resolutionId` is the only reported key in the cluster, so the 200 status and every other modeled output member (appArn, appVersion, status) match the recording; only the generated handle's shape diverges. The recorded UUID value itself is per-run and is NOT the requirement — the requirement is the shape class of the handle AWS mints.

Emulator source backing the diagnosis:
  services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/resolve_app_version_resources.rs:194-201 — the handler returns `resolution.resolution_id.clone()` from `store.start_resolution(...)`.
  services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:489 — `ResourceResolution::started_at` sets `resolution_id: mint_identifier()`.
  services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:1547-1551 — `mint_identifier()` returns `uuid::Uuid::new_v4().hyphenated().to_string()` (36 characters, per MINTED_IDENTIFIER_CHARACTERS at state.rs:142), the same minter used for ARN id segments.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture resiliencehub-app-version-draft-composition.
2. Create an application and compose its draft version as the fixture does, then at step task#12 POST /resolve-app-version-resources with that `appArn` and `appVersion`.
3. Observe HTTP 200 with a body whose `appArn`, `appVersion` and `status` ("Pending") match the recorded AWS response, and whose `resolutionId` is a bare hyphenated UUID (e.g. 6093dcaf-b6b5-4d0a-bd9a-68173afda820).
4. Compare the `resolutionId` against the recorded AWS response's resolution handle: the handle AWS issues is not spelled as a raw 8-4-4-4-12 UUID, so the shape comparison fails while every other key passes.
5. The same cause reproduces at fixture resiliencehub-app-version-publish, step task#6 (resolve against a published `release` version).
