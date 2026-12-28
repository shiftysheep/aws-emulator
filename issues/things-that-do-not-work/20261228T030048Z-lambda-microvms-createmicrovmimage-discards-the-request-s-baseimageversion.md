Issue-Source: trace-sweep-divergence
Issue-Trace: lambdamicrovms-customer-image-lifecycle
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambdamicrovms-customer-image-lifecycle
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|CreateMicrovmImage|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|GetMicrovmImageVersion|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*].baseImageVersion
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 05b1d58213f34858a44eb0635437d459432a65db

# lambda-microvms: CreateMicrovmImage discards the request's baseImageVersion and serves a hardcoded default

> _Note: this issue was identified against the code base at commit `05b1d58213f34858a44eb0635437d459432a65db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmImage

## Description
The emulator does not persist the caller-supplied `baseImageVersion` on a MicroVM image: CreateMicrovmImage echoes a fixed default instead of the value sent, and every later read of that image version keeps serving the wrong value. This is ONE defect with THREE causes, one per operation that exposes the member. All three must be closed.

Cause 1 of 3 — CreateMicrovmImage does not store/echo the request's baseImageVersion.
  AWS: Smithy (com-amazonaws-lambdamicrovms-lambdamicrovms) models CreateMicrovmImageRequest.baseImageVersion -> Version (@length min 1 max 2048, @pattern ^[^\s]+$) as an optional input member, and CreateMicrovmImageResponse carries the same `baseImageVersion` member (HTTP 201, POST /2025-09-09/microvm-images). AWS echoes back the version the caller supplied for the base image; it is caller-chosen input, not a server-assigned value.
  Emulator: HTTP 201 is correct, but $.baseImageVersion in the response is the literal '1.0' regardless of what was requested; the recorded step requested the image's base version and AWS returned '2.0' while the emulator returned '1.0'. The value looks like a hardcoded/default constant rather than the request field.
  Why: a client that creates an image pinned to a specific base-image version reads the response back and believes it is pinned to a different (older) base version. Any build/promotion logic keyed on baseImageVersion picks the wrong base image, and the mismatch is silent — no error, only a wrong value.
  Fix: the CreateMicrovmImage handler / image-state write path — copy the request's `baseImageVersion` into the stored image-version record (defaulting only when the member is absent) and serialize the stored value, not a constant.
  Traces: lambdamicrovms-customer-image-lifecycle#setup#2 ($.baseImageVersion: expected '2.0', got '1.0').

Cause 2 of 3 — GetMicrovmImageVersion reports the wrong baseImageVersion.
  AWS: Smithy GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, 200) returns `baseImageVersion` -> Version for the stored image version; a read-back returns exactly what create recorded.
  Emulator: HTTP 200 with $.baseImageVersion = '1.0' where the created image's base version was '2.0'.
  Why: the read-after-write contract is broken — a client cannot discover the base version it configured, so reconciliation loops see permanent drift against their desired state.
  Fix: the GetMicrovmImageVersion handler's projection of the stored image-version record (and the state it reads, per Cause 1).
  Traces: lambdamicrovms-customer-image-lifecycle#task#6.

Cause 3 of 3 — ListMicrovmImageVersions reports the wrong baseImageVersion in its summaries.
  AWS: Smithy ListMicrovmImageVersions (GET /2025-09-09/microvm-images/{imageIdentifier}/versions, 200) returns `items` -> MicrovmImageVersionSummaryList, whose entries carry the same baseImageVersion as the corresponding Get.
  Emulator: HTTP 200 with $.items[0].baseImageVersion = '1.0' instead of the created '2.0'.
  Why: enumeration-based clients (console listings, promotion pipelines that scan versions for a base image) mis-group every version under the wrong base version.
  Fix: the ListMicrovmImageVersions summary serializer, sourced from the same stored field as Cause 1.
  Traces: lambdamicrovms-customer-image-lifecycle#task#7.

Note: the version string '2.0' / '1.0' in the recorded steps is this fixture's value, not a requirement — the requirement is that the response member equals the `baseImageVersion` the caller passed to CreateMicrovmImage, for the life of that image version. No open issue covers this; the other open lambda-microvms issues (20261225T114821Z-... not-found message echo, 20261227T135259Z-... over-length path-label messages) are about error message text, not this state field.

## Evidence
Replay of trace set simparity-wire-aws-v1 (41 fixtures, 232 steps, 11 mismatched):

1) fixture lambdamicrovms-customer-image-lifecycle step setup#2 — CreateMicrovmImage
   expected status 201, actual status 201
   detail: $.baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key: service=lambda-microvms|CreateMicrovmImage|status=201->201|keys=$.baseImageVersion

2) fixture lambdamicrovms-customer-image-lifecycle step task#6 — GetMicrovmImageVersion
   expected status 200, actual status 200
   detail: $.baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key: service=lambda-microvms|GetMicrovmImageVersion|status=200->200|keys=$.baseImageVersion

3) fixture lambdamicrovms-customer-image-lifecycle step task#7 — ListMicrovmImageVersions
   expected status 200, actual status 200
   detail: $.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key: service=lambda-microvms|ListMicrovmImageVersions|status=200->200|keys=$.items[0].baseImageVersion

Status codes all match; only the baseImageVersion value diverges, and it diverges identically on create and on every subsequent read — i.e. the wrong value is written once at create time and faithfully served thereafter.

Smithy evidence: CreateMicrovmImageRequest.baseImageVersion (target Version, @length 1..2048, @pattern ^[^\s]+$) is an input member; CreateMicrovmImageResponse, GetMicrovmImageVersionOutput and the MicrovmImageVersionSummaryList entries all expose baseImageVersion.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or drive it by hand:
2. POST /2025-09-09/microvm-images with a body whose `baseImageVersion` is a non-default value (the fixture uses '2.0'), plus the required baseImageArn, buildRoleArn, codeArtifact and name.
3. Observe the 201 response: $.baseImageVersion comes back as '1.0' instead of the value sent.
4. GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} for the created version — $.baseImageVersion is still '1.0'.
5. GET /2025-09-09/microvm-images/{imageIdentifier}/versions — $.items[0].baseImageVersion is '1.0'.
6. Re-replay fixtures lambdamicrovms-customer-image-lifecycle#setup#2, #task#6 and #task#7 to confirm a fix; all three must pass.
