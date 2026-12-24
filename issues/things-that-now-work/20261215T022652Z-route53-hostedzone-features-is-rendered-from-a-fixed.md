Issue-Source: trace-sweep-divergence
Issue-Trace: route53-change-guardrail-occlusion-enable-disable
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-change-guardrail-occlusion-enable-disable route53-create-private-zone-preserves-vpc-association route53-get-dnssec-zone-id-length-bound route53-hosted-zone-comment-tags-and-not-found route53-reusable-delegation-set-from-zone-already-reusable-refused route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Related: 20261212T061815Z-route53-hosted-zone-features-subtree-is-unreadable-on.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 918b952ac02edb435df46500019c739d4d9234b0

# route53 HostedZone Features is rendered from a fixed table, not zone state

> _Note: this issue was identified against the code base at commit `918b952ac02edb435df46500019c739d4d9234b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZone

## Description
Every operation that returns a HostedZone structure (CreateHostedZone, GetHostedZone, UpdateHostedZoneComment) now renders the HostedZone.Features subtree from one fixed, hard-coded table instead of from the zone's stored feature state: the modeled AcceleratedRecoveryStatus member is never emitted at all, the per-guardrail Status values in ChangeGuardrails are constants that do not follow the zone's armed guardrails, and a zone whose recorded Features element is empty is served the same populated default block. 7 net-new causes, all in service route53, all reported by the replay with an EMPTY owner and no stub path.

Related but not covering: open issue 20261212T061815Z-route53-hosted-zone-features-subtree-is-unreadable-on.md reports the previous generation of this serializer (Features ABSENT entirely, HostedZoneTier absent, guardrails DISABLED) and open issue 20261209T094905Z-route53-rejected-requests-carry-the-wrong-error-class.md covers unrelated error-class text. Since that earlier issue was filed the emulator emits a Features element, so the replay no longer attributes any cluster below to it — the symptom has moved (an element that is present but constant, and a modeled member that is still missing) and the replay keys differ. A fixer closing that issue must still re-replay every step named here.

Cause 1 of 7: GetHostedZone reports the zone's armed Change Guardrails as DISABLED and omits AcceleratedRecoveryStatus, even across an explicit enable/disable sequence.
AWS: Smithy: GetHostedZone (GET /2013-04-01/hostedzone/{Id}, success 200) returns the required HostedZone, whose Features -> HostedZoneFeatures carries AcceleratedRecoveryStatus (enum: ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED), PublicDNSFallbackStatus, ChangeHistory, FailureReasons and ChangeGuardrails (@length min 1). ChangeGuardrail.Name (@required, enum NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK) and ChangeGuardrail.Status (@required, enum ENABLED | DISABLED) report the status the zone actually holds; the doc on ChangeGuardrail states Route 53 checks each ChangeResourceRecordSets request against every guardrail that is turned on. The recording shows AcceleratedRecoveryStatus present with the zone's accelerated-recovery state and the NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK entries with Status ENABLED, before and after the guardrail toggles the fixture performs.
Emulator: $.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus is missing (got None), and the NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK entries come back Status DISABLED at every one of the fixture's four read points, i.e. the list is a constant that the toggles never move.
Why: the guardrails are exactly what decides whether a later ChangeResourceRecordSets is refused, so a client reading them sees protection as off while it is on; it submits an NS change it expects to be applied and gets an unexplained refusal, and safety tooling that gates on "guardrails armed" declines to proceed on a zone that is in fact protected. With AcceleratedRecoveryStatus absent a client cannot tell ENABLED from a transitional ENABLING/DISABLING state, so a poll for convergence never terminates.
Fix: the GetHostedZone handler's HostedZone/Features serializer plus the per-zone feature state it reads — each guardrail entry's Status and AcceleratedRecoveryStatus must come from the state UpdateHostedZoneFeatures writes, not from a fixed table.
Traces: route53-change-guardrail-occlusion-enable-disable#task#3 (cluster also covers #task#5, #task#7, #task#12).

Cause 2 of 7: CreateHostedZone serves a populated default Features block for a private zone whose recorded Features element is empty.
AWS: Smithy: CreateHostedZone returns 201 with the HostedZone structure; Features is an optional member whose contents describe the features the zone actually has. Recorded behavior only: for a private hosted zone created with a VPC association, the recorded 201 body carries a Features element with no feature content asserted (empty), i.e. none of PublicDNSFallbackStatus / ChangeHistory / ChangeGuardrails is reported for that zone.
Emulator: $.CreateHostedZoneResponse.HostedZone.Features comes back as the fixed block {PublicDNSFallbackStatus: DISABLED, ChangeHistory: {Status: DISABLED}, ChangeGuardrails: {ChangeGuardrail: [NS_OCCLUSION_CHECK DISABLED, NS_FORMAT_CHECK ENABLED, ALIAS_TARGET_CHECK DISABLED, ACTIVE_RECORD_CHECK DISABLED, ACTIVE_DELEGATION_CHECK DISABLED]}} (type_mismatch against the empty element).
Why: a client is told a private zone has a change-guardrail configuration and a change-history feature that it does not have. Inventory and drift tooling records features for a zone where AWS reports none, then tries to read or toggle them and gets refusals; a guardrail reported ENABLED on a zone that has no guardrails misleads record-change validation in the opposite direction from cause 1.
Fix: the CreateHostedZone handler's HostedZone serializer and the feature state it seeds — the Features content must be derived from the zone being created (private vs public, tier), not emitted as one constant for every zone.
Traces: route53-create-private-zone-preserves-vpc-association#task#2.

Cause 3 of 7: CreateHostedZone omits AcceleratedRecoveryStatus and reports the zone's armed guardrails as DISABLED.
AWS: Smithy: HostedZoneFeatures.AcceleratedRecoveryStatus -> AcceleratedRecoveryStatus enum; ChangeGuardrail.Status -> ENABLED | DISABLED, both members @required. The recorded 201 body for this zone carries AcceleratedRecoveryStatus (DISABLED for a freshly created zone with accelerated recovery off) and reports NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK with Status ENABLED.
Emulator: $.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus is missing (got None) and both of those guardrail entries come back Status DISABLED.
Why: the create response is the only place many clients read the new zone's posture from, so the caller starts with no accelerated-recovery status at all and an inverted guardrail picture, and every later decision it makes about record changes is taken against that wrong model.
Fix: the CreateHostedZone handler's HostedZone/Features serializer — emit AcceleratedRecoveryStatus from the zone's seeded feature state and render each guardrail Status from the same state the read path uses.
Traces: route53-get-dnssec-zone-id-length-bound#setup#1.

Cause 4 of 7: CreateHostedZone omits the AcceleratedRecoveryStatus member from Features.
AWS: Smithy: HostedZoneFeatures.AcceleratedRecoveryStatus -> enum AcceleratedRecoveryStatus, documented "The current status of accelerated recovery for the hosted zone." The recorded 201 body reports it as DISABLED for a zone created without accelerated recovery.
Emulator: $.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus is missing (expected the zone's status, got None).
Why: a client cannot distinguish "accelerated recovery is off" from "this API does not report accelerated recovery"; code that reads the zone, inspects the member and writes it back drops it, and a converge-then-poll loop on UpdateHostedZoneFeatures has nothing to poll.
Fix: the CreateHostedZone handler's Features serializer — render the member unconditionally from the zone's feature state.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#1.

Cause 5 of 7: GetHostedZone omits the AcceleratedRecoveryStatus member from Features.
AWS: Smithy: GetHostedZone's HostedZone.Features -> HostedZoneFeatures.AcceleratedRecoveryStatus, same enum as above; the recorded 200 bodies report it (DISABLED for these zones) on every read of the zone's lifetime.
Emulator: $.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus is missing on both read points of the fixture.
Why: the read path is where a client re-checks feature state after a toggle, so with the member absent the accelerated-recovery feature is unobservable and a client either fails or assumes a value.
Fix: the GetHostedZone handler's Features serializer, sharing one serialization path with the create path.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#3 (cluster also covers #task#13).

Cause 6 of 7: UpdateHostedZoneComment omits the AcceleratedRecoveryStatus member from the HostedZone it echoes.
AWS: Smithy: UpdateHostedZoneComment returns 200 with the HostedZone structure, i.e. the same HostedZone/Features rendering as the create and read paths; the recorded 200 body carries Features.AcceleratedRecoveryStatus (DISABLED for this zone).
Emulator: $.UpdateHostedZoneCommentResponse.HostedZone.Features.AcceleratedRecoveryStatus is missing (got None).
Why: a client that updates a comment and uses the echoed HostedZone as its new cached copy silently loses the feature member, so a later write-back or drift comparison against a real AWS read reports a spurious difference.
Fix: the UpdateHostedZoneComment handler's HostedZone serializer — it must use the shared Features serialization rather than its own partial copy.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#12.

Cause 7 of 7: GetHostedZone reports positions 2 and 3 of ChangeGuardrails as DISABLED and omits AcceleratedRecoveryStatus on an unrelated zone read path.
AWS: Smithy: ChangeGuardrail{Name, Status} both @required, ChangeGuardrailStatus ENABLED | DISABLED; HostedZoneFeatures.AcceleratedRecoveryStatus as above. The recorded 200 bodies report the second and third ChangeGuardrail entries (NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK in the sibling fixture's named body) with Status ENABLED and carry AcceleratedRecoveryStatus DISABLED.
Emulator: $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[1].Status and [2].Status come back DISABLED and AcceleratedRecoveryStatus is missing, on five steps spanning two fixtures — confirming the block is a constant independent of the zone and of the request path (plain, presigned and ISO-8859-1-header requests all get it).
Why: same client consequence as cause 1, reached through a different fixture: protection that is on reads as off, so record-change tooling mispredicts whether ChangeResourceRecordSets will be refused.
Fix: the GetHostedZone HostedZone/Features serializer plus the per-guardrail status stored on the hosted zone.
Traces: route53-reusable-delegation-set-from-zone-already-reusable-refused#task#3 (cluster also covers route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5, #task#8, #task#9, #task#10).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 80 fixtures replayed, 566 steps, 519 passed, 47 mismatched, 0 errored, 0 blocked, score 91.7%, emulator_up=true, bootstrap_signal=false, 30 divergence clusters. All 7 clusters bundled here are verdict=mismatch on service route53, reported with owned_by=[] and stub_path="".

1) Cause 1 — route53-change-guardrail-occlusion-enable-disable#task#3, GetHostedZone, 200->200 (cluster also covers #task#5, #task#7, #task#12):
   "$.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)"
   "$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_DELEGATION_AUTHORITY_CHECK\"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')"
   "$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_FORMAT_CHECK\"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')"

2) Cause 2 — route53-create-private-zone-preserves-vpc-association#task#2, CreateHostedZone, 201->201:
   "$.CreateHostedZoneResponse.HostedZone.Features: type_mismatch (expected '', got {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}})"
   The same constant block is what the owned GetHostedZone cluster on this fixture (#task#4) shows, so it is one shared default emitted by both paths.

3) Cause 3 — route53-get-dnssec-zone-id-length-bound#setup#1, CreateHostedZone, 201->201:
   "$.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)"
   "$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_DELEGATION_AUTHORITY_CHECK\"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')"
   "$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name=\"NS_FORMAT_CHECK\"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')"

4) Cause 4 — route53-hosted-zone-comment-tags-and-not-found#task#1, CreateHostedZone, 201->201:
   "$.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)"

5) Cause 5 — route53-hosted-zone-comment-tags-and-not-found#task#3, GetHostedZone, 200->200 (cluster also covers #task#13):
   "$.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)"

6) Cause 6 — route53-hosted-zone-comment-tags-and-not-found#task#12, UpdateHostedZoneComment, 200->200:
   "$.UpdateHostedZoneCommentResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)"

7) Cause 7 — route53-reusable-delegation-set-from-zone-already-reusable-refused#task#3, GetHostedZone, 200->200 (cluster also covers route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5, #task#8, #task#9, #task#10):
   "$.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)"
   "$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[1].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')"
   "$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[2].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')"

No status code, error code or error message diverges in this bundle: every cluster is a 200/201 success whose HostedZone.Features content is wrong. The 'DISABLED' and 'ENABLED' values quoted above are the recorded feature state for those zones, not literals a fixer should hard-code — the requirement is that each value is read from the zone's stored feature state (seeded at CreateHostedZone, mutated by UpdateHostedZoneFeatures).

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json):
- com.amazonaws.route53#HostedZone {Id @required, Name @required, CallerReference @required, Config, ResourceRecordSetCount, LinkedService, Features -> HostedZoneFeatures, doc "The features configuration for the hosted zone, including accelerated recovery settings and status information."}
- com.amazonaws.route53#HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}
- com.amazonaws.route53#AcceleratedRecoveryStatus enum [ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED]
- com.amazonaws.route53#ChangeGuardrail {Name @required -> ChangeGuardrailName, Status @required -> ChangeGuardrailStatus}; ChangeGuardrailName [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK]; ChangeGuardrailStatus [ENABLED, DISABLED]; ChangeGuardrails is a list with xmlName ChangeGuardrail
- ChangeGuardrail doc: Route 53 checks each ChangeResourceRecordSets change "against every guardrail that is turned on" and rejects the whole request when a check fails — which is why a misreported Status changes client behavior.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay wire trace set simparity-wire-aws-v1 against it.
3. Cause 1: fixture route53-change-guardrail-occlusion-enable-disable, step task#3 (same cluster: task#5, task#7, task#12) — GetHostedZone on the zone whose NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK guardrails are armed and toggled during the fixture; Features.AcceleratedRecoveryStatus is absent and both guardrails read DISABLED at every read point.
4. Cause 2: fixture route53-create-private-zone-preserves-vpc-association, step task#2 — CreateHostedZone for a private zone with a VPC association; the recorded Features element carries no feature content, the emulator returns the fixed PublicDNSFallbackStatus/ChangeHistory/5-guardrail block.
5. Cause 3: fixture route53-get-dnssec-zone-id-length-bound, step setup#1 — CreateHostedZone; Features.AcceleratedRecoveryStatus absent and the two armed guardrails read DISABLED.
6. Cause 4: fixture route53-hosted-zone-comment-tags-and-not-found, step task#1 — CreateHostedZone; Features.AcceleratedRecoveryStatus absent.
7. Cause 5: same fixture, step task#3 (same cluster: task#13) — GetHostedZone; Features.AcceleratedRecoveryStatus absent.
8. Cause 6: same fixture, step task#12 — UpdateHostedZoneComment; the echoed HostedZone.Features has no AcceleratedRecoveryStatus.
9. Cause 7: fixture route53-reusable-delegation-set-from-zone-already-reusable-refused, step task#3 (same cluster: route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5, #task#8, #task#9, #task#10) — GetHostedZone; guardrail positions 2 and 3 read DISABLED and AcceleratedRecoveryStatus is absent.
10. Diff each response body against the fixture's recorded body.
