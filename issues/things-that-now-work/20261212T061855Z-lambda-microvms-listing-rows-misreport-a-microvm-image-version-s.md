Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-version-delete
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-version-delete
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*]
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 7a528766828a32bb0abb56f967f9f18e5b577ee5

# Listing rows misreport a MicroVM image version's availability status and tags

> _Note: this issue was identified against the code base at commit `7a528766828a32bb0abb56f967f9f18e5b577ee5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMicrovmImageVersions

## Description
Shared fault: the row ListMicrovmImageVersions projects for a stored version misreports two members of that version's record — its availability `status` and its `tags`. Both come from the stored version record rather than from the listing's serializer, and both are wrong for every version the image holds, so the whole listing is unreliable as a view of version availability and ownership. Two causes, both observed in one listing row of one replayed step.

Cause 1 of 2: `$.items[*].status` — a version is forced INACTIVE when a newer version becomes active.
  AWS: Smithy: ListMicrovmImageVersions (GET /2025-09-09/microvm-images/{imageIdentifier}/versions, @readonly, @paginated items=items, success 200); each `items` entry is a `MicrovmImageVersionSummary` whose `status` member (target `MicrovmImageVersionStatus`, enum ACTIVE | INACTIVE, @required) is documented "The availability status of the version: ACTIVE (can be used by RunMicrovm) or INACTIVE (blocked from launching new MicroVMs)". The only operation modeled to change it is UpdateMicrovmImageVersion ("Updates the status of a specific MicroVM image version", input `status` @required), and the image-level member is named `latestActiveImageVersion` — "the LATEST active version" — which presupposes that more than one version of an image may be ACTIVE at a time. The model states no "exactly one ACTIVE version" invariant. The recording confirms it: after a newer version of the image has been built and become the latest active one, the older version is still listed ACTIVE.
  Emulator: answers 200 and lists that older version as INACTIVE. This service's state enforces an invented invariant — "`MicrovmImageVersionStatus` marks exactly one version ACTIVE" — in two places, each of which STEPS THE PREVIOUS VERSION DOWN to INACTIVE as a side effect of another version becoming active: the build-settle path in `materialize_due` (a newly successful build takes `latest_active_image_version` and sets the former holder's `status` to INACTIVE) and `MicrovmImage::publish_version_status` (the same step-down on an UpdateMicrovmImageVersion that publishes ACTIVE).
  Why: `status` is the launch-eligibility flag — INACTIVE means "blocked from launching new MicroVMs". A client that keeps several versions of an image launchable (a canary version beside the stable one, or a pinned version its callers still request) is told by the listing that every version but the newest is blocked. It therefore refuses to launch from a version AWS would launch from, drains or deletes versions it believes are already out of service, and a rollback path that pins an older ACTIVE version looks unavailable. The error is silent — a 200 with wrong data — and it also propagates into `updatedAt`, which the step-down rewrites on a version nobody updated.
  Fix: this service's state, in the two step-down branches: moving `latest_active_image_version` must not write any other version's `status`. A version's status must change only when UpdateMicrovmImageVersion publishes one for THAT version (and when its own delete takes it out of service). The listing handler needs no change — it faithfully projects the stored `status`.
  Traces: lambda-microvms-image-version-delete#task#10 (expected `$.items[1].status` 'ACTIVE', got 'INACTIVE'; status 200 both sides). Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 2488-2499 (build-settle step-down in `materialize_due`) and 1817-1861 (`MicrovmImage::publish_version_status`, step-down at 1841-1852); projection at services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/list_microvm_image_versions.rs line 390.

Cause 2 of 2: `$.items[*].tags` — the row omits the version's tag set.
  AWS: Smithy: `MicrovmImageVersionSummary$tags` (target `Tags`, map of `TagKey` @length 1..128 to `TagValue` @length 0..256, OPTIONAL) — documented "Key-value pairs associated with the version." The model does not say where that tag set comes from, so for the sourcing rule: recorded behavior only. The recording shows the listed version's row carrying a non-empty `tags` map — the tag set associated with the MicroVM image resource holding the version (a version carries no ARN of its own, so the image is the taggable resource).
  Emulator: answers 200 and writes no `tags` member on the row. The handler projects it (`payload_of` writes `tags: crate::state::wire_map(&version.tags)`, and `wire_map` omits an empty map instead of serializing `{}`), but `MicrovmImageVersion::tags` is never populated: the state defines a version's tag set as disjoint from its image's and documents that "a minted version starts with none and every projection of it reports no `tags` member until something tags the version itself", while the tagging operations address image ARNs only. The map is therefore empty for every version in every listing.
  Why: a client enumerating an image's versions to build a tag-based inventory, to allocate cost per version, or to decide access from tags reads every version as untagged, so tag-filtered queries return nothing and "must be tagged" gates fail against the emulator while passing against AWS.
  Fix: the same component as Cause 1 — this service's state, specifically the tag set a version record resolves (the `MicrovmImageVersion::tags` field and the rule that fills it from the image resource holding the version). The listing's serializer already writes the member whenever the stored map is non-empty.
  Traces: lambda-microvms-image-version-delete#task#10 (the same cluster and step: the expected `$.items[1]` object carries a `tags` map, the emulator's row carries none). Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 1661-1668 and 2952-2960; services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/list_microvm_image_versions.rs line 409.

Both causes must be closed before this issue is submitted; they share the one replay unit lambda-microvms-image-version-delete#task#10.

Not covered by the open lambda-microvms issues: 20261209T005606Z-lambda-microvms-microvm-image-base-image-pedigree-resolves-to-a.md carries only the `$.baseImageVersion` keys (stale base-image pedigree), and 20261209T130605Z-lambda-microvms-version-absence-and-port-range-refusals-answer-the.md carries only the version-absence 404 and port-range 400 refusal keys; neither carries this step's `$.items[1]` status/tags key. 20261107T201003Z (endpoint TLS) and 20261109T152104Z (CloudFormation resource type) are unrelated. The companion fault on UpdateMicrovmImageVersion's own `$.tags` member is filed separately because it was reported under a different service token.

## Evidence
Replay of trace set simparity-wire-aws-v1 (150 steps, 142 passed, 8 mismatched, score 94.7%), fixture `lambda-microvms-image-version-delete`, step task#10 ListMicrovmImageVersions — verdict mismatch, expected status 200, actual status 200; detail: `$.items[1]: missing`, i.e. the whole second row diverges from the recorded summary.

Expected (AWS, recorded) for that row: `status` 'ACTIVE' and a non-empty `tags` map, alongside `state` 'SUCCESSFUL' and the version's configuration members (which match).
Actual (emulator) for the same row (same `imageArn`/`imageVersion`, so the same version): `status` 'INACTIVE', and no `tags` member — the configuration members, `state` 'SUCCESSFUL' and the timestamps are present and agree.

Status-line evidence: HTTP 200 on both sides; no error code and no error message is involved, so nothing about the error envelope diverges. The divergence is two members of a success body: a version reported as blocked from launching when AWS reports it launchable, and an omitted tag map. The recorded tag pair and version label are this run's data; the requirements are (a) a version's `status` changes only when that version's status is published (or its own delete takes it out of service), never as a side effect of another version becoming active, and (b) a version row reports the tag set associated with the version.

Corroboration in the checkout: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 2488-2499 comment the invented rule verbatim — "A newly successful build becomes the image's active version, and the previous one steps down: `MicrovmImageVersionStatus` marks exactly one version ACTIVE" — and lines 1661-1668 fix a version's tag map empty for its whole life.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `lambda-microvms-image-version-delete` of trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Reach step task#10: GET /2025-09-09/microvm-images/{imageIdentifier}/versions (ListMicrovmImageVersions) for the fixture's image, after a second version of that image has been built and settled.
3. Inspect `$.items[1]` (the older version's row, the listing being newest-first): the emulator reports `status` 'INACTIVE' where the recording has 'ACTIVE', and writes no `tags` member where the recording has the version's tag map.
4. Equivalently by hand: create a MicroVM image with tags, let its first version's build settle (it becomes ACTIVE), build a second version and let it settle, then list the image's versions — the first version has been silently flipped to INACTIVE and no row carries `tags`. The same flip is reachable through UpdateMicrovmImageVersion(status=ACTIVE) on the newer version.
5. After the fix, re-replay lambda-microvms-image-version-delete#task#10; the older version's row must still report `status` 'ACTIVE' and must carry the version's associated tag set. Both causes must pass on that one step.
