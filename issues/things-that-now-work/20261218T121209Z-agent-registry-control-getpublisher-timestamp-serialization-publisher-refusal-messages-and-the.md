Issue-Source: trace-sweep-divergence
Issue-Trace: agent-registry-control-publisher-association-listing
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: agent-registry-control-publisher-association-listing agent-registry-control-publisher-domain-lifecycle
Issue-Shape-Id: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Key: agent-registry-control|GetPublisher|2xx->2xx|$.createdAt
Issue-Key: agent-registry-control|GetPublisher|2xx->2xx|$.updatedAt
Issue-Key: agent-registry-control|ListPublisherAssociations|4xx->2xx|$.message
Issue-Key: agent-registry-control|ListPublisherAssociations|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: agent-registry-control|ListPublisherAssociations|4xx->2xx|status
Issue-Key: agent-registry-control|CreatePublisher|4xx->4xx|$.message
Issue-Related: 20261218T121209Z-agent-registry-control-publisher-arns-omit-the-publisher-domain-resource-path.md
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Trace-Services: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: f33dee44e30ff785c42bdd910e11a7e54ba2fa41

# GetPublisher timestamp serialization, publisher refusal messages and the missing ListPublisherAssociations 403

> _Note: this issue was identified against the code base at commit `f33dee44e30ff785c42bdd910e11a7e54ba2fa41`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPublisher

## Description
Four wire-replay divergence clusters in the agent-registry-control publisher surface that are independent of the ARN-shape bundle filed alongside this one (title beginning 'Publisher ARNs omit the publisher/domain resource path'): response-field serialization, two refusal messages, and one authorization check that does not fire at all. The open issue 20261216T210738Z-agent-registry-control-publisher-surface-unvalidated-domain-malformed.md covers the duplicate-domain message and a different operation's AccessDenied message from the BEHAVIORAL corpus, but carries no wire replay key, so none of these fixture steps are gated by it; the timestamp serialization and the ListPublisherAssociations authorization gap are not in it at all.

Cause 1 of 4: Publisher timestamps are serialized in a form the recorded protocol never uses.
AWS: Smithy: Publisher.createdAt and Publisher.updatedAt are required members targeting smithy.api#Timestamp with NO @timestampFormat trait; the service's only protocol is aws.protocols#restJson1, whose default timestamp serialization in a JSON body is epoch-seconds (a JSON number, fractional precision allowed). The recorded response asserts a shape for both members that the emulator's value does not satisfy.
Emulator: both members are emitted as an ISO-8601 microsecond string, e.g. '2026-12-18T12:06:23.066539Z' (replay: $.createdAt and $.updatedAt value_mismatch against the recorded shape, on GetPublisher 200 and on the CreatePublisher 201 bodies in both fixtures). The timestamp's instant is a per-run value and is not the finding; the serialized FORM is.
Why: a generated SDK deserializing a restJson1 Timestamp member expects the protocol's default epoch-seconds encoding, so it either fails to parse the member or yields a wrong instant - and createdAt/updatedAt are required, so there is no fallback path.
Fix: the restJson1 timestamp serializer used by the publisher response serializers (GetPublisher, CreatePublisher and every shape carrying Publisher/PublisherSummary members) must emit the protocol default rather than an ISO-8601 string with microsecond precision.
Traces: agent-registry-control-publisher-association-listing#task#2 (GetPublisher 200); also visible in agent-registry-control-publisher-association-listing#task#1 and agent-registry-control-publisher-domain-lifecycle#task#1, whose clusters are bundled in the ARN issue.

Cause 2 of 4: GetPublisher's not-found message interpolates the ARN where AWS's text has no variable parts.
AWS: Smithy: GetPublisher error ResourceNotFoundException (errorKind client, httpError 404), doc 'The requested resource was not found.'; its message member targets NonBlankString. Recorded behavior: reading a publisher that does not exist in the account answers 404 with the message 'Publisher not found.' - that whole string is fixed text; it has no request- or state-derived parts, and deliberately does not echo what was looked up.
Emulator: the status (404) and error type are right, but the message is 'Publisher with ARN <publisherArn> not found.' - different wording, and it interpolates the request's ARN where AWS interpolates nothing.
Why: the message is part of the error contract - clients and test suites that branch on it see text AWS never emits, and echoing the looked-up ARN back turns a not-found into a reflector of caller input.
Fix: the GetPublisher handler's not-found branch (error construction), not the state lookup, which fires correctly.
Traces: agent-registry-control-publisher-association-listing#task#6

