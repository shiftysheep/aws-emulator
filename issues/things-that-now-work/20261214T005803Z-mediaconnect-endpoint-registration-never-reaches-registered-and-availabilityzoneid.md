Issue-Source: trace-sweep-divergence
Issue-Trace: mediaconnect-endpoint-registry-connect-disconnect
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediaconnect-endpoint-registry-connect-disconnect mediaconnect-source-endpoint-registry-lifecycle
Issue-Shape-Id: com.amazonaws.mediaconnect#MediaConnect
Issue-Key: mediaconnect|RegisterSourceEndpoint|2xx->2xx|$.sourceEndpoint.availabilityZoneId
Issue-Key: mediaconnect|RegisterSourceEndpoint|2xx->2xx|$.sourceEndpoint.createdAt
Issue-Key: mediaconnect|RegisterSourceEndpoint|2xx->2xx|$.sourceEndpoint.registrationState
Issue-Key: mediaconnect|RegisterSourceEndpoint|2xx->2xx|$.sourceEndpoint.updatedAt
Issue-Key: mediaconnect|RegisterDestinationEndpoint|2xx->2xx|$.destinationEndpoint.availabilityZoneId
Issue-Key: mediaconnect|RegisterDestinationEndpoint|2xx->2xx|$.destinationEndpoint.registrationState
Issue-Key: mediaconnect|BatchGetSourceEndpoint|2xx->2xx|$.sourceEndpoints[*].availabilityZoneId
Issue-Key: mediaconnect|BatchGetSourceEndpoint|2xx->2xx|$.sourceEndpoints[*].createdAt
Issue-Key: mediaconnect|BatchGetSourceEndpoint|2xx->2xx|$.sourceEndpoints[*].registrationState
Issue-Key: mediaconnect|BatchGetSourceEndpoint|2xx->2xx|$.sourceEndpoints[*].updatedAt
Issue-Key: mediaconnect|BatchGetDestinationEndpoint|2xx->2xx|$.destinationEndpoints[*].availabilityZoneId
Issue-Key: mediaconnect|BatchGetDestinationEndpoint|2xx->2xx|$.destinationEndpoints[*].createdAt
Issue-Key: mediaconnect|BatchGetDestinationEndpoint|2xx->2xx|$.destinationEndpoints[*].registrationState
Issue-Key: mediaconnect|BatchGetDestinationEndpoint|2xx->2xx|$.destinationEndpoints[*].updatedAt
Issue-Key: mediaconnect|GetDestinationEndpoint|2xx->2xx|$.destinationEndpoint.availabilityZoneId
Issue-Key: mediaconnect|GetSourceEndpoint|2xx->2xx|$.sourceEndpoint.availabilityZoneId
Issue-Related: 20261214T005803Z-mediaconnect-timestamp-members-serialized-as-epoch-numbers-instead.md
Issue-Finder-Service: com.amazonaws.mediaconnect#MediaConnect
Issue-Trace-Services: com.amazonaws.mediaconnect#MediaConnect
Issue-Commit: c4902906fab6c184bef3dcc28153e11bd2a8533d

# mediaconnect: endpoint registration never reaches REGISTERED and availabilityZoneId is never populated

