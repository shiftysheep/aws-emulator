Issue-Source: trace-sweep-divergence
Issue-Trace: key-signing-key-deactivate-then-delete
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: key-signing-key-deactivate-then-delete route53-record-geoproximity-location-refusals route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$headers.location
Issue-Key: route53|CreateKeySigningKey|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 9cdff1841d45176534e92011aeaee8334495ddec

# route53 create responses announce a Location header the emulator does not serve

> _Note: this issue was identified against the code base at commit `9cdff1841d45176534e92011aeaee8334495ddec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Two net-new causes in service route53, one fault: the required Location response header of the Route 53 create operations is built from an address the emulator is not reached on, so the absolute URI it announces does not resolve to the running service. The replay reports both clusters with an empty owned_by, so both are net-new; each cause is numbered with its own fixture and step and both must be closed before submitting.

Cause 1 of 2: CreateHostedZone's Location header names a host:port that is not the endpoint serving the request.
AWS: Smithy CreateHostedZone POST /2013-04-01/hostedzone (code 201); output member Location -> ResourceURI (string, @length 0..1024), @httpHeader "Location", required. Recorded behavior only: the header is an absolute URI rooted at the service endpoint the request was addressed to, whose path is the created resource's own path, /2013-04-01/hostedzone/<HostedZoneId> - i.e. the scheme and authority are those of the endpoint the client just called, and following the header reaches that same resource.
Emulator: it emits an absolute URI whose authority is a hard-coded/stale 'localhost:<port>' that is not the data listener the request arrived on (the replay reached the emulator on its data port while the header announced a different port), so the URI's shape and target both diverge from the recorded one. The path portion (/2013-04-01/hostedzone/<id>) is correct.
Why: Location is the documented way for a client (or a redirect-following HTTP stack) to address the resource it just created; an announcement of an address the service does not answer on turns that follow-up into a connection failure, and a client that stores the URI persists an unreachable handle to the zone.
Fix: the create-response serializer's Location rendering for CreateHostedZone - derive scheme and authority from the request the response answers (its Host header / the emulator's externally announced endpoint) rather than from a constant, so the announced address is the one the service is reached on.
Traces: key-signing-key-deactivate-then-delete#setup#2 (cluster also covers route53-record-geoproximity-location-refusals#task#1 and route53-record-routing-policy-change-batch-refusals#task#1).

Cause 2 of 2: CreateKeySigningKey's Location header has the same defect.
AWS: Smithy CreateKeySigningKey POST /2013-04-01/keysigningkey (code 201); output member Location -> ResourceURI, @httpHeader "Location", required. Recorded behavior only: an absolute URI at the addressed service endpoint with the created key's path, /2013-04-01/keysigningkey/<HostedZoneId>/<Name>.
Emulator: the same unreachable 'localhost:<port>' authority is prefixed to the correct path.
Why: as cause 1 - a DNSSEC client that follows the Location of the key it just created cannot reach it.
Fix: the same shared Location construction used by the 201-returning create handlers; fixing it in one place must cover both operations.
Traces: key-signing-key-deactivate-then-delete#task#3.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (868/894 steps passed, score 97.1%, bootstrap_signal=false, 15 divergence clusters; both clusters below report owned_by []). The replay's emulator_detail records that the data listener accepting the requests was on port 33271, while the Location headers announced port 37741.

Cause 1 - key-signing-key-deactivate-then-delete#setup#2, CreateHostedZone, 201/201: $headers.location shape_mismatch - expected '<shaped-not-asserted>' (an absolute URI at the addressed service endpoint, path /2013-04-01/hostedzone/<Id>), got 'https://localhost:37741/2013-04-01/hostedzone/Z1LVH30NU7V599' (affected_count 3: also route53-record-geoproximity-location-refusals#task#1, route53-record-routing-policy-change-batch-refusals#task#1).

Cause 2 - key-signing-key-deactivate-then-delete#task#3, CreateKeySigningKey, 201/201: $headers.location shape_mismatch - expected '<shaped-not-asserted>', got 'https://localhost:37741/2013-04-01/keysigningkey/Z1LVH30NU7V599/ksk_cf632fe4a7'.

(The concrete host, port and generated ids above are this run's values and are not the requirement; the requirement is that the announced authority is the endpoint serving the request.)

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHostedZoneResponse.Location and CreateKeySigningKeyResponse.Location both target ResourceURI (@length 0..1024) and are required @httpHeader "Location"; both operations are POST with httpResponseCode 201.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout; note the data port the emulator accepts requests on.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture key-signing-key-deactivate-then-delete, step setup#2 - CreateHostedZone; the 201's Location header must be an absolute URI whose scheme and authority are the endpoint the request was sent to, with path /2013-04-01/hostedzone/<HostedZoneId>, and issuing a GET against it must reach that zone.
4. Cause 2: same fixture, step task#3 - CreateKeySigningKey; the 201's Location header must likewise be rooted at the addressed endpoint, with path /2013-04-01/keysigningkey/<HostedZoneId>/<Name>.
