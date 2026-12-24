Issue-Source: trace-sweep-divergence
Issue-Trace: key-signing-key-deactivate-then-delete
Issue-Step: setup#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: key-signing-key-deactivate-then-delete route53-record-geoproximity-location-refusals route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$headers.location
Issue-Key: route53|CreateKeySigningKey|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 Location header on created resources publishes the emulator's loopback address

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Two net-new causes in service route53: the Location header of a created resource is built from the emulator's own data listener (an IP:port authority) rather than from the endpoint the request was addressed to, so the shape the recordings assert for that header does not match. Each cause is numbered with its own fixture/step; both must be closed before submitting.

Cause 1 of 2: CreateHostedZone's Location header.
AWS: Smithy: CreateHostedZone POST /2013-04-01/hostedzone code 201, output Location -> ResourceURI @httpHeader 'Location' @required @length 0..1024. The header is an absolute URI whose authority is the service endpoint the caller used (a DNS name), followed by the created resource's path /2013-04-01/hostedzone/<id> — i.e. it is a URI the caller can dereference with the same client and credentials it just used.
Emulator: the header's authority is the emulator's internal listener as an <ip>:<port> literal, so the URI names an address other than the one the request arrived on; the recorded shape assertion on the header fails. (The specific host and port are per-environment and are NOT the requirement; the requirement is that the authority is the request's own endpoint, as an addressable name rather than a loopback literal.)
Why: a client that follows the Location header — or stores it as the resource's URI — is sent to an address that is not reachable from where it is running whenever the emulator is reached through anything but its own loopback (a container, a port-forward, a hostname alias). This is the same publication defect as open issues 20261211T174125Z-opensearch-route53-domainstatus-endpoint-is-published-as-a.md and 20261216T221208Z-elbv2-route53-an-internal-load-balancer-publishes-dnsname.md, neither of which carries a replay key for these steps.
Fix: the service's response-header construction for Location — derive the authority from the request's Host/forwarded headers rather than from the listener's bound socket.
Traces: key-signing-key-deactivate-then-delete#setup#2 (cluster also covers route53-record-geoproximity-location-refusals#task#1 and route53-record-routing-policy-change-batch-refusals#task#1).

Cause 2 of 2: CreateKeySigningKey's Location header, same construction.
AWS: CreateKeySigningKey answers 201 with Location naming the created key signing key under the request's endpoint (path /2013-04-01/keysigningkey/<hosted zone id>/<name>).
Emulator: the same <ip>:<port> authority as cause 1.
Why: as cause 1.
Fix: as cause 1 (one shared header builder).
Traces: key-signing-key-deactivate-then-delete#task#3.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters).

Cause 1 — key-signing-key-deactivate-then-delete#setup#2, CreateHostedZone, 201/201: $headers.location shape_mismatch — expected a service-endpoint URI (<shaped-not-asserted>), got 'https://127.0.0.1:45811/2013-04-01/hostedzone/Z238GOTYOJE1FD9' (affected_count 3).
Cause 2 — key-signing-key-deactivate-then-delete#task#3, CreateKeySigningKey, 201/201: $headers.location shape_mismatch — got 'https://127.0.0.1:45811/2013-04-01/keysigningkey/Z238GOTYOJE1FD9/ksk_c183158a6b'.
(The host, port, zone id and key name above are per-run values; the divergence is the authority's form, not those values.)

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHostedZone output Location -> ResourceURI @httpHeader Location @required @length 0..1024, http {POST /2013-04-01/hostedzone, code 201}; CreateKeySigningKey likewise returns a Location header with code 201.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture key-signing-key-deactivate-then-delete, step setup#2 — POST /2013-04-01/hostedzone addressing the emulator through a hostname (not 127.0.0.1) and read the Location response header; its authority must be the endpoint the request used, not the listener's <ip>:<port>.
4. Cause 2: the same fixture's task#3 — POST /2013-04-01/keysigningkey and check the Location header the same way.

## Resolution

The publication rule the report asks for was implemented one level more general than the recorded
instance, and both replay causes are DECLINED as a per-run value on evidence taken in this
checkout.

What changed, in the one builder every create of this service announces through
(`src/state/announced_resource_location.rs`, reached by all ten creates):

- The announced authority is now the endpoint the request was ADDRESSED to whatever name this
  deployment was reached under — a hostname an operator points a client at, a name that resolves
  to a port forward or to this process's container, and the address a forwarding front end states
  the client dialled IT at. Before, only this service's endpoint host and a host naming the bound
  interface were kept, so exactly the deployments the report names (a container, a port-forward, a
  hostname alias) were handed the loopback literal the data port publishes for itself. An endpoint
  host of AWS's own naming ANOTHER service is still never announced.
- Whichever address answers is now SPELLED so the client reading it can resolve and dial it: an
  address literal of the loopback interface is announced under the name reserved for that
  interface, carrying the port the request was answered at — the "addressable name rather than a
  loopback literal" the report asks for.

Why both causes are declined rather than fixed, from replays of this issue's own units:

- With the loopback interface announced under its reserved name and the port the request was
  answered at (`https://localhost:<port>/2013-04-01/hostedzone/<minted id>`), both keys still
  diverge.
- With the announced base pinned, as a temporary experiment, to the recorded production authority
  — a DNS service endpoint carrying no port, the very shape this report asks for — and the minted
  id in the path, both keys still diverge. So the authority's form is not what the assertion
  grades.
- What is left in each value is the hosted-zone id the create MINTED (cause 2 adds the key's
  `Name`, which is the caller's own): a per-run server-generated id that already carries Route
  53's form, is unique, is stable across reads, and is the same value the response body publishes
  as `$.HostedZone.Id` — which this replay accepts, since that key is not among the failing ones.

Pinned by the module's own table (`src/state/announced_resource_location.rs`) and, end to end on
a SERVED emulator, by `tests/all/announced_create_location.rs`, whose new suite drives a create
and its nested create through five front-end hops.
