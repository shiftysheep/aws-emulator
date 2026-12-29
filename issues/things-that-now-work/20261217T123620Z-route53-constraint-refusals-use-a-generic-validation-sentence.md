Issue-Source: trace-sweep-divergence
Issue-Trace: cidr-collection-change-batch-size-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cidr-collection-change-batch-size-bound cidr-collection-create-name-and-reference-length-edges cidr-collection-create-name-and-reference-pattern-edges route53-reusable-delegation-set-create-caller-reference-and-zone-id-length-edges route53-update-health-check-insufficient-data-status-enum route53-update-health-check-ip-address-pattern
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeCidrCollection|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|CreateCidrCollection|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|CreateReusableDelegationSet|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|UpdateHealthCheck|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 constraint refusals use a generic validation sentence instead of Route 53's XML schema-validation message

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeCidrCollection

## Description
Four net-new causes in service route53, all one family: when a REST-XML request violates a modelled length/pattern/size facet, Route 53 refuses it with the error its XML schema validator produces, naming the WIRE type and the facet. The emulator instead renders an SDK-style '1 validation error detected: Value '<v>' at '<lowerCamelMember>' failed to satisfy constraint: ...' sentence. Status (400) and code (InvalidInput) are correct in every cause; only the message diverges. Each cause is numbered with its own fixture/step; all four must be closed before submitting.

Cause 1 of 4: ChangeCidrCollection with more Changes than the modelled maximum.
AWS: Smithy: ChangeCidrCollection POST /2013-04-01/cidrcollection/{Id}, Changes -> CidrCollectionChanges @required @length min 1 max 1000; errors include InvalidInput 400. Recorded response: 400 InvalidInput with Message "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: <col>; cvc-complex-type.2.4.d: Invalid content was found starting with element 'member'. No child element is expected at this point." The fixed text is the whole 'Invalid XML ; javax.xml.stream.XMLStreamException: ... cvc-complex-type.2.4.d: Invalid content was found starting with element 'member'. No child element is expected at this point.' template; only lineNumber/columnNumber are derived from the request body.
Emulator: same status and code, Message "1 validation error detected: Value '1001 items' at 'changes' failed to satisfy constraint: Member must have length less than or equal to 1000" — a member-validation sentence naming the lowerCamel member 'changes', which does not exist on the wire.
Why: a client that matches Route 53's refusal text (or parses the cvc-* facet code to learn WHICH facet failed) sees an unknown error class, and the member token it is handed is not a wire element it can correct.
Fix: the service's REST-XML input-validation stage for list-size facets — the over-size refusal must be rendered as the schema-validation refusal (as the recordings show) rather than by the generic member validator.
Traces: cidr-collection-change-batch-size-bound#task#2.

Cause 2 of 4: CreateCidrCollection with a Name one character over the maximum.
AWS: Smithy: CreateCidrCollection POST /2013-04-01/cidrcollection code 201, Name -> CollectionName @required @length min 1 max 64 @pattern ^[0-9A-Za-z_\-]+$; errors include InvalidInput 400. Recorded: 400 InvalidInput "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: <col>; cvc-maxLength-valid: Value '<name>' with length = '<len>' is not facet-valid with respect to maxLength '64' for type 'CollectionName'." Fixed text is everything but <name>, <len>, <col>; the type name ('CollectionName') and the facet bound (64) come from the model.
Emulator: 400 InvalidInput "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: as cause 1 — the refusal does not name the wire type whose facet failed, so message-matching clients and schema-aware tooling cannot classify it.
Fix: the CreateCidrCollection input validation / the shared string-facet refusal renderer.
Traces: cidr-collection-create-name-and-reference-length-edges#task#1 (cluster also covers cidr-collection-create-name-and-reference-length-edges#task#2 and cidr-collection-create-name-and-reference-pattern-edges#task#1).