> _Note: this issue was identified against the code base at commit `c4902906fab6c184bef3dcc28153e11bd2a8533d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterSourceEndpoint

## Description
7 causes. Source and destination endpoints registered against the emulator come back with `registrationState` pinned at REGISTERING and with `availabilityZoneId` absent, on the register call and on every subsequent read of the same endpoint. Two linked state defects — a registration that never settles, and an AZ identifier the state never derives — surfacing across the register, get and batch-get projections of both endpoint kinds; each projection is listed as its own cause and must be re-replayed.

Shared statement of the fault --
AWS: `SourceEndpoint.RegistrationState` targets the enum com.amazonaws.mediaconnect#SourceEndpointRegistrationState with values REGISTERED | REGISTERING | DEREGISTERING | REGISTRATION_FAILED, and the model documents REGISTERED as "The source endpoint is registered and ready to use" and REGISTERING as "MediaConnect is registering the source endpoint"; DestinationEndpoint.RegistrationState is the parallel enum DestinationEndpointRegistrationState with the same four values and the same documentation. Both members are @required. The recorded AWS responses show the endpoint already REGISTERED in the register response itself, i.e. registration settles before the call returns for these configurations. `SourceEndpoint.AvailabilityZoneId` / `DestinationEndpoint.AvailabilityZoneId` (jsonName `availabilityZoneId`, documented "The ID of the Availability Zone in which the source/destination endpoint is located") are present in the recorded responses; the model marks them optional, so this part is recorded behavior only — AWS populates the AZ id for a registered endpoint, deriving it from the endpoint's availability zone.
Emulator: the register handler stores registrationState = REGISTERING and never advances it, so the 201 register response and every later Get/BatchGet of that endpoint report REGISTERING where REGISTERED is recorded; and it never writes availabilityZoneId at all, so the member is omitted from every endpoint projection.
Why: REGISTERING is the transient state a client polls OUT of. A client that waits for REGISTERED before connecting a source to a destination waits forever against the emulator, and one that branches on registration state treats a usable endpoint as still provisioning — the whole connect/disconnect workflow is unreachable. A client that places or pins workloads by availability-zone id (AZ-aware routing, cross-account AZ matching, which is exactly why the id exists alongside the AZ name) reads a null and cannot resolve the endpoint's zone.
Fix: the mediaconnect endpoint state model and the RegisterSourceEndpoint / RegisterDestinationEndpoint handlers — registration must settle to REGISTERED (and the stored record must carry the resolved availabilityZoneId, derived at registration from the endpoint's availability zone) before the register response is serialized, so that the register response and all read paths agree with AWS. The Get/BatchGet/List paths need no change of their own beyond reading the corrected state.

Cause 1 of 7: RegisterSourceEndpoint — `$.sourceEndpoint.registrationState` is REGISTERING where REGISTERED is recorded, and `$.sourceEndpoint.availabilityZoneId` is absent, on the 201 create response. Fixture mediaconnect-endpoint-registry-connect-disconnect, step task#5.
Cause 2 of 7: RegisterDestinationEndpoint — same two defects at `$.destinationEndpoint.registrationState` / `.availabilityZoneId`. Fixture mediaconnect-endpoint-registry-connect-disconnect, step task#6.
Cause 3 of 7: BatchGetSourceEndpoint — the batch projection reports `$.sourceEndpoints[0].registrationState` REGISTERING and omits `$.sourceEndpoints[0].availabilityZoneId`. Fixture mediaconnect-endpoint-registry-connect-disconnect, step task#7.
Cause 4 of 7: BatchGetDestinationEndpoint — same at `$.destinationEndpoints[0]`. Fixture mediaconnect-endpoint-registry-connect-disconnect, step task#8.
Cause 5 of 7: GetDestinationEndpoint — `$.destinationEndpoint.availabilityZoneId` absent on the single-endpoint read. Fixture mediaconnect-endpoint-registry-connect-disconnect, step task#12.
Cause 6 of 7: GetSourceEndpoint — `$.sourceEndpoint.availabilityZoneId` absent on the single-endpoint read. Fixture mediaconnect-endpoint-registry-connect-disconnect, step task#13.
Cause 7 of 7: RegisterSourceEndpoint in the standalone source lifecycle — `$.sourceEndpoint.registrationState` REGISTERING instead of REGISTERED, reproducing cause 1 outside the connect/disconnect fixture. Fixture mediaconnect-source-endpoint-registry-lifecycle, step task#1.

Note: these clusters also report createdAt/updatedAt as epoch numbers; that encoding defect is filed separately as the mediaconnect timestamp-serialization issue and is not a cause of this one. No open mediaconnect issue covers registration state or availabilityZoneId (the open issues concern the router-interface union payload, PurchaseOffering, Source.IngestIp addressing, the union-typed Configuration input and RIST port validation).

## Evidence
Replay of trace set simparity-wire-aws-v1, 7 clusters, all verdict=mismatch with expected_status == actual_status (bodies diverge, statuses do not):

- RegisterSourceEndpoint, mediaconnect-endpoint-registry-connect-disconnect#task#5, 201->201: `$.sourceEndpoint.registrationState: value_mismatch (expected 'REGISTERED', got 'REGISTERING')`; `$.sourceEndpoint.availabilityZoneId: missing (expected '<shaped-not-asserted>', got None)`
- RegisterDestinationEndpoint, mediaconnect-endpoint-registry-connect-disconnect#task#6, 201->201: `$.destinationEndpoint.registrationState: value_mismatch (expected 'REGISTERED', got 'REGISTERING')`; `$.destinationEndpoint.availabilityZoneId: missing`
- BatchGetSourceEndpoint, mediaconnect-endpoint-registry-connect-disconnect#task#7, 200->200: `$.sourceEndpoints[0].registrationState: value_mismatch (expected 'REGISTERED', got 'REGISTERING')`; `$.sourceEndpoints[0].availabilityZoneId: missing`
- BatchGetDestinationEndpoint, mediaconnect-endpoint-registry-connect-disconnect#task#8, 200->200: `$.destinationEndpoints[0].registrationState: value_mismatch (expected 'REGISTERED', got 'REGISTERING')`; `$.destinationEndpoints[0].availabilityZoneId: missing`
- GetDestinationEndpoint, mediaconnect-endpoint-registry-connect-disconnect#task#12, 200->200: `$.destinationEndpoint.availabilityZoneId: missing (expected '<shaped-not-asserted>', got None)`
- GetSourceEndpoint, mediaconnect-endpoint-registry-connect-disconnect#task#13, 200->200: `$.sourceEndpoint.availabilityZoneId: missing (expected '<shaped-not-asserted>', got None)`
- RegisterSourceEndpoint, mediaconnect-source-endpoint-registry-lifecycle#task#1, 201->201: `$.sourceEndpoint.registrationState: value_mismatch (expected 'REGISTERED', got 'REGISTERING')`

Expected: registrationState == REGISTERED on the register response and on every read of that endpoint; availabilityZoneId present and carrying the id of the endpoint's availability zone (the concrete zone id is environment-specific and is not itself the requirement — its presence and derivation from the endpoint's AZ are).
Actual: registrationState == REGISTERING, availabilityZoneId omitted, in both the register responses and all later reads.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture mediaconnect-endpoint-registry-connect-disconnect step task#5 (RegisterSourceEndpoint): the 201 body reports `$.sourceEndpoint.registrationState == "REGISTERING"` and has no `availabilityZoneId`.
4. Replay step task#6 (RegisterDestinationEndpoint) for the destination-side equivalent, then steps task#7 / task#8 (BatchGetSourceEndpoint / BatchGetDestinationEndpoint) and task#12 / task#13 (GetDestinationEndpoint / GetSourceEndpoint) of the same fixture — the state never advances to REGISTERED and availabilityZoneId stays absent on every read.
5. Replay fixture mediaconnect-source-endpoint-registry-lifecycle step task#1 to see the same REGISTERING pin outside the connect/disconnect scenario.
6. Equivalently: register an endpoint and poll Get*Endpoint waiting for REGISTERED — it never arrives.
