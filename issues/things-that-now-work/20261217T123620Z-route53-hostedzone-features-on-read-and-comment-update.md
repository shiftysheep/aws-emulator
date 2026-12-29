Issue-Source: trace-sweep-divergence
Issue-Trace: route53-create-private-zone-preserves-vpc-association
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-create-private-zone-preserves-vpc-association route53-hosted-zone-accelerated-recovery-toggle route53-hosted-zone-comment-tags-and-not-found
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 HostedZone Features on read and comment-update paths are not derived from zone state

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZone

## Description
Two net-new causes in service route53: the HostedZone.Features element is rendered from a fixed table on the GetHostedZone and UpdateHostedZoneComment paths too. Open issue 20261215T022652Z-route53-hostedzone-features-is-rendered-from-a-fixed.md OWNS the CreateHostedZone/GetHostedZone clusters the replay marks as owned (route53-create-private-zone-preserves-vpc-association#task#2 and route53-hosted-zone-comment-tags-and-not-found#task#1/#task#3), but it carries NO replay key for the two steps below, which the replay reports with an empty owned_by. They are therefore net-new and must be re-replayed against this corpus to confirm the fix covers them. Each cause is numbered with its own fixture/step; both must be closed before submitting.

Cause 1 of 2: GetHostedZone on a PRIVATE zone emits a whole Features table AWS does not return.
AWS: Smithy: GetHostedZone GET /2013-04-01/hostedzone/{Id}; HostedZone.Features -> HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails}. Recorded behavior for a newly created private zone: Features is returned EMPTY — no PublicDNSFallbackStatus, no ChangeHistory and no ChangeGuardrails list; members appear only once the corresponding feature exists on the zone.
Emulator: Features is populated from a fixed table — {PublicDNSFallbackStatus 'DISABLED', ChangeHistory {Status 'DISABLED'}, ChangeGuardrails {ChangeGuardrail: [NS_OCCLUSION_CHECK DISABLED, NS_FORMAT_CHECK ENABLED, ALIAS_TARGET_CHECK DISABLED, ACTIVE_RECORD_CHECK DISABLED, ACTIVE_DELEGATION_CHECK DISABLED]}} — independent of the zone's tier or configured guardrails.
Why: a client reading the zone is told a guardrail posture the zone does not have, and 'member absent' (feature not applicable) is indistinguishable from 'member DISABLED' (feature off), which is the distinction a client uses to decide whether to call UpdateHostedZoneFeatures at all.
Fix: the hosted-zone serializer's Features rendering on the read path — each member must be emitted from the zone's stored feature state, omitted when there is none.
Traces: route53-create-private-zone-preserves-vpc-association#task#4 (cluster also covers route53-hosted-zone-accelerated-recovery-toggle#task#4).

Cause 2 of 2: UpdateHostedZoneComment echoes the same fixed guardrail statuses.
AWS: Smithy: UpdateHostedZoneComment POST /2013-04-01/hostedzone/{Id}; the response echoes the zone, so Features.ChangeGuardrails must report the zone's actual guardrail statuses — for the zone this fixture creates, NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK are both DISABLED.
Emulator: both are reported 'ENABLED', the values the fixed table holds; the comment update is otherwise applied.
Why: the comment update is a common 'read-modify-write' touchpoint, so a client that round-trips the zone through it records a guardrail posture that was never configured.
Fix: as cause 1 — UpdateHostedZoneComment must serialize Features from the same zone state, not from the table.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#12.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters; 3 clusters report owned_by 20261215T022652Z-route53-hostedzone-features-is-rendered-from-a-fixed.md and are excluded — the two below report owned_by []).

Cause 1 — route53-create-private-zone-preserves-vpc-association#task#4, GetHostedZone, 200/200: $.GetHostedZoneResponse.HostedZone.Features type_mismatch — expected '' (empty element), got {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}} (affected_count 2, also route53-hosted-zone-accelerated-recovery-toggle#task#4).
Cause 2 — route53-hosted-zone-comment-tags-and-not-found#task#12, UpdateHostedZoneComment, 200/200: $.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status expected 'DISABLED', got 'ENABLED'; the same for [Name="NS_FORMAT_CHECK"].

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZone.Features -> HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails}; GetHostedZone GET /2013-04-01/hostedzone/{Id}; UpdateHostedZoneComment POST /2013-04-01/hostedzone/{Id}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture route53-create-private-zone-preserves-vpc-association, step task#4 — create a private hosted zone, then GetHostedZone; HostedZone.Features must be empty, not a populated guardrail table.
4. Cause 2: fixture route53-hosted-zone-comment-tags-and-not-found, step task#12 — UpdateHostedZoneComment on that fixture's zone; the echoed Features.ChangeGuardrails must report the zone's actual statuses (NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK DISABLED for this zone).