Cause 3 of 4: CreateReusableDelegationSet with a CallerReference one character over the maximum.
AWS: Smithy: CreateReusableDelegationSet POST /2013-04-01/delegationset code 201, CallerReference -> Nonce @required @length min 1 max 128; errors include InvalidInput 400. Recorded: 400 InvalidInput "Invalid XML ; ... cvc-maxLength-valid: Value '<reference>' with length = '129' is not facet-valid with respect to maxLength '128' for type 'Nonce'." (the length and column are derived from the request; 'Nonce' and 128 are the model's).
Emulator: "1 validation error detected: Value '<reference>' at 'callerReference' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: same contract break; additionally the emulator names 'callerReference' where the wire element is CallerReference inside a Nonce-typed element.
Fix: the CreateReusableDelegationSet input validation / the shared string-facet refusal renderer.
Traces: route53-reusable-delegation-set-create-caller-reference-and-zone-id-length-edges#task#1 (cluster also covers that fixture's task#4).

Cause 4 of 4: UpdateHealthCheck with an InsufficientDataHealthStatus outside the modelled set.
AWS: Smithy: UpdateHealthCheck POST /2013-04-01/healthcheck/{HealthCheckId}, InsufficientDataHealthStatus -> InsufficientDataHealthStatus enum; errors {HealthCheckVersionMismatch 409, InvalidInput 400, NoSuchHealthCheck 404}. On the wire that enum is pattern-validated, and the recorded refusal is 400 InvalidInput "Invalid XML ; ... cvc-pattern-valid: Value '<value>' is not facet-valid with respect to pattern '[Hh][Ee][Aa][Ll][Tt][Hh][Yy]|[Uu][Nn][Hh][Ee][Aa][Ll][Tt][Hh][Yy]|[Ll][Aa][Ss][Tt][Kk][Nn][Oo][Ww][Nn][Ss][Tt][Aa][Tt][Uu][Ss]' for type 'InsufficientDataHealthStatus'." — i.e. the value is matched case-insensitively against a pattern, not against a literal enum list.
Emulator: "1 validation error detected: Value '<value>' at 'insufficientDataHealthStatus' failed to satisfy constraint: Member must satisfy enum value set: [Healthy, Unhealthy, LastKnownStatus]". Open issue 20261114T060602Z-cloudformation-cloudwatch-route53-route53-createhealthcheck-an-off-enum-insufficientdatahealthstatus-is-refused.md reports the same wording defect on CreateHealthCheck but carries no wire replay key for UpdateHealthCheck; this step is net-new and is not owned by it.
Why: besides the message mismatch, the pattern AWS applies is case-insensitive, so a caller sending 'HEALTHY' is accepted by AWS and would be refused here; the emulator's refusal text also advertises an exact-case enum contract AWS does not enforce.
Fix: UpdateHealthCheck's InsufficientDataHealthStatus validation and the refusal renderer (shared with CreateHealthCheck).
Traces: route53-update-health-check-insufficient-data-status-enum#task#2 (cluster also covers route53-update-health-check-ip-address-pattern#task#2 and #task#3, the IPAddress pattern form of the same renderer).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 780/894 steps passed, 101 mismatched, 4 errored, 9 blocked, bootstrap_signal=false, 58 divergence clusters (3 owned by open issues).

Cause 1 — cidr-collection-change-batch-size-bound#task#2, ChangeCidrCollection, expected 400 / actual 400: $.ErrorResponse.Error.Message expected "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: 118661; cvc-complex-type.2.4.d: Invalid content was found starting with element 'member'. No child element is expected at this point.", got "1 validation error detected: Value '1001 items' at 'changes' failed to satisfy constraint: Member must have length less than or equal to 1000".
Cause 2 — cidr-collection-create-name-and-reference-length-edges#task#1, CreateCidrCollection, 400/400: expected "Invalid XML ; ... cvc-maxLength-valid: Value 'sim2real-probe-r53-edge-<suffix>' with length = '65' is not facet-valid with respect to maxLength '64' for type 'CollectionName'.", got "1 validation error detected: Value '...' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64" (affected_count 3).
Cause 3 — route53-reusable-delegation-set-create-caller-reference-and-zone-id-length-edges#task#1, CreateReusableDelegationSet, 400/400: expected "... cvc-maxLength-valid: Value '<129-char reference>' with length = '129' is not facet-valid with respect to maxLength '128' for type 'Nonce'.", got "1 validation error detected: Value '...' at 'callerReference' failed to satisfy constraint: Member must have length less than or equal to 128" (affected_count 2).
Cause 4 — route53-update-health-check-insufficient-data-status-enum#task#2, UpdateHealthCheck, 400/400: expected "... cvc-pattern-valid: Value 'Degraded' is not facet-valid with respect to pattern '[Hh][Ee][Aa][Ll][Tt][Hh][Yy]|...' for type 'InsufficientDataHealthStatus'.", got "1 validation error detected: Value 'Degraded' at 'insufficientDataHealthStatus' failed to satisfy constraint: Member must satisfy enum value set: [Healthy, Unhealthy, LastKnownStatus]" (affected_count 3).

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): ChangeCidrCollection Changes @length 1..1000, errors include InvalidInput 400; CreateCidrCollection Name -> CollectionName @length 1..64; CreateReusableDelegationSet CallerReference -> Nonce @length 1..128; UpdateHealthCheck InsufficientDataHealthStatus -> enum, errors {HealthCheckVersionMismatch 409, InvalidInput 400, NoSuchHealthCheck 404}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture cidr-collection-change-batch-size-bound, step task#2 — POST /2013-04-01/cidrcollection/{Id} with 1001 Change elements; compare $.ErrorResponse.Error.Message with the cvc-complex-type.2.4.d schema refusal.
4. Cause 2: fixture cidr-collection-create-name-and-reference-length-edges, step task#1 — CreateCidrCollection with a 65-character Name; compare the message with the cvc-maxLength-valid refusal naming type 'CollectionName'.
5. Cause 3: fixture route53-reusable-delegation-set-create-caller-reference-and-zone-id-length-edges, step task#1 — CreateReusableDelegationSet with a 129-character CallerReference; expect the cvc-maxLength-valid refusal naming type 'Nonce'.
6. Cause 4: fixture route53-update-health-check-insufficient-data-status-enum, step task#2 — UpdateHealthCheck with InsufficientDataHealthStatus='Degraded'; expect the cvc-pattern-valid refusal naming type 'InsufficientDataHealthStatus'. Also check that a case-variant such as 'HEALTHY' is ACCEPTED.
