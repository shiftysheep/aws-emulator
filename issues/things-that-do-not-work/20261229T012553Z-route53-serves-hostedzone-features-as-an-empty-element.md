Issue-Source: trace-sweep-divergence
Issue-Trace: route53-get-dnssec-private-zone
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-get-dnssec-private-zone route53-hosted-zone-accelerated-recovery-toggle route53-list-hosted-zones-membership-and-by-vpc
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features
Issue-Key: route53|ListHostedZones|2xx->2xx|$.ListHostedZonesResponse.HostedZones.HostedZone[Name="sim2real-probe-route53-lhza-228d2f1d.com."].Features
Issue-Key: route53|ListHostedZones|2xx->2xx|$.ListHostedZonesResponse.HostedZones.HostedZone[Name="sim2real-probe-route53-lhzb-4c9600aa.com."].Features
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 77963a982db5658190dae7f6a2cb4779b86b38db

# route53 serves HostedZone.Features as an empty element on the private-zone create and read paths and in ListHostedZones

> _Note: this issue was identified against the code base at commit `77963a982db5658190dae7f6a2cb4779b86b38db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZone

## Description
THREE net-new wire causes in service route53, all one fault: HostedZone.Features is serialized as an EMPTY element (it parses as the empty string rather than a structure) on the private-zone create path, the private-zone read path, and in the ListHostedZones projection, where AWS serves a populated HostedZoneFeatures structure. All THREE must be closed before submitting.

Context on prior issues: the issues that previously covered an empty or fixed-table Features block — 20261228T023857Z-route53-hostedzone-features-is-still-served-from-a.md, 20261215T022652Z-route53-hostedzone-features-is-rendered-from-a-fixed.md, 20261217T123620Z-route53-hostedzone-features-on-read-and-comment-update.md, 20261110T235626Z-route53-route-53-listhostedzones-projects-hostedzone-features-as-an.md — are all RESOLVED and therefore cover none of the steps below; the derivation they introduced produces a populated Features block for public zones (that path now only has wrong guardrail statuses, filed separately) but collapses to nothing for a private zone and in the list projection. The open behavioral issue 20261228T194412Z-route53-2-net-new-causes-the-always-on.md names the private-zone PublicDNSFallbackStatus gap on the READ path from behavioral check ids only, and carries no wire replay keys for any of these fixture steps.

Cause 1 of 3: CreateHostedZone for a PRIVATE hosted zone returns an empty Features element.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) HostedZone.Features -> HostedZoneFeatures {PublicDNSFallbackStatus -> FeatureStatus (documented ENABLED = public DNS fallback is enabled, DISABLED = disabled, ENABLING/DISABLING = a request to enable/disable is still propagating), ChangeHistory -> ChangeHistoryFeature {Status}, ChangeGuardrails (list, @length min 1) of ChangeGuardrail {Name required, Status required}}. Recorded behavior only for the values: the recorded 201 CreateHostedZone body for a private zone (VPC association, HostedZoneConfig.PrivateZone=true, no feature configuration) carries Features with PublicDNSFallbackStatus=DISABLED, ChangeHistory.Status=DISABLED, and a ChangeGuardrails list holding NS_OCCLUSION_CHECK=DISABLED, NS_FORMAT_CHECK=ENABLED, ALIAS_TARGET_CHECK=DISABLED, ACTIVE_RECORD_CHECK=DISABLED and ACTIVE_DELEGATION_CHECK=DISABLED — note that NS_DELEGATION_AUTHORITY_CHECK is absent for a private zone, matching the model's note that it applies only to public hosted zones.
Emulator: the 201 body's Features element is emitted empty — the replay reports a type_mismatch, a structure expected and '' received — so none of the feature members exist.
Why: an empty element and a populated structure are different states to a client. A client cannot tell that public DNS fallback, change history and the guardrails are applicable-but-off features of the new private zone; code that polls Features until a member reaches a value never terminates, and code that reads the guardrail list to decide which record changes will be rejected gets nothing at all. Since the model constrains ChangeGuardrails to @length min 1, an empty Features is not even a representable response.
Fix: the CreateHostedZone handler's feature projection/serialization for private zones (services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/create_hosted_zone.rs plus the hosted-zone feature state it initialises in src/state.rs) — a private zone must get the same derived Features structure as a public one, minus the public-only NS_DELEGATION_AUTHORITY_CHECK guardrail, with PublicDNSFallbackStatus initialised DISABLED.
Traces: route53-get-dnssec-private-zone#setup#2.

Cause 2 of 3: GetHostedZone on a private hosted zone returns an empty Features element.
AWS: same Smithy shapes as Cause 1; recorded behavior only — the recorded 200 GetHostedZone body reports exactly the structure described in Cause 1 (PublicDNSFallbackStatus=DISABLED, ChangeHistory.Status=DISABLED, and the five private-zone guardrails with NS_FORMAT_CHECK=ENABLED and the rest DISABLED).
Emulator: the 200 body's Features element is empty ('').
Why: the read path is where a client confirms a feature's state after creating or updating a zone; told nothing at all, it cannot observe the DISABLED -> ENABLING -> ENABLED propagation of public DNS fallback, and it cannot discover which guardrails are in force on the private zone.
Fix: the GetHostedZone projection of HostedZone.Features (src/ops/get_hosted_zone.rs) over the same private-zone feature state as Cause 1.
Traces: route53-get-dnssec-private-zone#task#4 and route53-hosted-zone-accelerated-recovery-toggle#task#4.

Cause 3 of 3: ListHostedZones projects each row's Features as an empty element instead of the abridged feature structure.
AWS: same Smithy shapes; recorded behavior only — in the recorded 200 ListHostedZones body each HostedZones.HostedZone row carries Features with PublicDNSFallbackStatus=DISABLED (the list projection carries the fallback status and omits the guardrail list, unlike the read projection).
Emulator: every row's Features element is empty (''), for all listed zones.
Why: a client that enumerates zones to find the ones with a feature on (or off) cannot match a single row against AWS's, because the member it keys on does not exist in the listing; it has to fall back to a GetHostedZone per zone, and the list view silently disagrees with the read view of the same zone.
Fix: the ListHostedZones row projection (src/ops/list_hosted_zones.rs) — project PublicDNSFallbackStatus from the same zone feature state the read path uses, rather than emitting an empty Features element.
Traces: route53-list-hosted-zones-membership-and-by-vpc#task#6.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 852/894 steps passed (95.3%), bootstrap_signal=false, emulator_up=true, 18 divergence clusters of which these three carry no stub_path and no owned_by.

Cause 1 — fixture route53-get-dnssec-private-zone, step setup#2, CreateHostedZone, expected 201 / actual 201:
  $.CreateHostedZoneResponse.HostedZone.Features: type_mismatch (expected {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}}, got '')
  affected (1): route53-get-dnssec-private-zone#setup#2

Cause 2 — fixture route53-get-dnssec-private-zone, step task#4, GetHostedZone, expected 200 / actual 200:
  $.GetHostedZoneResponse.HostedZone.Features: type_mismatch (expected {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}}, got '')
  affected (2): route53-get-dnssec-private-zone#task#4, route53-hosted-zone-accelerated-recovery-toggle#task#4

Cause 3 — fixture route53-list-hosted-zones-membership-and-by-vpc, step task#6, ListHostedZones, expected 200 / actual 200:
  $.ListHostedZonesResponse.HostedZones.HostedZone[Name="<zone-a>.com."].Features: type_mismatch (expected {'PublicDNSFallbackStatus': 'DISABLED'}, got '')
  $.ListHostedZonesResponse.HostedZones.HostedZone[Name="<zone-b>.com."].Features: type_mismatch (expected {'PublicDNSFallbackStatus': 'DISABLED'}, got '')
  (both rows of the recorded listing; the zone names are per-run generated values)
  affected (1): route53-list-hosted-zones-membership-and-by-vpc#task#6

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus -> FeatureStatus (ENABLED|DISABLED|ENABLING|DISABLING per its documentation), ChangeHistory -> ChangeHistoryFeature, FailureReasons, ChangeGuardrails @length min 1}; ChangeGuardrail {Name required -> ChangeGuardrailName [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK], Status required -> ChangeGuardrailStatus (ENABLED|DISABLED)}; the Name documentation notes NS_DELEGATION_AUTHORITY_CHECK applies only to public hosted zones and that the zone tier determines which guardrails the zone includes.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture route53-get-dnssec-private-zone step setup#2 — CreateHostedZone with a VPC and HostedZoneConfig.PrivateZone=true and no feature configuration; the 201 body's HostedZone.Features must be a populated structure (PublicDNSFallbackStatus=DISABLED, ChangeHistory.Status=DISABLED, ChangeGuardrails holding the five private-zone guardrails with NS_FORMAT_CHECK=ENABLED), not an empty element.
4. Cause 2: replay route53-get-dnssec-private-zone step task#4 (and route53-hosted-zone-accelerated-recovery-toggle step task#4) — GetHostedZone on that zone must return the same populated Features structure.
5. Cause 3: replay route53-list-hosted-zones-membership-and-by-vpc step task#6 — every HostedZones.HostedZone row must carry Features.PublicDNSFallbackStatus=DISABLED instead of an empty Features element.
6. Each step must come back with no type_mismatch on any ...HostedZone.Features path.
