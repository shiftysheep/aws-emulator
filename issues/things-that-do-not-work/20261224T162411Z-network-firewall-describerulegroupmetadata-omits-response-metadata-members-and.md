Issue-Source: trace-sweep-divergence
Issue-Trace: network-firewall-firewall-policy-managed-stateful-reference
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: network-firewall-firewall-policy-managed-stateful-reference network-firewall-managed-stateful-rule-group-listing-and-metadata network-firewall-rule-group-stateful-lifecycle
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Key: network-firewall|DescribeRuleGroupMetadata|2xx->2xx|$.ConsumedCapacity
Issue-Key: network-firewall|DescribeRuleGroupMetadata|2xx->2xx|$.Description
Issue-Key: network-firewall|DescribeRuleGroupMetadata|4xx->4xx|$.Message
Issue-Key: network-firewall|DescribeRuleGroupMetadata|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: d93396c59eca0f77e67976c4e965c0696da150b1

# network-firewall: DescribeRuleGroupMetadata omits response metadata members and misclassifies a malformed ARN

> _Note: this issue was identified against the code base at commit `d93396c59eca0f77e67976c4e965c0696da150b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRuleGroupMetadata

## Description
DescribeRuleGroupMetadata diverges from AWS in three independent ways: its success response drops metadata members the recorded API always serializes, and its ARN handling reports a syntactically invalid ARN as a missing resource instead of a bad request. 3 causes.

Cause 1 of 3: DescribeRuleGroupMetadata on a MANAGED (AWS Marketplace / AWS managed) stateful rule group returns 200 but omits both ConsumedCapacity and Description.
AWS: Smithy (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112) models DescribeRuleGroupMetadataResponse.Description as Description, @length min 0 max 512, pattern ^.*$ — AWS populates it for managed rule groups, whose description is part of the published listing metadata. ConsumedCapacity is NOT present in the on-disk model's DescribeRuleGroupMetadataResponse (members: RuleGroupArn, RuleGroupName, Description, Type, Capacity, StatefulRuleOptions, LastModifiedTime, VendorName, ProductId, ListingName), so for that member this is recorded behavior only: the recording shows AWS returning a top-level ConsumedCapacity member (an integer count of capacity units the rule group's rules currently consume) on every 200 DescribeRuleGroupMetadata response, alongside Capacity. Whether a member is serialized is a property of the operation, not of one recorded rule group.
Emulator: answers 200, but the body has neither key — the replay reports `$.ConsumedCapacity: missing (expected '<shaped-not-asserted>', got None)` and `$.Description: missing (expected '<shaped-not-asserted>', got None)`.
Why: a client reading rule-group metadata deserializes both members as null. Capacity planning against a firewall policy (how much of a rule group's fixed capacity its rules actually consume) silently sees nothing, and a console or inventory view of a managed rule group shows no description, so a caller cannot tell managed listings apart. Nothing in the response signals the members were dropped rather than genuinely absent.
Fix: the DescribeRuleGroupMetadata handler/serializer for the networkfirewall service — the managed-rule-group metadata path must project the stored description onto Description and emit the consumed-capacity count, rather than returning only the identity members.
Traces: network-firewall-firewall-policy-managed-stateful-reference#task#2 (representative); same cluster also network-firewall-managed-stateful-rule-group-listing-and-metadata#task#5, #task#6, #task#7, #task#8.

Cause 2 of 3: a DescribeRuleGroupMetadata call carrying a syntactically malformed RuleGroupArn is answered as a not-found resource instead of an invalid request.
AWS: both errors are modeled on this operation (InvalidRequestException, client, HTTP 400; ResourceNotFoundException, client, HTTP 400). RuleGroupArn is constrained @length min 1 max 256 and pattern ^arn:aws. AWS validates the ARN's syntax BEFORE any lookup: a value that is not a well-formed Network Firewall rule-group ARN is rejected with InvalidRequestException and the fixed message text 'Resource ARN has an invalid format.' (the recorded wire __type is 'com.amazonaws.networkfirewall.customerapi.v20201112#InvalidRequestException'; the message for this error class is entirely fixed text with no variable parts). ResourceNotFoundException is reserved for a well-formed identifier that names nothing.
Emulator: answers HTTP 400 but with __type 'ResourceNotFoundException' and Message 'No object with the provided name or resource identifier was found' — the wrong error code and the wrong message for the error class.
Why: the two errors mean opposite things to a caller. InvalidRequestException says the request must be corrected; ResourceNotFoundException says the ARN was fine but the rule group does not exist, which drives clients into create-if-missing or wait-for-eventual-consistency retry loops on a request that can never succeed. Code that branches on the error code (or on the __type's service namespace) takes the wrong branch, and the message gives no hint the ARN was malformed.
Fix: input validation for DescribeRuleGroupMetadata — validate RuleGroupArn against the ARN format (and the modeled length/pattern) and raise InvalidRequestException with AWS's fixed text before the state lookup that produces ResourceNotFoundException.
Traces: network-firewall-managed-stateful-rule-group-listing-and-metadata#task#9.

Cause 3 of 3: DescribeRuleGroupMetadata on a customer-created STATEFUL rule group returns 200 without ConsumedCapacity, so the omission is not specific to managed rule groups.
AWS: recorded behavior only for this member (it is absent from the on-disk DescribeRuleGroupMetadataResponse shape, see Cause 1). The recording shows AWS returning a top-level ConsumedCapacity whose value is the number of capacity units the rule group's current rules consume — in the recorded lifecycle that value is the consumed count for the rules the preceding CreateRuleGroup/UpdateRuleGroup step installed; the integer in any one recording is state, not a requirement, but its presence and meaning are.
Emulator: answers 200 with the key absent — `$.ConsumedCapacity: missing (expected 1, got None)`.
Why: a caller that sized a firewall policy by comparing consumed against fixed Capacity cannot do so at all; the value reads as null/zero, so a rule group near its capacity limit looks empty and an update that would exceed capacity is not anticipated.
Fix: the DescribeRuleGroupMetadata handler and the rule-group state it reads in the networkfirewall service — consumed capacity must be derived from the stored rule set for customer-created rule groups as well, not only on the describe-rule-group path.
Traces: network-firewall-rule-group-stateful-lifecycle#task#3.

No open issue covers this operation: the open network-firewall issues concern the last-subnet DisassociateSubnets scenario, DescribeFirewall's FirewallArn refusal, data-plane rule enforcement and CloudFormation provisioning of ::RuleGroup/::FirewallPolicy, none of which touch DescribeRuleGroupMetadata's response shape or its ARN validation.

## Evidence
Replay of trace set simparity-wire-aws-v1 (170 steps, 160 passed, 10 mismatched, score 94.1%); all three clusters are service=network-firewall, operation=DescribeRuleGroupMetadata, verdict=mismatch, stub_path empty, owned_by empty.

Cause 1 — fixture network-firewall-firewall-policy-managed-stateful-reference, step task#2 (cluster of 5; also network-firewall-managed-stateful-rule-group-listing-and-metadata#task#5..#task#8):
  expected_status 200, actual_status 200
  $.ConsumedCapacity: missing (expected '<shaped-not-asserted>', got None)
  $.Description: missing (expected '<shaped-not-asserted>', got None)
  divergence_key service=network-firewall|DescribeRuleGroupMetadata|status=200->200|keys=$.ConsumedCapacity,$.Description

Cause 2 — fixture network-firewall-managed-stateful-rule-group-listing-and-metadata, step task#9:
  expected_status 400, actual_status 400
  $.__type: expected 'com.amazonaws.networkfirewall.customerapi.v20201112#InvalidRequestException', got 'ResourceNotFoundException'
  $.Message: expected 'Resource ARN has an invalid format.', got 'No object with the provided name or resource identifier was found'
  divergence_key service=network-firewall|DescribeRuleGroupMetadata|status=400->400|keys=$.Message,$.__type

Cause 3 — fixture network-firewall-rule-group-stateful-lifecycle, step task#3:
  expected_status 200, actual_status 200
  $.ConsumedCapacity: missing (expected 1, got None)
  divergence_key service=network-firewall|DescribeRuleGroupMetadata|status=200->200|keys=$.ConsumedCapacity

Model evidence: smithy_query operation=DescribeRuleGroupMetadata on services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json — output members RuleGroupArn (required), RuleGroupName (required), Description (@length 0..512, pattern ^.*$), Type, Capacity, StatefulRuleOptions, LastModifiedTime, VendorName, ProductId, ListingName; errors InternalServerError(500), InvalidRequestException(400), ResourceNotFoundException(400), ThrottlingException(400); input RuleGroupArn @length 1..256 pattern ^arn:aws. ConsumedCapacity is not in the on-disk shape — grounded in the recording only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus), or exercise the three steps directly against the networkfirewall endpoint:
2. Cause 1: create/reference a MANAGED stateful rule group, then call DescribeRuleGroupMetadata for it (fixture network-firewall-firewall-policy-managed-stateful-reference, step task#2). Observe 200 whose body has no ConsumedCapacity and no Description.
3. Cause 2: call DescribeRuleGroupMetadata with a RuleGroupArn that is not a well-formed Network Firewall rule-group ARN (fixture network-firewall-managed-stateful-rule-group-listing-and-metadata, step task#9). Observe 400 with __type ResourceNotFoundException and message 'No object with the provided name or resource identifier was found' instead of InvalidRequestException / 'Resource ARN has an invalid format.'
4. Cause 3: CreateRuleGroup for a customer-managed STATEFUL rule group with at least one rule, then call DescribeRuleGroupMetadata on it (fixture network-firewall-rule-group-stateful-lifecycle, step task#3). Observe 200 with no ConsumedCapacity member.
5. Re-replay all three fixtures/steps after the fix; each must match the recorded body.
