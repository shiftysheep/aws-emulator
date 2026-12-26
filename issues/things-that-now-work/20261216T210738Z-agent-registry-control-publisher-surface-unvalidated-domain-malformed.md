Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: agent-registry-control.publisher-domain-without-tld-rejected agent-registry-control.publisher-lifecycle-lists-until-deleted agent-registry-control.validate-publisher-while-verification-pending-rejected agent-registry-control.publisher-second-token-for-same-domain-rejected agent-registry-control.association-approval-without-publisher-association-denied
Issue-Shape-Id: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Key: agent-registry-control.publisher-domain-without-tld-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: agent-registry-control.publisher-lifecycle-lists-until-deleted|run#9|AssertionError|assert re.match(shape, arn), f"publisher ARN {arn!r} does not name this account and domain"
Issue-Key: agent-registry-control.validate-publisher-while-verification-pending-rejected|run#8|AssertionError|assert shape, f"publisherArn {arn!r} is not a region-less domain publisher ARN"
Issue-Key: agent-registry-control.publisher-second-token-for-same-domain-rejected|run#11|AssertionError|assert refused == ("ConflictException",
Issue-Key: agent-registry-control.association-approval-without-publisher-association-denied|run#18|AssertionError|assert message == "Access denied.", f"a decision with no association was refused with {message!r}"
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Trace-Services: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# agent-registry-control publisher surface: unvalidated domain, malformed publisherArn, wrong refusal messages and challenge token form (5 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePublisher

## Description
Five distinct root causes in the agent-registry-control publisher surface, all grounded in failing behavioral checks. (The one open agent-registry-control issue, 20261109T123922Z-agent-registry-control-cloudformation-aws-agentregistry-registry-registryrecord.md, covers only CloudFormation resource-type registration and does not cover any of these.)

Cause 1 of 5: CreatePublisher does not enforce the domain pattern on value.domain.
AWS: Smithy: CreatePublisher.value -> Identifier (union) member `domain` targets DomainName with @length min 1 max 253 and @pattern ^(?=.{1,253}$)([a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}$ ; doc: "The name must have at least two labels". A value failing a modeled constraint is refused with the modeled ValidationException (errorKind client, httpError 400). The AWS constraint-violation message for a single failing member is the fixed text "1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — fixed text is everything but the member path and the pattern, which are taken from the model/request (here member path `value.domain` and the DomainName pattern above, which AWS renders without the anchors).
Emulator: a bare single-label host name (no top-level label) is ACCEPTED: HTTP 201 with a fully formed publisher (status ACTION_REQUIRED, domainChallenge, publisherArn), creating a resource AWS would never create. No ValidationException is raised at all.
Why: a client that relies on AWS rejecting an unqualified domain silently gets a publisher it cannot ever verify (there is no such DNS zone), and negative-path code that expects ValidationException/400 instead sees 201 and proceeds.
Fix: input validation for CreatePublisher — the Identifier/DomainName pattern+length constraint must be applied before the handler creates state, and must emit ValidationException with the standard constraint-violation message.
Traces: agent-registry-control.publisher-domain-without-tld-rejected

Cause 2 of 5: publisherArn is not a publisher ARN — the resource path and unique suffix are missing.
AWS: Smithy: CreatePublisher output member publisherArn targets PublisherIdentifierArn, @length 1..2048, @pattern ^arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+$ — a region-less, account-qualified ARN whose resource part names the publisher. Recorded behavior: the resource part is `publisher/domain/<domain>/<16 lowercase hex>` — the literal segments `publisher` and `domain`, the request's domain, and a per-publisher hex id — which is why a re-created publisher for the same domain gets a different ARN than the deleted one.
Emulator: the resource part is the bare domain with no `publisher/domain/` prefix and no hex suffix, e.g. `arn:aws:agent-registry::<account>:<domain>.example.com` instead of `arn:aws:agent-registry::<account>:publisher/domain/<domain>.example.com/<16 hex>`.
Why: the ARN does not identify a publisher resource, so anything parsing it (IAM resource matching, ARN-to-resource routing, CloudFormation physical ids) cannot tell a publisher from any other agent-registry resource; and because there is no unique suffix, a deleted-then-recreated publisher for the same domain is indistinguishable from the old one.
Fix: the CreatePublisher handler's ARN construction (and whatever GetPublisher/ListPublishers echo back), in the publisher state/identity layer.
Traces: agent-registry-control.publisher-lifecycle-lists-until-deleted, agent-registry-control.validate-publisher-while-verification-pending-rejected

Cause 3 of 5: CreatePublisher's duplicate-domain ConflictException carries the wrong message.
AWS: Smithy: CreatePublisher error ConflictException (errorKind client, httpError 409), doc "The request conflicts with the current state of the resource." Recorded behavior: when the account already holds an identifier for the requested value and a NEW clientToken is used, the refusal message is the fixed text "This account already has an identifier for this value." — it has no variable parts.
Emulator: the code is right (ConflictException) but the message is "A publisher for domain '<domain>' already exists in this account" — different wording, and it interpolates the domain where AWS interpolates nothing.
Why: clients and test suites that branch on the refusal message (and operators reading logs) see a message AWS never emits; the message is part of the error contract, not cosmetic.
Fix: the CreatePublisher handler's duplicate-identifier conflict branch (error construction), not the state check itself, which already fires correctly.
Traces: agent-registry-control.publisher-second-token-for-same-domain-rejected

Cause 4 of 5: UpdatePublisherAssociationApprovalStatus's AccessDeniedException carries the wrong message and leaks internal state.
AWS: Smithy: UpdatePublisherAssociationApprovalStatus (PATCH /associations/{recordArn+}) errors include AccessDeniedException (errorKind client, httpError 403), doc "The caller is not authorized to perform the requested action." Recorded behavior: a curator decision on a registry record the caller never associated with a publisher is refused with the fixed text "Access denied." — no variable parts; AWS deliberately does not disclose whether the association exists.
Emulator: the code is right (AccessDeniedException) but the message is "No publisher association for registry record <recordArn> in this account.", substituting an existence disclosure (and the record ARN) for AWS's opaque text.
Why: beyond the message mismatch, this turns an authorization refusal into an existence oracle — a caller can enumerate which records have publisher associations from the 403 text alone, which is exactly what AWS's opaque wording prevents.
Fix: the UpdatePublisherAssociationApprovalStatus handler's authorization branch (error construction).
Traces: agent-registry-control.association-approval-without-publisher-association-denied

Cause 5 of 5: domainChallenge.recordValue is not an aws-ard token.
AWS: Smithy: DomainChallenge.recordValue targets ChallengeRecordValue, required, @length 1..1024, doc "The value to publish in the DNS TXT record." Recorded behavior: the value is the fixed prefix "aws-ard:" followed by a base64url token ([A-Za-z0-9_-]+) — the prefix is fixed text, the token is per-challenge state.
Emulator: recordValue is a bare lowercase-hex string with no "aws-ard:" prefix (observed in the CreatePublisher 201 body, e.g. a 48-char hex blob), so it does not match aws-ard:[A-Za-z0-9_-]+.
Why: a client that publishes this TXT record verbatim writes a value real AWS verification would never accept, and tooling that detects/filters AWS domain-ownership TXT records by the aws-ard: prefix cannot recognise it.
Fix: the publisher domain-challenge generator in the CreatePublisher handler / publisher state.
Traces: agent-registry-control.publisher-lifecycle-lists-until-deleted (the check asserting recordValue matches aws-ard:[A-Za-z0-9_-]+; it currently aborts earlier on Cause 2, so re-replay it after Cause 2 is fixed)

## Evidence
Cause 1 — expected ValidationException/400 with "1 validation error detected: Value at 'value.domain' failed to satisfy constraint: Member must satisfy regular expression pattern: (?=.{1,253}$)([a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}"; actual: HTTP 201 success — AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'value': {'domain': '<bare-label>'}, 'identifierType': 'DOMAIN', 'status': 'ACTION_REQUIRED', ...}

