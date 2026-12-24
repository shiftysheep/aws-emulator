Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-modify-user-id-and-access-string-pattern-edge
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-modify-user-id-and-access-string-pattern-edge elasticache-modify-user-group-engine-pattern-edge elasticache-create-serverless-cache-integration-type-outside-enum-rejected elasticache-test-failover-letter-in-node-group-id-looked-up
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeUsers|2xx->2xx|$.DescribeUsersResponse.DescribeUsersResult.Users.member.AccessString
Issue-Key: elasticache|ModifyUserGroup|2xx->2xx|$.ModifyUserGroupResponse.ModifyUserGroupResult.Status
Issue-Related: 20261217T083454Z-elasticache-input-validation-emits-validationerror-instead-of-the.md
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# elasticache: user, user-group and failover handler semantics diverge from AWS

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeUsers

## Description
This bundle carries 4 causes that share ONE root fault: the ElastiCache operation handlers re-implement AWS's post-validation semantics from first principles rather than reproducing them — a mutation is applied with the wrong semantics, a lifecycle status is reported from the wrong phase, and two handler-raised faults carry a non-AWS error class or message. All four are decided inside the handler, after request validation, and all four are separate from the shared ValidationError pre-validation defect filed under the 'input validation emits ValidationError' issue.

Cause 1 of 4: ModifyUser treats AccessString as an append instead of a replacement, so DescribeUsers reads back the wrong ACL.
  AWS: `AccessString` REPLACES the user's access string outright; only `AppendAccessString` adds to it (Smithy: ModifyUser input carries both AccessString and AppendAccessString, each targeting AccessString, and the output User.AccessString reports the effective string). After a ModifyUser that sets AccessString, DescribeUsers must report exactly the string that was set.
  Emulator: $.DescribeUsersResponse.DescribeUsersResult.Users.member.AccessString still reports the previous access string with the new terms merged in, rather than the replacement value.
  Why: a client that locks a user down by setting a restrictive AccessString believes the restriction took effect while the emulator has left the previous, broader permissions in place and merged the new terms on top — the user's effective ACL is wider than the client asked for.
  Fix: ModifyUser's handler and user state — AccessString must overwrite the stored access string; AppendAccessString is the only appending path.
  Traces: elasticache-modify-user-id-and-access-string-pattern-edge#task#8.

Cause 2 of 4: ModifyUserGroup reports Status 'modifying' where AWS reports 'active'.
  AWS: the ModifyUserGroup response's Status reflects the user group's state after the synchronous part of the change; for this change AWS returns `active` (Smithy: ModifyUserGroup output member Status is a String; UserGroup also carries PendingChanges for work that is still outstanding, which is where in-flight work is reported — not in Status).
  Emulator: returns `modifying`.
  Why: a client that polls ModifyUserGroup/DescribeUserGroups until Status leaves 'modifying' waits for a transition that the emulator may never make, and a client that gates follow-up calls on Status == 'active' is blocked.
  Fix: ModifyUserGroup's handler / user-group state machine — settle the group and report its post-change status, using PendingChanges for outstanding work.
  Traces: elasticache-modify-user-group-engine-pattern-edge#task#7.

Cause 3 of 4: CreateServerlessCache's DynamoDB-integration rejection carries the emulator's own message instead of AWS's.
  AWS: HTTP 400 with Code InvalidParameterValue (Smithy: CreateServerlessCache errors include InvalidParameterValueException -> awsQueryError code `InvalidParameterValue`, httpResponseCode 400). The message is entirely fixed text, with no variable parts: `The Valkey engine is required when DynamoDB integration is enabled.`
  Emulator: same status and code, but the message is `Integration dynamodb requires valkey 9 or above, not redis 7.` — different wording, and it interpolates the requested integration type, a minimum version and the requested engine/version, none of which appear in AWS's message.
  Why: the error message is part of the contract; a client or test that matches on AWS's wording does not match, and the emulator's message asserts a minimum Valkey major version that AWS's rule does not state.
  Fix: CreateServerlessCache's handler — emit AWS's fixed message text for the engine/integration rule.
  Traces: elasticache-create-serverless-cache-integration-type-outside-enum-rejected#task#3.

