Issue-Source: trace-sweep-divergence
Issue-Trace: record-alias-target-zone-id-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: record-alias-target-zone-id-length-bounds record-az-affinity-location-id-length-bounds route53-rrset-geoproximity-local-zone-group-length-edges
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeResourceRecordSets|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ChangeResourceRecordSets|4xx->2xx|status
Issue-Key: route53|ListResourceRecordSets|2xx->2xx|$.ListResourceRecordSetsResponse.ResourceRecordSets.ResourceRecordSet
Issue-Key: route53|ListResourceRecordSets|2xx->2xx|$.ListResourceRecordSetsResponse.ResourceRecordSets
Issue-Key: route53|ListResourceRecordSets|2xx->2xx|$.ListResourceRecordSetsResponse.ResourceRecordSets.ResourceRecordSet.GeoProximityLocation.LocalZoneGroup
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: e46d59247a2d71f743bff3e5901ae132a8613e43

# route53 ChangeResourceRecordSets accepts routing-policy values AWS refuses, and the phantom records persist in the zone

> _Note: this issue was identified against the code base at commit `e46d59247a2d71f743bff3e5901ae132a8613e43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
FOUR net-new wire causes in service route53, one fault with three downstream readbacks: ChangeResourceRecordSets validates a change batch only against the MODELED length bounds, so a routing-policy or alias value that is inside its @length range but names nothing real is ACCEPTED (200) where AWS refuses the whole batch 400 InvalidChangeBatch; the record the batch should never have created then persists and is served by ListResourceRecordSets. All FOUR must be closed before submitting.

Context on prior issues: the sibling case where the value is LONGER than the modeled bound IS refused 400 by the emulator but with Smithy constraint wording instead of AWS's XML-schema sentence; that wording divergence is already owned by the open issue 20261227T080314Z-route53-changeresourcerecordsets-refuses-a-health-check-less-primary.md (cluster keyed $.ErrorResponse.Error.Message) and is NOT re-filed here. The open issue 20261229T131609Z-route53-10-net-new-causes-change-guardrail-and.md covers change-guardrail and record-set-protection refusals and carries no replay key for any step below.

Cause 1 of 4: a change batch whose alias target / AZ-affinity / geoproximity value is length-valid but names no real resource is accepted 200 instead of refused 400 InvalidChangeBatch.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) ChangeResourceRecordSets errors: InvalidChangeBatch (errorKind client, httpError 400) — "This exception contains a list of messages that might contain one or more error messages. Each error message indicates one error in the change batch." The three members exercised here are AliasTarget.HostedZoneId (ResourceId, required, @length 0..32 — documented as the hosted zone ID of the target resource), AZAffinity.LocationId (@length 1..64 — "You can specify only generally available Availability Zones and Zone Groups. Zone Group, Region, and partition IDs must belong to a partition that you can use. Specify the ID in lowercase, in the format that corresponds to LocationType"), and GeoProximityLocation.LocalZoneGroup (@length 1..64 — "A local Zone Group is usually the Local Zone code without the ending character"). The model therefore states that these are identifiers of EXISTING locations/zones, not free strings, and InvalidChangeBatch is the modeled refusal for a change the batch cannot make. Recorded response for the alias-target step: HTTP 400 with ErrorResponse.Error.Type=Sender, Error.Code=InvalidChangeBatch and Error.Message ["<AliasTarget.HostedZoneId>" is not a valid hosted zone id. is not a valid encrypted identifier] — the fixed text is the bracketed sentence `["..." is not a valid hosted zone id. is not a valid encrypted identifier]` (InvalidChangeBatch wraps its per-change messages in a list), and the only variable part is the hosted zone id taken verbatim from the request's AliasTarget.HostedZoneId; the recording's value is a 32-character Z-prefixed id that names no zone in the account. The two sibling steps submit, respectively, an AZAffinity.LocationId of 64 lowercase letters (length-valid, not an Availability Zone / Zone Group / Region / partition id) and a GeoProximityLocation.LocalZoneGroup of 64 characters (length-valid, not a Local Zone group) and are likewise refused 400 InvalidChangeBatch by AWS.
Emulator: answers 200 with a ChangeResourceRecordSetsResponse and NO ErrorResponse element — the change batch is applied and the record is written.
Why: a client that reads 200 as "AWS accepted this change" ends up with a record whose alias target names a nonexistent hosted zone, or whose AZ-affinity / geoproximity location names a location that does not exist — a configuration AWS guarantees is unrepresentable. Nothing ever tells the client the change was wrong, and the record it believes it created answers queries differently from a real zone; code that drives a routing-policy migration by submitting a batch and branching on InvalidChangeBatch takes the success branch forever.
Fix: the change-batch validation stage of the ChangeResourceRecordSets handler (services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/change_resource_record_sets.rs) — each change's alias target and routing-policy location must be validated for EXISTENCE/well-formedness against the emulator's zone and location state (the alias target zone must exist, LocationId must be a known AZ/Zone-Group/Region/partition id for the LocationType, LocalZoneGroup must be a known Local Zone group) and the whole batch refused with InvalidChangeBatch carrying the per-change sentence above, instead of passing anything that satisfies the modeled @length.
Traces: record-alias-target-zone-id-length-bounds#task#4 (representative), record-az-affinity-location-id-length-bounds#task#3, route53-rrset-geoproximity-local-zone-group-length-edges#task#4.

Cause 2 of 4: ListResourceRecordSets serves the extra AZ-affinity record the refused batch created.
AWS: recorded behavior only — because the change batch of Cause 1 is refused, the recorded 200 ListResourceRecordSets body for the zone holds exactly ONE resource record set (the Global az-affinity record the fixture did create), serialized as a single ResourceRecordSets.ResourceRecordSet element.
Emulator: the same listing holds TWO record sets — the legitimate Global record plus a second one with the same name and type, a different SetIdentifier and AZAffinity.LocationType=Region carrying the 64-character LocationId AWS rejected.
Why: the listing is where a client reconciles what the zone holds; it reports a record AWS does not have, so a reconcile loop tries to delete a record its desired state never contained, and a client comparing record counts between AWS and the emulator disagrees on the first page.
Fix: same validation as Cause 1 — nothing should reach the record-set store for a batch that must be refused; the ListResourceRecordSets projection (src/ops/list_resource_record_sets.rs) needs no change once the write is refused.
Traces: record-az-affinity-location-id-length-bounds#task#6.

Cause 3 of 4: ListResourceRecordSets serves the geoproximity record the refused batch created, where the recording has an empty record-set list.
AWS: recorded behavior only — after the refused geoproximity batch, the recorded 200 ListResourceRecordSets body carries an EMPTY ResourceRecordSets element (no ResourceRecordSet child) for the record name queried.
Emulator: the element holds a ResourceRecordSet whose GeoProximityLocation.LocalZoneGroup is the 64-character group AWS refused, with its Bias and resource records.
Why: a client that lists to decide whether a create succeeded is told it did; an empty-vs-populated list is the difference between "the change was rejected, retry with a real Local Zone group" and "the record is live".
Fix: as Cause 1 (the geoproximity branch of the change-batch validation in src/ops/change_resource_record_sets.rs).
Traces: route53-rrset-geoproximity-local-zone-group-length-edges#task#5.

Cause 4 of 4: after the zone is brought to its intended state, GeoProximityLocation.LocalZoneGroup still reads back as the value AWS refused instead of the valid Local Zone group.
AWS: recorded behavior only — in the recorded 200 ListResourceRecordSets body the record's GeoProximityLocation.LocalZoneGroup is the valid Local Zone group the surviving change batch set (a group of the documented `<region>-<city>-<n>` form, e.g. the recording's us-west-2-lax-1), i.e. the state AWS reaches after the invalid batch was refused and the valid one applied.
Emulator: the member still reports the 64-character group from the refused batch, because that batch was accepted in Cause 1 and the subsequent change that would have replaced it is itself refused (that refusal is the cluster owned by 20261217T123620Z-route53-deletehostedzone-deletes-a-zone-that-still-holds.md and is not re-filed here).
Why: the record's routing policy is permanently wrong from the client's point of view — every read of the zone reports a Local Zone group that does not exist, so a client that reads back to confirm a geoproximity change can never observe the group it set.
Fix: as Cause 1; with the invalid batch refused, the record-set state the read path projects (src/state.rs record-set store, read by src/ops/list_resource_record_sets.rs) holds the group the accepted change set.
Traces: route53-rrset-geoproximity-local-zone-group-length-edges#task#8.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 965/1039 steps passed (92.9%), bootstrap_signal=false, emulator_up=true, 21 divergence clusters; these four carry no stub_path and no owned_by.

Cause 1 — fixture record-alias-target-zone-id-length-bounds, step task#4, ChangeResourceRecordSets, expected 400 / actual 200:
  status: expected 400, got 200
  $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidChangeBatch', 'Message': '["Z9999999999999999999999999999999" is not a valid hosted zone id. is not a valid encrypted identifier]'}, 'RequestId': '<shaped-not-asserted>'}, got None)
  affected (3): record-alias-target-zone-id-length-bounds#task#4, record-az-affinity-location-id-length-bounds#task#3, route53-rrset-geoproximity-local-zone-group-length-edges#task#4
  (the quoted id is the value submitted in that recording's AliasTarget.HostedZoneId; the sentence around it is the fixed text)

Cause 2 — fixture record-az-affinity-location-id-length-bounds, step task#6, ListResourceRecordSets, expected 200 / actual 200:
  $.ListResourceRecordSetsResponse.ResourceRecordSets.ResourceRecordSet: type_mismatch (expected a single record set {'Name': '<zone>', 'Type': 'A', 'SetIdentifier': 'az-global', 'TTL': '60', 'ResourceRecords': {...}, 'AZAffinity': {'LocationType': 'Global', 'LocationId': 'global'}}, got a LIST of two: that record plus {'SetIdentifier': 'az-long', 'AZAffinity': {'LocationType': 'Region', 'LocationId': 'qqqq...q' (64 chars)}})
  affected (1): record-az-affinity-location-id-length-bounds#task#6

Cause 3 — fixture route53-rrset-geoproximity-local-zone-group-length-edges, step task#5, ListResourceRecordSets, expected 200 / actual 200:
  $.ListResourceRecordSetsResponse.ResourceRecordSets: type_mismatch (expected '', got {'ResourceRecordSet': {'Name': '<zone>', 'Type': 'A', 'SetIdentifier': 'gp-a', 'TTL': '60', 'ResourceRecords': {...}, 'GeoProximityLocation': {'LocalZoneGroup': 'zz-local-zone-group-abcdefghij...abcd' (64 chars), 'Bias': '0'}}})
  affected (1): route53-rrset-geoproximity-local-zone-group-length-edges#task#5

Cause 4 — fixture route53-rrset-geoproximity-local-zone-group-length-edges, step task#8, ListResourceRecordSets, expected 200 / actual 200:
  $.ListResourceRecordSetsResponse.ResourceRecordSets.ResourceRecordSet.GeoProximityLocation.LocalZoneGroup: value_mismatch (expected 'us-west-2-lax-1', got 'zz-local-zone-group-abcdefghijabcdefghijabcdefghijabcdefghijabcd')
  affected (1): route53-rrset-geoproximity-local-zone-group-length-edges#task#8

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): ChangeResourceRecordSets POST /2013-04-01/hostedzone/{HostedZoneId}/rrset, success 200, errors InvalidChangeBatch (400), InvalidInput (400), NoSuchHealthCheck (404), NoSuchHostedZone (404), PriorRequestNotComplete (400); AliasTarget.HostedZoneId -> ResourceId required @length 0..32; AZAffinity {LocationType -> AZAffinityLocationType enum (AvailabilityZone|AvailabilityZoneGroup|Region|Partition|Global), LocationId @length 1..64}; GeoProximityLocation {AWSRegion @length 1..64, LocalZoneGroup @length 1..64, Coordinates, Bias @range -99..99}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture record-alias-target-zone-id-length-bounds step task#4 — ChangeResourceRecordSets with an AliasTarget.HostedZoneId that is within @length 0..32 but names no hosted zone must answer HTTP 400 with ErrorResponse.Error.Type=Sender, Code=InvalidChangeBatch and Message ["<the submitted id>" is not a valid hosted zone id. is not a valid encrypted identifier], not 200. Likewise record-az-affinity-location-id-length-bounds#task#3 (AZAffinity.LocationId of 64 characters naming no location) and route53-rrset-geoproximity-local-zone-group-length-edges#task#4 (LocalZoneGroup of 64 characters naming no Local Zone group).
4. Cause 2: replay record-az-affinity-location-id-length-bounds step task#6 — ListResourceRecordSets must report ONLY the record sets the accepted batches created (the single Global az-affinity record), not the record from the refused batch.
5. Cause 3: replay route53-rrset-geoproximity-local-zone-group-length-edges step task#5 — ListResourceRecordSets must report an empty ResourceRecordSets element.
6. Cause 4: replay route53-rrset-geoproximity-local-zone-group-length-edges step task#8 — the record's GeoProximityLocation.LocalZoneGroup must read back as the valid Local Zone group set by the accepted change batch, not the refused 64-character value.
7. Each step must come back with no status divergence and no mismatch on the quoted JSON paths.