Cause 2 — expected publisherArn matching ^arn:aws[a-z-]*:agent-registry::<account>:publisher/domain/<domain>/[0-9a-f]{16}$; actual: AssertionError: publisher ARN 'arn:aws:agent-registry::000000000000:<label>.example.com' does not name this account and domain / AssertionError: publisherArn 'arn:aws:agent-registry::000000000000:<label>.example.com' is not a region-less domain publisher ARN.

Cause 3 — expected ('ConflictException', 'This account already has an identifier for this value.'); actual: AssertionError: a second client token for the same domain gave ('ConflictException', "A publisher for domain '<domain>.example.com' already exists in this account").

Cause 4 — expected ('AccessDeniedException', 'Access denied.'); actual: AssertionError: a decision with no association was refused with 'No publisher association for registry record arn:aws:agent-registry:<region>:<account>:registry/<registryId>/record/<recordId> in this account.'

Cause 5 — expected domainChallenge.recordValue to fullmatch aws-ard:[A-Za-z0-9_-]+; actual, from the CreatePublisher 201 body: 'domainChallenge': {'recordName': '_acme-challenge.<label>', 'recordValue': '<48 lowercase hex chars>'} — no aws-ard: prefix.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (emulator boots and serves agent-registry-control).
2. Cause 1: CreatePublisher with value={'domain': '<single-label-host>'} (no dot / no top-level label). Emulator returns 201; AWS returns ValidationException 400.
3. Causes 2 and 5: CreatePublisher with value={'domain': '<label>.example.com'}. Inspect publisherArn (bare domain as the resource part, no publisher/domain/ prefix, no 16-hex suffix) and domainChallenge.recordValue (bare hex, no aws-ard: prefix).
4. Cause 3: CreatePublisher twice for the same domain with two DIFFERENT clientToken values. The second call raises ConflictException with the message 'A publisher for domain ... already exists in this account' instead of 'This account already has an identifier for this value.'
5. Cause 4: CreateRegistry -> wait READY -> CreateRegistryRecord -> wait DRAFT -> DisassociatePublisher(recordArn) -> UpdatePublisherAssociationApprovalStatus(recordArn=..., approvalStatus='APPROVED', approvalStatusReason='meets the bar'). The AccessDeniedException message is 'No publisher association for registry record <recordArn> in this account.' instead of 'Access denied.'
