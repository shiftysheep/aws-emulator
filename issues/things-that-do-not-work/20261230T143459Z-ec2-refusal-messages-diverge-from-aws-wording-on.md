Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-access-scope-packet-header-ports-and-addresses
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-access-scope-packet-header-ports-and-addresses ec2-describe-launch-templates-name-entry-length-bounds ec2-describe-launch-templates-name-grammar ec2-get-instance-types-from-requirements-local-storage-values ec2-instance-requirements-accelerator-manufacturer-enum ec2-instance-requirements-burstable-performance-enum-values ec2-instance-types-from-requirements-bare-metal-values ec2-secondary-network-client-token-replay
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateNetworkInsightsAccessScope|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeLaunchTemplates|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateSecondaryNetwork|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261230T143459Z-ec2-parameter-refusals-answer-non-aws-error-codes.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# EC2 refusal messages diverge from AWS wording on four operations

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkInsightsAccessScope

## Description
4 causes. These four refusals carry the right HTTP status and the right error code, but the Message element is reworded, so a client matching on the published text — or an operator reading it — sees a sentence no AWS Region emits. The error message is part of the contract, so each is a defect. The open issue 'ec2 parameter-refusal error codes and messages do not match AWS wording (4 causes)' (20261229T034022Z-ec2-parameter-refusal-error-codes-and-messages-do.md) covers other operations and does not carry these replay keys.

Cause 1 of 4: CreateNetworkInsightsAccessScope with a DestinationAddresses entry that is neither an IP nor a CIDR.
  AWS: recorded behavior only — HTTP 400 with message 'DestinationAddresses can either be a valid IP or a valid CIDR'. The whole sentence is fixed text for this error class; only the member name (DestinationAddresses / SourceAddresses) varies with which packet-header member was bad.
  Emulator: 'DestinationAddresses can either be a valid IP address or a CIDR block' — same meaning, rewritten ('a valid IP address' for 'a valid IP', 'a CIDR block' for 'a valid CIDR').
  Why: a client asserting on AWS's published sentence does not match, and the emulator's text cannot be used to recognise the condition.
  Fix: the CreateNetworkInsightsAccessScope packet-header validation must emit AWS's exact sentence.
  Traces: ec2-access-scope-packet-header-ports-and-addresses#task#3 (cluster also covers #task#4).

Cause 2 of 4: DescribeLaunchTemplates with a LaunchTemplateName entry that violates the name rule.
  AWS: recorded behavior only — HTTP 400 with message 'The following launch template names are malformed: <name>[, <name>...]'. The fixed text is 'The following launch template names are malformed: ' and the variable part is the list of offending names taken from the request, so the client learns WHICH names were rejected.
  Emulator: a generic rule statement instead — 'A launch template name must be between 3 and 128 characters, and may contain letters, numbers, and the following characters: - ( ) . / _.' — which names no offending entry.
  Why: with a multi-entry LaunchTemplateNames filter, a client cannot tell which entry it must correct.
  Fix: the DescribeLaunchTemplates handler's name validation must accumulate the offending names and render AWS's list sentence.
  Traces: ec2-describe-launch-templates-name-entry-length-bounds#task#4 (cluster also covers #task#6 and ec2-describe-launch-templates-name-grammar#task#3..#4).

Cause 3 of 4: GetInstanceTypesFromInstanceRequirements with LocalStorage outside its enum.
  AWS: Smithy: com.amazonaws.ec2#LocalStorage = included, required, excluded. The recording shows HTTP 400 with message "The value '<value>' for LocalStorage is not valid. Valid values: [included, excluded, required]" — the fixed text is the template around the member name, and the admitted-value list AWS renders is in the order included, excluded, required (which is NOT the model's member order).
  Emulator: the same sentence with the list in the model's declaration order, '[included, required, excluded]'.
  Why: a client that asserts the admitted-value list verbatim, or parses it to offer a correction, sees a list AWS does not print.
  Fix: the enum-refusal serializer for instance-requirements members must render the admitted values in AWS's published order rather than the Smithy declaration order.
  Traces: ec2-get-instance-types-from-requirements-local-storage-values#task#4 (7-step cluster, including #task#5, ec2-instance-requirements-accelerator-manufacturer-enum#task#1..#2, ec2-instance-requirements-burstable-performance-enum-values#task#2..#3, ec2-instance-types-from-requirements-bare-metal-values#task#3).

Cause 4 of 4: CreateSecondaryNetwork replayed with the same ClientToken but different arguments.
  AWS: recorded behavior only — HTTP 400 with the idempotency message 'Wrong arguments for request with token <token>'. The fixed text is 'Wrong arguments for request with token ' and the variable part is the ClientToken from the request, so the client can correlate the refusal with the token it reused.
  Emulator: a generic sentence with no token — 'Parameters on this idempotent request are inconsistent with parameters used in previous request(s)'.
  Why: with several in-flight idempotent requests a client cannot tell which token it collided on.
  Fix: the client-token replay check (shared across EC2's idempotent creates) must render AWS's sentence and interpolate the submitted token.
  Traces: ec2-secondary-network-client-token-replay#task#3.

## Evidence
Cause 1 — ec2-access-scope-packet-header-ports-and-addresses#task#3, CreateNetworkInsightsAccessScope, 400->400. Message expected 'DestinationAddresses can either be a valid IP or a valid CIDR', got 'DestinationAddresses can either be a valid IP address or a CIDR block'. 2 steps.
Cause 2 — ec2-describe-launch-templates-name-entry-length-bounds#task#4, DescribeLaunchTemplates, 400->400. Message expected 'The following launch template names are malformed: sim2real-probe-ec2ltd-6badac40233d24d0-qqqq...' , got 'A launch template name must be between 3 and 128 characters, and may contain letters, numbers, and the following characters: - ( ) . / _.'. 4 steps.
Cause 3 — ec2-get-instance-types-from-requirements-local-storage-values#task#4, GetInstanceTypesFromInstanceRequirements, 400->400. Message expected "The value 'Required' for LocalStorage is not valid. Valid values: [included, excluded, required]", got "The value 'Required' for LocalStorage is not valid. Valid values: [included, required, excluded]". 7 steps.
Cause 4 — ec2-secondary-network-client-token-replay#task#3, CreateSecondaryNetwork, 400->400. Message expected 'Wrong arguments for request with token sim2real-probe-ec2-tok-542bec22', got 'Parameters on this idempotent request are inconsistent with parameters used in previous request(s)'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Cause 1: fixture ec2-access-scope-packet-header-ports-and-addresses, step task#3 — CreateNetworkInsightsAccessScope with a DestinationAddresses entry that is neither an IP nor a CIDR; compare the Message element.
3. Cause 2: fixture ec2-describe-launch-templates-name-entry-length-bounds, step task#4 — DescribeLaunchTemplates with an over-length LaunchTemplateName; the message must list the offending name.
4. Cause 3: fixture ec2-get-instance-types-from-requirements-local-storage-values, step task#4 — GetInstanceTypesFromInstanceRequirements with LocalStorage='Required'; the admitted-value list must read [included, excluded, required].
5. Cause 4: fixture ec2-secondary-network-client-token-replay, step task#3 — reissue CreateSecondaryNetwork with the same ClientToken and changed arguments; the message must be 'Wrong arguments for request with token <token>'.
