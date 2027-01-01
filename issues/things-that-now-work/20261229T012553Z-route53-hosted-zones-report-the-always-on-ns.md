Issue-Source: trace-sweep-divergence
Issue-Trace: record-change-list-record-name-length-bound
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: record-change-list-record-name-length-bound record-change-list-submitted-time-pattern-bounds record-protection-list-zone-id-and-start-name-length-bounds route53-advanced-zone-change-history-batch-and-record-changes route53-reusable-delegation-set-from-zone-already-reusable-refused route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone route53-change-guardrail-occlusion-enable-disable route53-hosted-zone-tier-change-refusals-and-dry-run route53-deactivate-ksk-name-length-on-own-zone route53-get-dnssec-zone-id-length-bound route53-hosted-zone-change-batch-id-length-bounds route53-record-geoproximity-location-refusals route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[*].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[*].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Related: 20261228T023857Z-route53-create-responses-announce-a-location-header-the.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 77963a982db5658190dae7f6a2cb4779b86b38db

# route53 hosted zones report the always-on NS change guardrails as DISABLED on create, read and list

> _Note: this issue was identified against the code base at commit `77963a982db5658190dae7f6a2cb4779b86b38db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
FIVE net-new wire causes in service route53, all one fault seen from five different entry points: the two change guardrails Route 53 manages itself (NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK) are reported with Status DISABLED on every hosted zone the emulator serves, where AWS reports them ENABLED. Each cause below is a separate replayed fixture step and ALL FIVE must be closed before submitting.

Context on prior issues: the open BEHAVIORAL issue 20261228T194412Z-route53-2-net-new-causes-the-always-on.md describes the same guardrail-default defect from the behavioral suite, but it carries only behavioral check ids and NO wire replay keys, so none of the five fixture steps below are replayed by it; this issue is what binds the fault to the recorded wire corpus. The resolved issues 20261213T030807Z-route53-createhostedzone-ignores-request-changeguardrails-and-serves-a.md and 20261217T123620Z-route53-hostedzone-features-on-read-and-comment-update.md moved Features off a fixed table onto zone state; these causes are the DEFAULT guardrail statuses that derivation now produces, and a resolved issue covers nothing.

Cause 1 of 5: CreateHostedZone's response reports the two always-on NS guardrails DISABLED for a zone created with no ChangeGuardrails in the request.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) HostedZone.Features -> HostedZoneFeatures.ChangeGuardrails (list, @length min 1) of ChangeGuardrail {Name required -> ChangeGuardrailName [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK], Status required -> ChangeGuardrailStatus (ENABLED = the guardrail is turned on, DISABLED = it is turned off)}. ChangeGuardrail's documentation states Route 53 checks each ChangeResourceRecordSets change against every guardrail that is turned on and rejects the whole request naming the guardrail that failed, and that the tier of the hosted zone determines which guardrails it includes and which ones can be turned on. For the default statuses: recorded behavior only — the recording shows a 201 CreateHostedZone response in which the NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK entries of Features.ChangeGuardrails both carry Status ENABLED, because those two checks are managed by Route 53 and are always in force, while NS_OCCLUSION_CHECK and the remaining guardrails default to DISABLED.
Emulator: the 201 response carries the same guardrail entries but with Status DISABLED for both of them (positionally, ChangeGuardrail[1].Status and ChangeGuardrail[2].Status came back 'DISABLED' where 'ENABLED' was recorded). Status is otherwise correct, so only the guardrail statuses diverge.
Why: a client reads the guardrail posture straight off the create response to decide which record changes it must expect to be rejected and which guardrails it still has to turn on. Told that both always-on NS checks are off, it either tries to enable them — which Route 53 refuses, because they are managed by Route 53 — or assumes a malformed Route 53 NS value will be accepted, and it never learns which guardrail will actually reject its change batch.
Fix: the hosted-zone feature state initialised by the CreateHostedZone handler (services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/create_hosted_zone.rs and the hosted-zone feature state it writes in src/state.rs) — NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK must be initialised ENABLED for a zone created without ChangeGuardrails.
Traces: record-change-list-record-name-length-bound#setup#1, and the same step in record-change-list-submitted-time-pattern-bounds#setup#1, record-protection-list-zone-id-and-start-name-length-bounds#setup#1, route53-advanced-zone-change-history-batch-and-record-changes#task#1.

Cause 2 of 5: GetHostedZone reports the two always-on NS guardrails DISABLED on such a zone.
AWS: same Smithy shapes as Cause 1; recorded behavior only for the values — the recorded 200 GetHostedZone body reports Features.ChangeGuardrails with NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK both ENABLED.
Emulator: the 200 read reports Status 'DISABLED' for both (ChangeGuardrail[1].Status and ChangeGuardrail[2].Status).
Why: the read path is where a client polls the guardrail posture after any change; it is told no NS guardrail is in force on a zone where both are permanently on, so every decision it derives from that read is wrong and it cannot detect the refusal class those guardrails produce.
Fix: the GetHostedZone projection of HostedZone.Features (src/ops/get_hosted_zone.rs) over the same state defect as Cause 1 — the read must project the zone's real, Route 53-managed guardrail statuses.
Traces: route53-advanced-zone-change-history-batch-and-record-changes#task#3, plus route53-reusable-delegation-set-from-zone-already-reusable-refused#task#3 and route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5/#task#8/#task#9/#task#10.

Cause 3 of 5: the always-on NS guardrails stay DISABLED across guardrail toggling and across a hosted-zone tier change.
AWS: same Smithy shapes; recorded behavior only — after UpdateHostedZoneFeatures toggles NS_OCCLUSION_CHECK, and after a move to ADVANCED and back to STANDARD, GetHostedZone still reports ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status = ENABLED and ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status = ENABLED, because those two are not tier-gated and are not client-controllable.
Emulator: both read 'DISABLED' after each of those transitions, so whatever the client does to the zone's features, the two managed guardrails never come on.
Why: a client that enables a guardrail and re-reads the zone sees a posture in which the managed checks are permanently off; it concludes a tier move or a feature update switched them off, which is a state AWS never produces.
Fix: the hosted-zone feature update / tier-change paths (src/ops/update_hosted_zone_features.rs and the tier-update handler) must preserve the two managed guardrails as ENABLED rather than rewriting the guardrail table from defaults.
Traces: route53-change-guardrail-occlusion-enable-disable#task#3, and task#5, task#7, task#12 of the same fixture, plus route53-hosted-zone-tier-change-refusals-and-dry-run#task#6.

Cause 4 of 5: the same two guardrails are DISABLED in the CreateHostedZone response when they are matched by name rather than position.
AWS: same Smithy shapes; recorded behavior only — ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status and ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status are both ENABLED in the recorded 201 body.
Emulator: both are 'DISABLED'.
Why: as Cause 1 — the zone is born with no NS guardrail in force.
Fix: as Cause 1, the create-path feature initialisation.
Traces: route53-deactivate-ksk-name-length-on-own-zone#setup#1, plus route53-get-dnssec-zone-id-length-bound#setup#1, route53-hosted-zone-change-batch-id-length-bounds#setup#1, route53-hosted-zone-tier-change-refusals-and-dry-run#setup#1.

Cause 5 of 5: the same create-response divergence on the zones used by the record routing-policy and geoproximity fixtures.
AWS: same Smithy shapes; recorded behavior only — NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK are ENABLED in the recorded 201 CreateHostedZone body.
Emulator: both 'DISABLED'. This same step additionally announces a Location header for the created zone that the emulator does not serve; that part of the step is already owned by open issue 20261228T023857Z-route53-create-responses-announce-a-location-header-the.md and is NOT part of this issue — only the guardrail statuses are.
Why: as Cause 1.
Fix: as Cause 1, the create-path feature initialisation.
Traces: route53-record-geoproximity-location-refusals#task#1 and route53-record-routing-policy-change-batch-refusals#task#1.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 852/894 steps passed (95.3%), bootstrap_signal=false, emulator_up=true, 18 divergence clusters of which these five carry no stub_path and no owned_by.

Cause 1 — fixture record-change-list-record-name-length-bound, step setup#1, CreateHostedZone, expected 201 / actual 201:
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[1].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[2].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  affected (4): record-change-list-record-name-length-bound#setup#1, record-change-list-submitted-time-pattern-bounds#setup#1, record-protection-list-zone-id-and-start-name-length-bounds#setup#1, route53-advanced-zone-change-history-batch-and-record-changes#task#1

Cause 2 — fixture route53-advanced-zone-change-history-batch-and-record-changes, step task#3, GetHostedZone, expected 200 / actual 200:
  $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[1].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[2].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  affected (6): route53-advanced-zone-change-history-batch-and-record-changes#task#3, route53-reusable-delegation-set-from-zone-already-reusable-refused#task#3, route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5, #task#8, #task#9, #task#10

Cause 3 — fixture route53-change-guardrail-occlusion-enable-disable, step task#3, GetHostedZone, expected 200 / actual 200:
  $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  affected (5): route53-change-guardrail-occlusion-enable-disable#task#3, #task#5, #task#7, #task#12, route53-hosted-zone-tier-change-refusals-and-dry-run#task#6

Cause 4 — fixture route53-deactivate-ksk-name-length-on-own-zone, step setup#1, CreateHostedZone, expected 201 / actual 201:
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  affected (4): route53-deactivate-ksk-name-length-on-own-zone#setup#1, route53-get-dnssec-zone-id-length-bound#setup#1, route53-hosted-zone-change-batch-id-length-bounds#setup#1, route53-hosted-zone-tier-change-refusals-and-dry-run#setup#1

Cause 5 — fixture route53-record-geoproximity-location-refusals, step task#1, CreateHostedZone, expected 201 / actual 201:
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED')
  (the same step's $headers.location shape_mismatch is owned by 20261228T023857Z-route53-create-responses-announce-a-location-header-the.md and is excluded here)
  affected (2): route53-record-geoproximity-location-refusals#task#1, route53-record-routing-policy-change-batch-refusals#task#1

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus -> FeatureStatus (ENABLED|DISABLED|ENABLING|DISABLING), ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}; ChangeGuardrail {Name required -> ChangeGuardrailName [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK], Status required -> ChangeGuardrailStatus (ENABLED|DISABLED)}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture record-change-list-record-name-length-bound step setup#1 — CreateHostedZone with no ChangeGuardrails in the request; the 201 body's Features.ChangeGuardrails must report NS_FORMAT_CHECK=ENABLED and NS_DELEGATION_AUTHORITY_CHECK=ENABLED.
4. Cause 2: replay route53-advanced-zone-change-history-batch-and-record-changes step task#3 — GetHostedZone on that zone must report the same two guardrails ENABLED.
5. Cause 3: replay route53-change-guardrail-occlusion-enable-disable steps task#3, task#5, task#7, task#12 — after UpdateHostedZoneFeatures toggles NS_OCCLUSION_CHECK, and after route53-hosted-zone-tier-change-refusals-and-dry-run task#6's tier move, both managed guardrails must still read ENABLED.
6. Cause 4: replay route53-deactivate-ksk-name-length-on-own-zone step setup#1 — same assertion on the create response, matched by guardrail Name.
7. Cause 5: replay route53-record-geoproximity-location-refusals step task#1 — same assertion (ignore the Location-header mismatch, which another open issue owns).
8. Each step must come back with no value_mismatch on any ChangeGuardrail Status.
