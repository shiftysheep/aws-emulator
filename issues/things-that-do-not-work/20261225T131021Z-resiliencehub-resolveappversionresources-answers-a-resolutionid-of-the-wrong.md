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
Issue-Commit: 9b7c7f525f72747c43a9bf2e2a9e58892383a468

# resiliencehub ResolveAppVersionResources answers a resolutionId of the wrong form

> _Note: this issue was identified against the code base at commit `9b7c7f525f72747c43a9bf2e2a9e58892383a468`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
Cause 1 of 1: ResolveAppVersionResources answers HTTP 200 with a `resolutionId` whose value does not match the resolution handle the recorded AWS response carries for the same call, on both a draft-version resolve and a release-version resolve.
  AWS: Smithy: ResolveAppVersionResources (restJson1, POST /resolve-app-version-resources, success 200) output members appArn (required), appVersion (required), resolutionId (required, target String255, @length 1..255, NO @pattern) and status (required, ResourceResolutionStatusType: Failed|InProgress|Pending|Success). The model states no format for the handle, so the requirement here is recorded behavior only: the recorded AWS 200 response's `resolutionId` is the handle AWS mints for that resolution, and the replay harness asserts the recorded shape of that value. The other asserted keys of the response (appArn, appVersion, status) match, so only the handle's form is at issue.
  Emulator: answers 200 with a freshly minted canonical 36-character UUID — `state::MINTED_IDENTIFIER_CHARACTERS` (src/state.rs:142) spells every server-generated identifier of this service as the 8-4-4-4-12 UUID form, and `ResolveAppVersionResources::handle` returns `resolution.resolution_id` straight from `store.start_resolution(...)`. Replay detail: `$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got 'f3252ed4-abd0-4e65-bde6-913f91a5cd46')` — the hex digits of that one value are per-run and are NOT the requirement; the form of the handle is.
  Hypothesis: the service mints this handle with the same generic UUID minter it uses for ARN id segments, rather than with the resolution-handle form AWS hands back, so every resolution handle this service issues (and therefore every later read keyed by it, e.g. DescribeAppVersionResourcesResolutionStatus / ListAppVersionResources) is spelled differently from AWS's.
  Why: a client that persists, logs or pattern-checks a resolutionId, or that correlates the handle returned by a resolve with the handle reported by a later resolution-status read, sees handles of a shape AWS never issues; code that parses or validates the handle's form rejects the emulator's value even though the status flow is right.
  Fix: the resolution-handle minting in the ResolveAppVersionResources path — `start_resolution` in src/state.rs and the identifier minter it uses (`MINTED_IDENTIFIER_CHARACTERS`, src/state.rs:133-142) — so that the handle is spelled the way the recording shows; the handler itself (src/ops/resolve_app_version_resources.rs:196-201) needs no other change, and the same handle must then be accepted by the resolution-status readers.
  Traces: resiliencehub-app-version-draft-composition#task#12 and resiliencehub-app-version-publish#task#6 (one cluster, two fixtures).

Not owned by an existing issue: the only open resiliencehub-family issues are against resiliencehubv2 operations (TagResource, GetTestTemplate) and carry no replay key for these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 99 steps, 87 passed, 12 mismatched).

divergence_key: service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId
  representative: fixture resiliencehub-app-version-draft-composition, step task#12
  also affected: resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6 (affected_count 2)
  expected_status 200, actual_status 200
  detail: $.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got 'f3252ed4-abd0-4e65-bde6-913f91a5cd46')

`$.resolutionId` is the only diverging key: the 200 status and the response's appArn/appVersion/status agree with the recording.
Code: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/resolve_app_version_resources.rs:193-201 (`store.start_resolution(...)`, `resolution_id` returned verbatim) and src/state.rs:133-142 (every minted identifier spelled as a 36-character UUID).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture resiliencehub-app-version-draft-composition up to step task#12: create an application, compose its draft (app components + mapped resources), then POST /resolve-app-version-resources with that `appArn` and appVersion "draft".
3. Observe the 200 response: appArn, appVersion and status ("Pending") agree with the recorded AWS response, but `resolutionId` is a bare 8-4-4-4-12 UUID, which is not the form the recorded AWS response's resolutionId takes.
4. Repeat with fixture resiliencehub-app-version-publish step task#6 (resolve against the published/release version) — same divergence, so it is not specific to the draft version.
