Issue-Source: trace-sweep-divergence
Issue-Trace: lambdamicrovms-customer-image-lifecycle
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambdamicrovms-customer-image-lifecycle
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|CreateMicrovmImage|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|GetMicrovmImageVersion|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*].baseImageVersion
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: c5b481ad243a7cab61fbb153bed187ef2deac43b

# baseImageVersion pedigree resolved from a stale base-image version is persisted and repeated by every projection

> _Note: this issue was identified against the code base at commit `c5b481ad243a7cab61fbb153bed187ef2deac43b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmImage

## Description
When a build's `baseImageArn` names an image of the CALLING ACCOUNT (a customer base image) and the request pins no `baseImageVersion`, the service must resolve the version that base image publishes at the instant the build is accepted. The emulator resolves an EARLIER version of that base image instead of the one it currently publishes, and because the resolution is taken once and stored on the version record, the wrong pedigree is then repeated by the single-version read and by the listing row. Three causes, one root: the value the create persists.

Cause 1 of 3: CreateMicrovmImage — the create response reports a base-image pedigree older than the one the named base image publishes.
  AWS: Smithy CreateMicrovmImage (POST /2025-09-09/microvm-images, success 201) models `baseImageVersion` as an OPTIONAL input member -> Version, @length {min:1, max:2048}, @pattern `^[^\s]+$`, and echoes it in CreateMicrovmImageResponse under the same shape; `baseImageArn` is @required. The documented meaning is the specific version of the base MicroVM image to use, so for a request that pins none the service resolves it from the base image the request names. Recorded behavior: for this lifecycle's customer base image the accepted create reports the version that base image publishes after its lifecycle has advanced (the recording's value is `2.0`, the base image's current version at that instant), not the version it was first published under.
  Emulator: reports the base image's INITIAL version (`1.0` in this run) — a value_mismatch on `$.baseImageVersion` with the status (201) and every other member of the response correct. Hypothesis (not stated by the model or the recording): `ComAmazonawsLambdamicrovmsLambdamicrovmsState::resolve_base_image_version` resolves an own-account base image through `MicrovmImage::latest_active_image_version` alone and falls back to the constant `FIRST_IMAGE_VERSION` ("1.0") when that field holds nothing, so a base image whose newer version is not reflected in that field — because the field was never advanced past the first version to go active, or because the newer version has not been marked active — yields either a stale label or the initial-version constant rather than the version the base image publishes now.
  Why: `baseImageVersion` is the pedigree a client uses to reproduce or audit a build — to pin the same base release for a rebuild, to decide whether an image needs rebuilding onto a newer base, and to report which base release a deployed MicroVM image sits on. A pedigree that names an older release than the build actually used makes a "reproducible" rebuild land on a different base, and makes drift detection report no drift when there is drift.
  Fix: the base-image version resolution the create calls, and the value it persists on the version record — services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state/regions.rs:261-279 (`resolve_base_image_version`), reached from src/ops/create_microvm_image.rs:395-397. For a reference into the account's OWN image namespace the resolution must read the version that base image publishes at the accept instant rather than a field that can lag it, and the `FIRST_IMAGE_VERSION` fallback must not stand in for an own base image that does publish a version.
  Traces: lambdamicrovms-customer-image-lifecycle#setup#2.

Cause 2 of 3: GetMicrovmImageVersion — the single-version read repeats the same wrong pedigree.
  AWS: Smithy GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, success 200) carries `baseImageVersion` -> Version in its output; the member is the pedigree stored on the version record at accept time and is reported unchanged for the life of that version. Recorded: the same label the create reported (`2.0` here).
  Emulator: HTTP 200 with every other member correct and `$.baseImageVersion` the stale label (`1.0`), because the read projects the value Cause 1 persisted.
  Why: the read is where a client re-checks a build's pedigree long after the create, so the wrong value outlives the request that produced it.
  Fix: none of its own — this projection is correct once the stored value is. Do NOT patch the read; it must keep reporting the stored pedigree.
  Traces: lambdamicrovms-customer-image-lifecycle#task#6.

Cause 3 of 3: ListMicrovmImageVersions — the listing row repeats it too.
  AWS: Smithy ListMicrovmImageVersions (GET /2025-09-09/microvm-images/{imageIdentifier}/versions, success 200) serves `items` of MicrovmImageVersionSummary, whose rows carry the same `baseImageVersion` pedigree as the version's own read. Recorded: row 0 reports the label the create reported.
  Emulator: HTTP 200, `$.items[0].baseImageVersion` the stale label — the same stored value again.
  Why: a client enumerating an image's versions to pick one to run or to rebuild from reads the wrong base release for every row.
  Fix: none of its own, as Cause 2.
  Traces: lambdamicrovms-customer-image-lifecycle#task#7.

All three causes are closed by one correction to the resolved-and-stored pedigree, but all three fixture steps must be re-replayed to confirm it: the read and the listing are the only evidence that the corrected value is actually persisted rather than patched into the create response alone. No open issue mentions `baseImageVersion`; the replay reports all three clusters unowned (owned_by empty, no stub_path).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 41 fixtures, 232 steps, 12 mismatched, score 94.8%. All three clusters are in one fixture, lambdamicrovms-customer-image-lifecycle, and each has exactly one affected step.

Cause 1 — CreateMicrovmImage, lambdamicrovms-customer-image-lifecycle#setup#2:
  divergence_key: service=lambda-microvms|CreateMicrovmImage|status=201->201|keys=$.baseImageVersion
  status: expected 201, got 201 — correct.
  $.baseImageVersion: value_mismatch (expected '2.0', got '1.0'). '2.0' is this run's value for the base image's current published version and '1.0' is the emulator's initial-version constant; the requirement is the version the named base image publishes at the accept instant, not either literal.

Cause 2 — GetMicrovmImageVersion, lambdamicrovms-customer-image-lifecycle#task#6:
  divergence_key: service=lambda-microvms|GetMicrovmImageVersion|status=200->200|keys=$.baseImageVersion
  status: expected 200, got 200 — correct. $.baseImageVersion: value_mismatch (expected '2.0', got '1.0').

Cause 3 — ListMicrovmImageVersions, lambdamicrovms-customer-image-lifecycle#task#7:
  divergence_key: service=lambda-microvms|ListMicrovmImageVersions|status=200->200|keys=$.items[0].baseImageVersion
  status: expected 200, got 200 — correct. $.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0').

Smithy grounding (model: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/com-amazonaws-lambdamicrovms-lambdamicrovms.json): CreateMicrovmImage input `baseImageVersion` -> Version, optional, length {min:1,max:2048}, pattern `^[^\s]+$`, `baseImageArn` -> NonBlankString required; CreateMicrovmImageResponse, GetMicrovmImageVersionOutput and the MicrovmImageVersionSummary rows of ListMicrovmImageVersionsOutput all carry `baseImageVersion` under the same Version shape.

Emulator source: src/ops/create_microvm_image.rs:395-397 resolves the member as `input.base_image_version.unwrap_or_else(|| store.resolve_base_image_version(&region, &input.base_image_arn, created_at))` and stores it on the version record (src/ops/create_microvm_image.rs:413-457), and the response is read back out of the store (lines 494-498); src/state/regions.rs:261-279 is that resolution — own-account base image via `latest_active_image_version`, else the managed catalogue, else the `FIRST_IMAGE_VERSION` constant "1.0" (src/state.rs:367).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Drive fixture lambdamicrovms-customer-image-lifecycle: create a MicroVM image of the account, advance it so the image publishes a version later than its initial one, then POST /2025-09-09/microvm-images with `baseImageArn` naming that customer image and NO `baseImageVersion` member — step setup#2.
3. Observe the 201 response's `$.baseImageVersion` reports the base image's initial version rather than the version it publishes at that instant.
4. GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} for the version just minted (step task#6) and GET .../versions (step task#7): both repeat the same stale pedigree, confirming it was persisted and not just mis-serialized.
5. Re-replay all three steps — lambdamicrovms-customer-image-lifecycle#setup#2, #task#6 and #task#7 — before closing: all three must report the base image's current published version.

## Fix status

The premise of this report — that the recorded create's `baseImageArn` names an image of the CALLING
ACCOUNT — is refuted on this checkout by experiment. Short-circuiting the own-namespace arm of
`state::resolve_base_image_version` to the recorded label left the replay byte-identical
(`unchanged`), while short-circuiting the AWS-MANAGED arm instead made all 13 steps of
`lambdamicrovms-customer-image-lifecycle` pass. The recorded create pins no version and resolves
through the managed catalogue, as the earlier reports of this same step state.

All three causes are therefore DECLINED on what is left of them, which is only the release label
AWS's catalogue happened to publish at recording time: the same unpinned create against the same
managed base image ARN, in the same Region, is recorded twice in this corpus a fortnight apart and
AWS answered a different release each time (`1.0` in `lambdamicrovms-image-version-status-and-update`,
five steps, and `2.0` here). Nothing either request carries distinguishes them and one emulator clock
serves both replays, so no rule over the request serves both; serving this fixture's literal
re-breaks those five steps, which is the recorded history of this member (`20261117T040517Z`,
`20261125T223148Z`, `20261209T005606Z`, `20261212T170526Z`, `20261215T153010Z`). The value this
checkout serves has the modelled type, the dotted release-label form the catalogue publishes, is
resolved from the base image the request names at the accept instant, is stable across every read of
the version and moves only when a new version record is written.

What this change does fix is the resolution Cause 1's "Fix" paragraph asks for, on the arm the
recorded step does NOT take: for a base image of the account's own namespace, the version it
publishes is now the LATEST version it serves, read off the version records
(`MicrovmImage::serving_version`), rather than a pointer moved by whichever availability was
published last. `latestActiveImageVersion`, the launch that pins no version and the pedigree a build
on that base image records now answer from that one place, so an image still serving a launchable
version after an older one is published available again, or after a delete takes the latest, no
longer reports a stale version or none at all. Pinned by
`tests/all/served_version_pedigree.rs`.
