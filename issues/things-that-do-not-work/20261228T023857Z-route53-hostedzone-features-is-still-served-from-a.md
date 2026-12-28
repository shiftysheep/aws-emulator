Issue-Source: trace-sweep-divergence
Issue-Trace: route53-create-private-zone-preserves-vpc-association
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-create-private-zone-preserves-vpc-association route53-hosted-zone-comment-tags-and-not-found
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 9cdff1841d45176534e92011aeaee8334495ddec

# route53 HostedZone Features is still served from a fixed table on the create and read paths

> _Note: this issue was identified against the code base at commit `9cdff1841d45176534e92011aeaee8334495ddec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Three net-new causes in service route53, all one fault: the HostedZone.Features subtree is rendered from a hard-coded default table rather than from the zone's own stored feature state, so it is wrong both where AWS returns no feature members at all and where AWS returns the guardrail statuses the zone actually carries.

Context on prior issues: 20261215T022652Z-route53-hostedzone-features-is-rendered-from-a-fixed.md is RESOLVED, so it covers nothing here; open issue 20261217T123620Z-route53-hostedzone-features-on-read-and-comment-update.md carries replay keys only for the GetHostedZone whole-Features cluster and the UpdateHostedZoneComment guardrail cluster. The replay reports the three clusters below with an EMPTY owned_by, so they are net-new and must each be re-replayed to confirm a fix. Each cause is numbered with its own fixture and step; all three must be closed before submitting.

Cause 1 of 3: CreateHostedZone on a PRIVATE zone returns a whole Features table where AWS returns an empty element.
AWS: Smithy CreateHostedZone POST /2013-04-01/hostedzone (code 201); output HostedZone (required) -> HostedZone.Features -> HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails (list, min 1)}; every member is optional. Recorded behavior only: for a zone just created with a VPC association and no feature configuration, Features is returned EMPTY - no PublicDNSFallbackStatus, no ChangeHistory, no ChangeGuardrails list. A member appears only once the corresponding feature exists on the zone.
Emulator: Features is filled from a fixed block independent of the request and of the zone - {PublicDNSFallbackStatus 'DISABLED', ChangeHistory {Status 'DISABLED'}, ChangeGuardrails {ChangeGuardrail: [NS_OCCLUSION_CHECK DISABLED, NS_FORMAT_CHECK ENABLED, ALIAS_TARGET_CHECK DISABLED, ACTIVE_RECORD_CHECK DISABLED, ACTIVE_DELEGATION_CHECK DISABLED]}}.
Why: 'member absent' (feature not applicable / never configured) and 'member DISABLED' (feature configured off) are different states, and a client uses exactly that distinction to decide whether it needs to call UpdateHostedZoneFeatures; it is also told a guardrail posture the zone does not have.
Fix: the hosted-zone serializer's Features rendering on the CreateHostedZone path - emit each member from the zone's stored feature state and omit it when there is none, instead of from the default table.
Traces: route53-create-private-zone-preserves-vpc-association#task#2.

Cause 2 of 3: CreateHostedZone reports guardrail statuses the zone was never created with.
AWS: Smithy CreateHostedZone input carries ChangeGuardrails (list, min 1); ChangeGuardrail {Name (required enum: NS_FORMAT_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK, NS_OCCLUSION_CHECK, NS_DELEGATION_AUTHORITY_CHECK, ...), Status (required enum ENABLED|DISABLED)}. Recorded behavior only: for the public zone this fixture creates, the response reports NS_DELEGATION_AUTHORITY_CHECK = DISABLED and NS_FORMAT_CHECK = DISABLED, i.e. the statuses the zone actually carries.
Emulator: both are reported 'ENABLED' - the values the fixed table holds.
Why: a client reading the create response records a guardrail posture that was never configured, and will not re-enable or report on guardrails that are in fact off (or vice versa); the posture it believes is in force determines which ChangeResourceRecordSets calls it expects to be rejected.
Fix: as cause 1 - the Features/ChangeGuardrails rendering must come from the zone's stored guardrail state (which the create request's ChangeGuardrails establishes), not from a constant list.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#1.

Cause 3 of 3: GetHostedZone repeats the same fixed guardrail statuses.
AWS: Smithy GetHostedZone GET /2013-04-01/hostedzone/{Id} (code 200); the response echoes the same HostedZone structure, so Features.ChangeGuardrails must report the zone's actual statuses - for this fixture's zone, NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK are both DISABLED.
Emulator: both are reported 'ENABLED' on every read of the zone, before and after the fixture's other mutations.
Why: the wrong posture is not merely echoed at create time, it is what every subsequent read of the zone returns, so a client that re-reads to confirm never sees the true state.
Fix: the same serializer on the GetHostedZone read path (the open issue named above owns the whole-Features-element divergence on this path, but not this guardrail-status divergence).
Traces: route53-hosted-zone-comment-tags-and-not-found#task#3 (cluster also covers route53-hosted-zone-comment-tags-and-not-found#task#13).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (868/894 steps passed, score 97.1%, bootstrap_signal=false, 15 divergence clusters; the three below report owned_by []).

Cause 1 - route53-create-private-zone-preserves-vpc-association#task#2, CreateHostedZone, 201/201: $.CreateHostedZoneResponse.HostedZone.Features type_mismatch - expected '' (empty element), got {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}}.

Cause 2 - route53-hosted-zone-comment-tags-and-not-found#task#1, CreateHostedZone, 201/201: $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status expected 'DISABLED', got 'ENABLED'; $...ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status expected 'DISABLED', got 'ENABLED'.

Cause 3 - route53-hosted-zone-comment-tags-and-not-found#task#3, GetHostedZone, 200/200: $.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status expected 'DISABLED', got 'ENABLED'; the same for [Name="NS_FORMAT_CHECK"] (affected_count 2, also route53-hosted-zone-comment-tags-and-not-found#task#13).

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails} - all members optional; ChangeGuardrail {Name required, Status required ENABLED|DISABLED}; CreateHostedZone POST /2013-04-01/hostedzone (201) with input member ChangeGuardrails; GetHostedZone GET /2013-04-01/hostedzone/{Id} (200).

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture route53-create-private-zone-preserves-vpc-association, step task#2 - CreateHostedZone with a VPC and no feature configuration; HostedZone.Features must be an empty element, not a populated table.
4. Cause 2: fixture route53-hosted-zone-comment-tags-and-not-found, step task#1 - CreateHostedZone; the returned Features.ChangeGuardrails must report the zone's actual statuses (NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK DISABLED for this zone), not ENABLED from a fixed table.
5. Cause 3: same fixture, step task#3 - GetHostedZone on that zone; the same guardrail statuses must be reported.
