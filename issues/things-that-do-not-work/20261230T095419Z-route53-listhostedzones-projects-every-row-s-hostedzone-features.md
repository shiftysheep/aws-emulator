Issue-Source: trace-sweep-divergence
Issue-Trace: route53-list-hosted-zones-membership-and-by-vpc
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-list-hosted-zones-membership-and-by-vpc
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ListHostedZones|2xx->2xx|$.ListHostedZonesResponse.HostedZones.HostedZone[Name="sim2real-probe-route53-lhza-400dad08.com."].Features
Issue-Key: route53|ListHostedZones|2xx->2xx|$.ListHostedZonesResponse.HostedZones.HostedZone[Name="sim2real-probe-route53-lhzb-5b359914.com."].Features
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: e46d59247a2d71f743bff3e5901ae132a8613e43

# route53 ListHostedZones projects every row's HostedZone.Features as an empty element

> _Note: this issue was identified against the code base at commit `e46d59247a2d71f743bff3e5901ae132a8613e43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHostedZones

## Description
ONE net-new wire cause in service route53: in the ListHostedZones projection every HostedZones.HostedZone row serializes Features as an EMPTY element (it parses as the empty string, not a structure), where AWS serves an abridged HostedZoneFeatures structure carrying the zone's PublicDNSFallbackStatus.

Context on prior issues: the open issue 20261229T012553Z-route53-serves-hostedzone-features-as-an-empty-element.md describes this same fault as its "Cause 3 of 3" for the ListHostedZones path, but the replay reports this cluster as UNOWNED — that issue's recorded replay keys embed the per-run generated zone names of an earlier run ($.ListHostedZonesResponse.HostedZones.HostedZone[Name="sim2real-probe-route53-lhza-228d2f1d.com."].Features and ...lhzb-4c9600aa...), so they do not join this run's rows (lhza-400dad08 / lhzb-5b359914) and the step is not gated by it. It is filed here so the ListHostedZones row projection is covered by a replay key that actually resolves; a fixer closing both should expect one shared fix.

Cause 1 of 1: ListHostedZones serves Features as an empty element on every row.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) HostedZone.Features -> HostedZoneFeatures, documented as "The features configuration for the hosted zone, including accelerated recovery settings and status information", with members AcceleratedRecoveryStatus, PublicDNSFallbackStatus -> FeatureStatus (documented ENABLED = public DNS fallback is enabled, DISABLED = disabled, ENABLING/DISABLING = a request to enable/disable is still propagating), ChangeHistory, FailureReasons and ChangeGuardrails (@length min 1). ListHostedZones is GET /2013-04-01/hostedzone with required output member HostedZones. Recorded behavior only for the projection's contents: in the recorded 200 ListHostedZones body each HostedZones.HostedZone row carries Features with PublicDNSFallbackStatus=DISABLED and omits the guardrail list (the list view is abridged relative to the GetHostedZone view).
Emulator: every row's Features element is emitted empty — the replay reports type_mismatch, a structure expected and '' received — so the feature members do not exist on any listed zone.
Why: a client that enumerates zones to find the ones whose public DNS fallback is on or off cannot match a single row against AWS's, because the member it keys on is absent; it must fall back to a GetHostedZone per zone, and the list view silently disagrees with the read view of the same zone. Because the model constrains ChangeGuardrails to @length min 1, an empty Features is not even a representable HostedZoneFeatures.
Fix: the ListHostedZones row projection (services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/list_hosted_zones.rs) — project PublicDNSFallbackStatus from the same per-zone feature state the read path uses (src/state.rs) instead of emitting an empty Features element.
Traces: route53-list-hosted-zones-membership-and-by-vpc#task#6.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 965/1039 steps passed (92.9%), bootstrap_signal=false, emulator_up=true, 21 divergence clusters; this one carries no stub_path and no owned_by.

Fixture route53-list-hosted-zones-membership-and-by-vpc, step task#6, ListHostedZones, expected 200 / actual 200:
  $.ListHostedZonesResponse.HostedZones.HostedZone[Name="<zone-a>.com."].Features: type_mismatch (expected {'PublicDNSFallbackStatus': 'DISABLED'}, got '')
  $.ListHostedZonesResponse.HostedZones.HostedZone[Name="<zone-b>.com."].Features: type_mismatch (expected {'PublicDNSFallbackStatus': 'DISABLED'}, got '')
  (both rows of the recorded listing; the zone names in the paths are per-run generated values — in this run sim2real-probe-route53-lhza-400dad08.com. and sim2real-probe-route53-lhzb-5b359914.com.)
  affected (1): route53-list-hosted-zones-membership-and-by-vpc#task#6

Model evidence: HostedZone {Id required, Name required, CallerReference required, Config, ResourceRecordSetCount, LinkedService, Features -> HostedZoneFeatures}; HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus -> FeatureStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}; ListHostedZones GET /2013-04-01/hostedzone, output HostedZones required.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Replay fixture route53-list-hosted-zones-membership-and-by-vpc step task#6 — every HostedZones.HostedZone row of the 200 ListHostedZones body must carry a populated Features element with PublicDNSFallbackStatus (DISABLED for a zone that has never had public DNS fallback enabled), not an empty Features element.
4. The step must come back with no type_mismatch on any ...HostedZone[...].Features path.
