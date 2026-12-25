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
Issue-Commit: 05150677a4eaa11eefc89aa462a427c68b9ef102

# route53 CreateHostedZone and GetHostedZone render HostedZone.Features from a fixed table

> _Note: this issue was identified against the code base at commit `05150677a4eaa11eefc89aa462a427c68b9ef102`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Three net-new causes in service route53 sharing one root cause: HostedZone.Features is serialized from a hardcoded table instead of from the zone's stored feature state, on the CreateHostedZone response and on the GetHostedZone guardrail statuses. Open issue 20261217T123620Z-route53-hostedzone-features-on-read-and-comment-update.md describes the same root cause but carries replay keys only for `GetHostedZone|2xx->2xx|$...HostedZone.Features` and the two UpdateHostedZoneComment guardrail keys; the three clusters below are reported by this replay with an EMPTY owned_by and a different divergence_key, so they are net-new and must be re-replayed to confirm a fix covers them. Each cause is numbered with its own fixture and step; ALL THREE must be closed before submitting.

Cause 1 of 3: CreateHostedZone returns a populated Features table for a zone that has no features.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHostedZone POST /2013-04-01/hostedzone, code 201; output HostedZone -> HostedZone, whose `Features` member targets HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails}; ChangeGuardrails is a list (@length min 1) of ChangeGuardrail {Name @required -> ChangeGuardrailName, Status @required -> ChangeGuardrailStatus}. Recorded behavior only: for a private zone created with no feature options and no ChangeGuardrails in the request, the create response carries an EMPTY Features element — no PublicDNSFallbackStatus, no ChangeHistory, no ChangeGuardrails list. A member appears only once the corresponding feature exists on the zone.
Emulator: the create response renders the full fixed table {PublicDNSFallbackStatus 'DISABLED', ChangeHistory {Status 'DISABLED'}, ChangeGuardrails [NS_OCCLUSION_CHECK DISABLED, NS_FORMAT_CHECK ENABLED, ALIAS_TARGET_CHECK DISABLED, ACTIVE_RECORD_CHECK DISABLED, ACTIVE_DELEGATION_CHECK DISABLED]} regardless of what the request asked for.
Why: a client cannot distinguish "feature not applicable / never configured" (member absent) from "feature off" (member DISABLED) — exactly the distinction it uses to decide whether to call the feature-update APIs — and it is told at create time that a guardrail posture exists which the zone never had.
Fix: the CreateHostedZone handler's response serializer for HostedZone.Features — emit each member from the zone's stored feature state and omit the ones with no state, instead of rendering a constant table.
Traces: route53-create-private-zone-preserves-vpc-association#task#2.

Cause 2 of 3: CreateHostedZone reports the wrong status for the guardrails it does list.
AWS: Smithy: ChangeGuardrailName enum = [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK]; ChangeGuardrailStatus enum = [ENABLED, DISABLED]; CreateHostedZone input accepts an optional `ChangeGuardrails` list, so the created zone's guardrail statuses are those the request established. Recorded behavior: for the zone this fixture creates, NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK are both reported DISABLED in the create response.
Emulator: both are reported ENABLED — the values the fixed table holds — so the create response contradicts the request that produced the zone.
Why: a client that records the guardrail posture from the create response (the only response it gets before the zone exists to read) believes name-server checks are armed on a zone where they are not, and will not call the enable path it actually needs.
Fix: as cause 1 — the create path must project the guardrail list from the zone state built out of the request's ChangeGuardrails, not from the table.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#1.

Cause 3 of 3: GetHostedZone reports the same two guardrails with the table's statuses.
AWS: Smithy: GetHostedZone GET /2013-04-01/hostedzone/{Id}, code 200; output HostedZone -> HostedZone with the same Features/ChangeGuardrails projection. Recorded behavior: reading the fixture's zone back reports NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK DISABLED, matching the zone's actual configuration.
Emulator: both come back ENABLED on the read path too, so the divergence survives a round trip and is not merely a create-time omission.
Why: the read path is where a client verifies the posture it tried to set; it is told a guardrail is armed when it is not, and any reconciliation loop built on GetHostedZone converges on the wrong state.
Fix: the hosted-zone read serializer's guardrail projection — same zone-state source as causes 1 and 2. This is the same component as open issue 20261217T123620Z-route53-hostedzone-features-on-read-and-comment-update.md, but that issue's replay keys do not cover this cluster.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#3 (cluster also covers route53-hosted-zone-comment-tags-and-not-found#task#13).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 894 steps total / 858 passed / 29 mismatched / 7 blocked, score 96.0%, 16 divergence clusters.

Cause 1 — route53-create-private-zone-preserves-vpc-association#task#2, CreateHostedZone, expected 201 / actual 201, verdict mismatch, divergence_key `service=route53|CreateHostedZone|status=201->201|keys=$.CreateHostedZoneResponse.HostedZone.Features`:
  $.CreateHostedZoneResponse.HostedZone.Features: type_mismatch (expected '' (empty element), got {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}})
  affected_count 1. owned_by: [] — stub_path: "".

Cause 2 — route53-hosted-zone-comment-tags-and-not-found#task#1, CreateHostedZone, expected 201 / actual 201, verdict mismatch, divergence_key `service=route53|CreateHostedZone|status=201->201|keys=$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status,$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status`:
  $...ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')
  $...ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')
  affected_count 1. owned_by: [] — stub_path: "".

Cause 3 — route53-hosted-zone-comment-tags-and-not-found#task#3, GetHostedZone, expected 200 / actual 200, verdict mismatch, divergence_key `service=route53|GetHostedZone|status=200->200|keys=$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status,$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status`:
  $...ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED'); same for [Name="NS_FORMAT_CHECK"].
  affected_count 2: route53-hosted-zone-comment-tags-and-not-found#task#3 and #task#13. owned_by: [] — stub_path: "".

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZone.Features -> HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}; ChangeGuardrail {Name @required -> ChangeGuardrailName [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK], Status @required -> ChangeGuardrailStatus [ENABLED, DISABLED]}; CreateHostedZone input includes ChangeGuardrails (list, @length min 1), http {POST /2013-04-01/hostedzone, code 201}; GetHostedZone http {GET /2013-04-01/hostedzone/{Id}, code 200}.

Related open issue (does NOT carry these replay keys): 20261217T123620Z-route53-hostedzone-features-on-read-and-comment-update.md.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture route53-create-private-zone-preserves-vpc-association, step task#2 — create a private hosted zone with no feature options; the 201 CreateHostedZoneResponse's HostedZone.Features must be empty, not a populated PublicDNSFallbackStatus/ChangeHistory/ChangeGuardrails table.
4. Cause 2: fixture route53-hosted-zone-comment-tags-and-not-found, step task#1 — create that fixture's zone; the echoed Features.ChangeGuardrails must report NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK with the zone's actual statuses (DISABLED for this zone), not ENABLED.
5. Cause 3: same fixture, step task#3 — GetHostedZone on that zone and apply the same guardrail-status check (cluster also covers step task#13).
6. Re-replay both fixtures and confirm none of the three steps reports a Features divergence.