Cause 4 of 4: TestFailover against a node group with no replica raises the wrong fault class and message.
  AWS: HTTP 400 with Code `InvalidParameterCombination` (Smithy: TestFailover errors include InvalidParameterCombinationException -> awsQueryError code `InvalidParameterCombination`, httpResponseCode 400 — AWS classes 'this shard has nothing to fail over to' as a bad combination of ReplicationGroupId and NodeGroupId). Message template, fixed text exactly: `Node group <nodeGroupId> needs a replica in order to test failover` — `<nodeGroupId>` is the node group from the request.
  Emulator: HTTP 400 with Code `TestFailoverNotAvailableFault` and message `Replication group <replicationGroupId> has automatic failover disabled, so there is no automatic failover to test.` — a different modeled fault (TestFailoverNotAvailableFault is in the operation's error set but is not what AWS raises here) and a message keyed on the replication group's automatic-failover setting rather than on the node group's replica count.
  Why: a client that distinguishes 'add a replica to this shard' (InvalidParameterCombination) from 'failover testing unavailable' (TestFailoverNotAvailableFault) takes the wrong remediation; the message also names the wrong resource and the wrong reason.
  Fix: TestFailover's handler — decide on the node group's replica count and raise InvalidParameterCombinationException with AWS's message.
  Traces: elasticache-test-failover-letter-in-node-group-id-looked-up#task#7.

## Evidence
Four mismatch clusters from simparity-wire-aws-v1:

Cause 1 — elasticache-modify-user-id-and-access-string-pattern-edge#task#8 (DescribeUsers), status 200->200: $.DescribeUsersResponse.DescribeUsersResult.Users.member.AccessString: value_mismatch (expected 'off -@all', got 'on ~probe:* -@all +get +set'). The emulator's value is the pre-existing access string with the requested terms merged in; AWS reports the replacement value.
Cause 2 — elasticache-modify-user-group-engine-pattern-edge#task#7 (ModifyUserGroup), status 200->200: $.ModifyUserGroupResponse.ModifyUserGroupResult.Status: value_mismatch (expected 'active', got 'modifying').
Cause 3 — elasticache-create-serverless-cache-integration-type-outside-enum-rejected#task#3 (CreateServerlessCache), status 400->400: $.ErrorResponse.Error.Message: value_mismatch (expected 'The Valkey engine is required when DynamoDB integration is enabled.', got 'Integration dynamodb requires valkey 9 or above, not redis 7.'). Error.Code matched.
Cause 4 — elasticache-test-failover-letter-in-node-group-id-looked-up#task#7 (TestFailover), status 400->400: $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidParameterCombination', got 'TestFailoverNotAvailableFault'); $.ErrorResponse.Error.Message: value_mismatch (expected 'Node group 0001 needs a replica in order to test failover', got 'Replication group sim2real-probe-ectr-859a1cd3 has automatic failover disabled, so there is no automatic failover to test.').

The access strings, the node group id '0001' and the group id 'sim2real-probe-ectr-859a1cd3' are this run's values filling the templates, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: fixture elasticache-modify-user-id-and-access-string-pattern-edge, step task#8 — call ModifyUser with AccessString set to a restrictive string on a user that already has a broader one, then DescribeUsers; the reported AccessString is the old string with the new terms merged instead of the replacement.
3. Cause 2: elasticache-modify-user-group-engine-pattern-edge#task#7 — call ModifyUserGroup and read ModifyUserGroupResult.Status; it is 'modifying' where AWS returns 'active'.
4. Cause 3: elasticache-create-serverless-cache-integration-type-outside-enum-rejected#task#3 — call CreateServerlessCache with a DynamoDB integration on a non-Valkey engine and compare Error.Message to AWS's fixed text.
5. Cause 4: elasticache-test-failover-letter-in-node-group-id-looked-up#task#7 — call TestFailover on a node group that has no replica; expect Error.Code 'InvalidParameterCombination' and the 'needs a replica in order to test failover' message.
