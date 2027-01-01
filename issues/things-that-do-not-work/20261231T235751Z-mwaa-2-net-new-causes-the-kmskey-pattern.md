Issue-Source: trace-sweep-divergence
Issue-Trace: mwaa-create-environment-pattern-members-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mwaa-create-environment-pattern-members-rejected mwaa-create-environment-team-config-members-validated mwaa-create-environment-teams-map-size-and-name-grammar-rejected mwaa-tag-resource-over-long-key-reaches-lookup
Issue-Shape-Id: com.amazonaws.mwaa#AmazonMWAA
Issue-Key: mwaa|CreateEnvironment|4xx->4xx|$.message
Issue-Key: mwaa|TagResource|4xx->4xx|$.message
Issue-Key: mwaa|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mwaa|TagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.mwaa#AmazonMWAA
Issue-Trace-Services: com.amazonaws.mwaa#AmazonMWAA
Issue-Commit: 7bb480b84d8e91b41bd18eab6c15cf78c9dc113b

# mwaa: 2 net-new causes — the KmsKey pattern-constraint message renders AWS's partition/region sub-expressions with the stale model quantifiers, and TagResource validates tag-map keys ahead of the resource lookup

> _Note: this issue was identified against the code base at commit `7bb480b84d8e91b41bd18eab6c15cf78c9dc113b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
Two net-new mwaa divergences, both in how input validation is rendered/ordered. Both must be closed before submitting.

Cause 1 of 2 — CreateEnvironment: the pattern-constraint message for a rejected `KmsKey` quotes a regular expression whose partition and region sub-expressions use the wrong quantifiers (fixture mwaa-create-environment-pattern-members-rejected, step task#3; cluster also covers mwaa-create-environment-team-config-members-validated task#1/#4/#5 and mwaa-create-environment-teams-map-size-and-name-grammar-rejected task#2/#3/#4/#5).
  AWS: a KmsKey that does not match the service's pattern is refused with HTTP 400, error code `ValidationException` (Smithy: CreateEnvironment errors include ValidationException @httpError 400; com.amazonaws.mwaa#ValidationException, single `message` member), and the message is the standard AWS constraint-violation sentence: `1 validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>`. Fixed text is `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: `; the variable parts are the rejected value and the member name taken from the request, and the pattern, which is the one the live service enforces. The recorded response shows the live pattern as `(((arn:aws(-[a-z]+)*:kms:[a-z]{2}(-[a-z]+)+-\d:\d+:)?key\/)?[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}|(arn:aws(-[a-z]+)*:kms:[a-z]{2}(-[a-z]+)+-\d:\d+:)?alias/.+)` — partition suffix `(-[a-z]+)*` and region body `[a-z]{2}(-[a-z]+)+-\d`.
  Emulator: same status (400) and same sentence frame, but it renders the pattern straight out of the checked-in model (@pattern on com.amazonaws.mwaa#KmsKey: `^(((arn:aws(-[a-z]+)?:kms:[a-z]{2}-[a-z]+-\d:\d+:)?key\/)?...|(arn:aws(-[a-z]+)?:kms:[a-z]{2}-[a-z]+-\d:\d+:)?alias/.+)$`), so it emits `(-[a-z]+)?` where AWS emits `(-[a-z]+)*` and `[a-z]{2}-[a-z]+-\d` where AWS emits `[a-z]{2}(-[a-z]+)+-\d`. The local model is stale relative to the service, and the emulator both validates and reports against the stale form.
  Why: a client that parses or asserts on the quoted pattern (or that regenerates a key id to satisfy it) is handed a narrower expression than the one actually enforced — ARNs in multi-segment partitions (aws-us-gov-style suffixes) and multi-segment regions are described as invalid when the live service accepts them, so retry/repair logic derived from the message is wrong. Anything diffing error bodies against AWS sees every KmsKey-rejection body differ.
  Fix: CreateEnvironment's input validation and its constraint-message rendering — the pattern source used for the KmsKey member (and the matching acceptance check), not the generic message template, which is already correct.
  Hypothesis: the same stale-quantifier rendering is why the sibling team-config / teams-map fixtures in this cluster also mismatch only on $.message at an otherwise correct 400.
  Note: this is the same class of defect as the already-open issue "mwaa UpdateEnvironment: the pattern-constraint message renders the S3 bucket ARN regex with '(-[a-z]+)?' instead of AWS's '(-[a-z]+)*'" (20261229T121359Z-mwaa-s3-mwaa-updateenvironment-...), but on a different operation and a different member, so it is not covered by it; see also "mwaa: constraint-violation messages summarise collections as '<n> items'/'<n> entries' ..." (20261229T121359Z-mwaa-constraint-violation-messages-...).

Cause 2 of 2 — TagResource: an over-long tag-map key is refused by constraint validation instead of reaching the resource lookup (fixture mwaa-tag-resource-over-long-key-reaches-lookup, step task#2).
  AWS: for TagResource on an environment ARN that does not exist, the resource lookup decides the response even when a tag key violates the TagKey constraints — the recorded response is HTTP 404 with body message `Resource was not found` (Smithy: TagResource errors include ResourceNotFoundException @httpError 404, com.amazonaws.mwaa#ResourceNotFoundException; TagMap key target TagKey carries @length 1..128 and @pattern `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`, which the live service evidently does not enforce ahead of the lookup). The message here is entirely fixed text. Recorded behavior only as to the ordering.
  Emulator: HTTP 400 with `x-amzn-errortype: ValidationException` and message `1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]` — it runs the modelled TagMap key constraints first and never performs the lookup.
  Why: a client gets a retryable-looking 400 ValidationException about its tag key when the real fault is that the environment does not exist; error handling keyed on ResourceNotFoundException (create-then-tag reconciliation, idempotent tag sweeps that tolerate a missing resource) never fires, and the status differs too (404 vs 400) so generic retry classification diverges.
  Fix: the TagResource handler's ordering — resolve the ResourceArn against state and raise ResourceNotFoundException (`Resource was not found`, 404) before applying the TagMap key length/pattern constraints.
  Traces: mwaa-tag-resource-over-long-key-reaches-lookup#task#2.

Traces (whole bundle): mwaa-create-environment-pattern-members-rejected#task#3 (representative, +7 clustered CreateEnvironment steps), mwaa-tag-resource-over-long-key-reaches-lookup#task#2.

## Evidence
Replay of simparity-wire-aws-v1 (26 fixtures, 70 steps, 61 passed, 9 mismatched, score 87.1%), emulator up.

Cause 1 — cluster service=mwaa|CreateEnvironment|status=400->400|keys=$.message, 8 affected steps, representative mwaa-create-environment-pattern-members-rejected#task#3:
  expected status 400, actual status 400
  $.message expected: "1 validation error detected: Value 'not-a-key-id' at 'kmsKey' failed to satisfy constraint: Member must satisfy regular expression pattern: (((arn:aws(-[a-z]+)*:kms:[a-z]{2}(-[a-z]+)+-\d:\d+:)?key\/)?[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}|(arn:aws(-[a-z]+)*:kms:[a-z]{2}(-[a-z]+)+-\d:\d+:)?alias/.+)"
  $.message actual:   "1 validation error detected: Value 'not-a-key-id' at 'kmsKey' failed to satisfy constraint: Member must satisfy regular expression pattern: (((arn:aws(-[a-z]+)?:kms:[a-z]{2}-[a-z]+-\d:\d+:)?key\/)?[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}|(arn:aws(-[a-z]+)?:kms:[a-z]{2}-[a-z]+-\d:\d+:)?alias/.+)"
  Difference is confined to the partition suffix quantifier ((-[a-z]+)* vs (-[a-z]+)?) and the region body ([a-z]{2}(-[a-z]+)+-\d vs [a-z]{2}-[a-z]+-\d), in both alternatives. 'not-a-key-id' is this recording's value filling the template, not part of the requirement.
  Other affected: mwaa-create-environment-team-config-members-validated#task#1, #task#4, #task#5; mwaa-create-environment-teams-map-size-and-name-grammar-rejected#task#2, #task#3, #task#4, #task#5.
  Model on disk (services/service-com-amazonaws-mwaa-amazonmwaa/smithy-model/com-amazonaws-mwaa-amazonmwaa.json) agrees with the ACTUAL, not the expected: KmsKey @pattern ^(((arn:aws(-[a-z]+)?:kms:[a-z]{2}-[a-z]+-\d:\d+:)?key\/)?...$.

Cause 2 — cluster service=mwaa|TagResource|status=404->400|keys=$.message,$headers.x-amzn-errortype,status, 1 affected step, mwaa-tag-resource-over-long-key-reaches-lookup#task#2:
  status: expected 404, got 400
  $.message: expected 'Resource was not found', got "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]"
  $headers.x-amzn-errortype: expected '<shaped-not-asserted>', got 'ValidationException' (AWS would carry ResourceNotFoundException for a 404)
  Smithy: TagResource -> errors ResourceNotFoundException(404) | ValidationException(400) | InternalServerException(500); TagMap key TagKey @length 1..128, @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture mwaa-create-environment-pattern-members-rejected, step task#3 — CreateEnvironment (PUT /environments/{Name}) with a KmsKey that matches no accepted form (e.g. a bare non-UUID token). Observe the 400 ValidationException body quotes the pattern with '(-[a-z]+)?' and '[a-z]{2}-[a-z]+-\d' where AWS quotes '(-[a-z]+)*' and '[a-z]{2}(-[a-z]+)+-\d'. Same for the 7 other steps in the cluster (mwaa-create-environment-team-config-members-validated task#1/#4/#5, mwaa-create-environment-teams-map-size-and-name-grammar-rejected task#2/#3/#4/#5).
4. Cause 2: replay fixture mwaa-tag-resource-over-long-key-reaches-lookup, step task#2 — TagResource (POST /tags/{ResourceArn}) against an environment ARN that does not exist in state, with a tag key longer than 128 characters. Expect 404 ResourceNotFoundException with message 'Resource was not found'; observe 400 ValidationException with the tag-map-key constraint message and x-amzn-errortype: ValidationException.
