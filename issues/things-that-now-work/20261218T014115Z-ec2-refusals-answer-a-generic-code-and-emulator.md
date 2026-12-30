Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-egress-only-internet-gateways-max-results-range
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-egress-only-internet-gateways-max-results-range ec2-describe-fast-snapshot-restores-max-results-bounds ec2-describe-instance-credit-specifications-max-results-range ec2-describe-flex-cost-allocation-association-id-pattern ec2-fca-policy-association-id-length-bounds ec2-flex-cost-allocation-association-ids-count-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeEgressOnlyInternetGateways|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeEgressOnlyInternetGateways|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeFastSnapshotRestores|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeInstanceCreditSpecifications|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInstanceCreditSpecifications|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicyAssociations|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicyAssociations|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# ec2 refusals answer a generic code and emulator wording instead of each operation's documented refusal

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEgressOnlyInternetGateways

## Description
4 causes. EC2 refuses a malformed request with the error CODE and the SENTENCE that the individual operation defines; this emulator answers one canned refusal per fault class - a canned pagination body ('InvalidMaxResults' plus 'Value ( <n> ) for parameter maxResults is invalid. Expecting a value {greater|smaller} than or equal to <bound>.') for page-size faults, and the framework 'ValidationError' / '1 validation error detected: ...' body for pattern faults. The HTTP status (400) matches in all four clusters; the code and/or the message do not. In every message below the fixed text is AWS's wording and the variable parts are the rejected value, the member name and the operation's own bound, taken from the request and from the model's constraint. Related open issues that do NOT cover these clusters (none of them carries these replay keys): 20261217T094653Z-ec2-page-size-refusals-answer-invalidmaxresults-instead-of.md, 20261217T094653Z-ec2-maxresults-floor-refusals-answer-invalidparameter-with-an.md, 20261217T064940Z-ec2-pagination-refusals-carry-a-canned-invalidmaxresults-body.md and 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md.

Cause 1 of 4: DescribeEgressOnlyInternetGateways, MaxResults below the floor.
  AWS: 400, Error.Code 'InvalidParameterValue', Error.Message 'Value (<value>) for parameter maxResults is invalid. Expecting a value greater than 5.' - fixed text is the whole sentence; the variable parts are the rejected value and the floor named by the member's @range. Smithy: DescribeEgressOnlyInternetGateways.MaxResults targets DescribeEgressOnlyInternetGatewaysMaxResults @range min 5 max 255; the operation models no errors, so the code/sentence are recorded behavior only.
  Emulator: 400, Error.Code 'InvalidMaxResults', Error.Message 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5.' - a different code, padded parentheses, and 'greater than or equal to' where AWS says 'greater than'.
  Why: a client branching on Error.Code sees an undocumented code for this operation and cannot map the refusal back to MaxResults; a client surfacing the message shows the wrong rule.
  Fix: the operation's input validation / error serializer for MaxResults (the shared pagination refusal helper must be per-operation).
  Traces: ec2-describe-egress-only-internet-gateways-max-results-range#task#4 (also #task#6).

Cause 2 of 4: DescribeFastSnapshotRestores, MaxResults above the ceiling.
  AWS: 400 with Error.Message 'Value (<value>) for parameter MaxResults is invalid. Parameter must be less than or equal to 200.' - note the capitalised member name 'MaxResults' and the 'Parameter must be less than or equal to <max>' clause; variable parts are the rejected value and the ceiling. Recorded behavior only (no modeled error).
  Emulator: 400 with Error.Message 'Value ( 201 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 200.' - lower-camel member name and the emulator's own 'Expecting a value smaller than or equal to' clause. Error.Code matches.
  Why: the sentence a client logs or matches on is not AWS's, and it names a wire member rather than the documented parameter.
  Fix: DescribeFastSnapshotRestores input validation / error serializer.
  Traces: ec2-describe-fast-snapshot-restores-max-results-bounds#task#2.

Cause 3 of 4: DescribeInstanceCreditSpecifications, MaxResults below the floor.
  AWS: 400, Error.Code 'InvalidRequest', Error.Message 'The value <value> for the maxResults parameter must be between 5 and 1000. Change the value and try again.' - fixed text with the rejected value and the member's documented window as variables. Smithy: DescribeInstanceCreditSpecifications.MaxResults targets DescribeInstanceCreditSpecificationsMaxResults @range min 5 max 1000.
  Emulator: 400, Error.Code 'InvalidMaxResults', Error.Message 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5.'
  Why: this operation is one of the EC2 operations that answers InvalidRequest, and it also states both bounds; a client gets neither the code nor the window.
  Fix: DescribeInstanceCreditSpecifications input validation / error serializer.
  Traces: ec2-describe-instance-credit-specifications-max-results-range#task#2 (also #task#4).

Cause 4 of 4: DescribeNetworkingFlexCostAllocationPolicyAssociations, a malformed association id.
  AWS: 400, Error.Code 'InvalidAssociationID.Malformed', Error.Message 'Invalid flex-cost-allocation-policy-association id: <id>' - fixed prefix 'Invalid flex-cost-allocation-policy-association id: ' plus the offending id copied from the request.
  Emulator: 400, Error.Code 'ValidationError', Error.Message "1 validation error detected: Value '<id>' at 'fcaPolicyAssociationIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^fcapassoc-[a-f0-9]{17}$" - the framework constraint-violation body instead of EC2's malformed-id refusal.
  Why: EC2 clients key retry/skip logic on the '.Malformed' id-format codes; a ValidationError that leaks the member path and the regex is neither the documented code nor a message a client can present.
  Fix: the id-format validation for FcaPolicyAssociationIds in this operation's handler (reject with the malformed-id error before the generic constraint pass).
  Traces: ec2-describe-flex-cost-allocation-association-id-pattern#task#1 (cluster also covers ec2-fca-policy-association-id-length-bounds#task#2 and ec2-flex-cost-allocation-association-ids-count-bounds#task#3).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (service ec2, 4 mismatch clusters, 11 steps). Representative: fixture ec2-describe-egress-only-internet-gateways-max-results-range step task#4 - expected 400 / Code 'InvalidParameterValue' / Message 'Value (4) for parameter maxResults is invalid. Expecting a value greater than 5.'; actual 400 / Code 'InvalidMaxResults' / Message 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5.'. Cause 2: expected Message 'Value (201) for parameter MaxResults is invalid. Parameter must be less than or equal to 200.', actual 'Value ( 201 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 200.'. Cause 3: expected Code 'InvalidRequest' / Message 'The value 4 for the maxResults parameter must be between 5 and 1000. Change the value and try again.', actual Code 'InvalidMaxResults' with the canned floor sentence. Cause 4: expected Code 'InvalidAssociationID.Malformed' / Message 'Invalid flex-cost-allocation-policy-association id: fcapassoc-0123456789ABCDEF0', actual Code 'ValidationError' with the '1 validation error detected: ... must satisfy regular expression pattern: ^fcapassoc-[a-f0-9]{17}$' body.

## Steps to Reproduce
1. Clone this checkout and boot the emulator. 2. Replay the wire corpus (simparity-wire-aws-v1). 3. Per cause: call DescribeEgressOnlyInternetGateways with MaxResults=4; DescribeFastSnapshotRestores with MaxResults=201; DescribeInstanceCreditSpecifications with MaxResults=4; DescribeNetworkingFlexCostAllocationPolicyAssociations with FcaPolicyAssociationId.1='fcapassoc-0123456789ABCDEF0'. 4. Read $.Response.Errors.Error.Code and $.Response.Errors.Error.Message from each 400 and compare with the fixture's recorded response.