Cause 3 of 4: ListPublisherAssociations answers 200 where AWS denies the caller with 403.
AWS: Smithy: ListPublisherAssociations (GET /associations, 200) takes publisherArn as an @httpQuery member and models AccessDeniedException (errorKind client, httpError 403), doc 'The caller is not authorized to perform the requested action.' Recorded behavior: listing the associations of a publisher the account is not entitled to read is refused with 403, header x-amzn-errortype: AccessDeniedException and the message 'Access denied.' - fixed text with no variable parts; AWS deliberately does not disclose whether the publisher exists.
Emulator: HTTP 200 with a normal association listing and no error at all (replay: status expected 403, got 200; $.message expected 'Access denied.', got None; header x-amzn-errortype missing). The authorization check for this operation never runs.
Why: this is an authorization gap, not a cosmetic one - a caller can read, and enumerate, publisher associations the service would refuse, and negative-path client code that expects AccessDeniedException instead proceeds on a successful listing.
Fix: the ListPublisherAssociations handler's authorization branch (the entitlement check on the publisherArn query parameter), which must raise AccessDeniedException 403 with the opaque message 'Access denied.'
Traces: agent-registry-control-publisher-association-listing#task#7

Cause 4 of 4: CreatePublisher's duplicate-identifier ConflictException carries the wrong message.
AWS: Smithy: CreatePublisher error ConflictException (errorKind client, httpError 409), doc 'The request conflicts with the current state of the resource.' Recorded behavior: when the account already holds an identifier for the requested value, the refusal message is the fixed text 'This account already has an identifier for this value.' - no variable parts, and in particular no domain interpolated.
Emulator: the status (409) and error type are right, but the message is "A publisher for domain '<domain>' already exists in this account" - different wording, interpolating the request's domain where AWS interpolates nothing.
Why: clients branching on the refusal text see a message AWS never emits; the message is part of the error contract.
Fix: the CreatePublisher handler's duplicate-identifier conflict branch (error construction); the state check itself already fires correctly.
Traces: agent-registry-control-publisher-domain-lifecycle#task#3

## Evidence
Replay of simparity-wire-aws-v1 (score 88.0%, 16 of 133 steps mismatched, all in agent-registry-control).

Cause 1 - agent-registry-control-publisher-association-listing#task#2, GetPublisher 200: $.createdAt and $.updatedAt value_mismatch against the recorded shape, actual '2026-12-18T12:06:23.066539Z' (ISO-8601, microsecond precision) where restJson1 serializes an untraited Timestamp as epoch-seconds.
Cause 2 - agent-registry-control-publisher-association-listing#task#6, GetPublisher 404: $.message expected 'Publisher not found.', got 'Publisher with ARN arn:aws:agent-registry::000000000000:<domain> not found.'
Cause 3 - agent-registry-control-publisher-association-listing#task#7, ListPublisherAssociations: status expected 403, got 200; $.message expected 'Access denied.', got None; $headers.x-amzn-errortype expected AccessDeniedException, got None.
Cause 4 - agent-registry-control-publisher-domain-lifecycle#task#3, CreatePublisher 409: $.message expected 'This account already has an identifier for this value.', got "A publisher for domain '<domain>' already exists in this account".

## Steps to Reproduce
1. git_clone, then replay_wire_corpus (trace set simparity-wire-aws-v1) - the emulator boots and serves agent-registry-control.
2. Cause 1: POST /publishers for a domain, then GET /publishers/{publisherArn}. createdAt/updatedAt come back as ISO-8601 microsecond strings instead of the restJson1 default epoch-seconds encoding.
3. Cause 2: GET /publishers/{publisherArn} for a publisher that does not exist (e.g. after deleting it). The 404 message is 'Publisher with ARN <arn> not found.' instead of 'Publisher not found.'
4. Cause 3: GET /associations?publisherArn=<a publisher the caller is not entitled to read>. The emulator answers 200 with a listing; AWS answers 403 AccessDeniedException with the message 'Access denied.'
5. Cause 4: POST /publishers twice for the same domain with two different clientToken values. The second call is 409 ConflictException but with the message "A publisher for domain '<domain>' already exists in this account" instead of 'This account already has an identifier for this value.'
