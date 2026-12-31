Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-create-replication-group-cluster-mode-outside-enum-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-create-replication-group-cluster-mode-outside-enum-refused elasticache-create-replication-group-durability-outside-enum-refused elasticache-increase-global-node-groups-deferred-apply-rejected
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|CreateReplicationGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|CreateReplicationGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|IncreaseNodeGroupsInGlobalReplicationGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 39f33d547d8639a0a352d8b9b48acf5e135bbc51

# ElastiCache refusals diverge: emulator-authored messages and a check raised before the subnet-group lookup

> _Note: this issue was identified against the code base at commit `39f33d547d8639a0a352d8b9b48acf5e135bbc51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReplicationGroup

## Description
THIS BUNDLE CARRIES 3 CAUSES (Cause 1 of 3 ... Cause 3 of 3); every one must be closed before submitting. All three are refusal-contract defects on elasticache: the emulator answers the right HTTP status but words the message itself, and in one case raises a validation of its own invention ahead of the lookup AWS reaches first.

Cause 1 of 3 — the out-of-enum parameter-value message is mis-punctuated. Fixture elasticache-create-replication-group-cluster-mode-outside-enum-refused step task#1 (cluster also elasticache-create-replication-group-durability-outside-enum-refused#task#1, the same template for the Durability member).
  AWS: Smithy — CreateReplicationGroupMessage.ClusterMode targets enum ClusterMode with values enabled|disabled|compatible, and Durability targets enum Durability with values default|async|sync|disabled; InvalidParameterValueException is modelled (awsQueryError code InvalidParameterValue, HTTP 400). Recorded behavior: a value outside the enum is refused 400 InvalidParameterValue with the message 'Invalid parameter value for ClusterMode: partial'. The requirement is the template 'Invalid parameter value for <MemberName>: <value>' — fixed text 'Invalid parameter value for ', then the member name from the request, then a colon AND A SINGLE SPACE, then the submitted value, with NO trailing period. The member name and the value are the variable parts (taken from the request); 'partial' is this recording's value, not part of the template.
  Emulator: 400 InvalidParameterValue, but the message is 'Invalid parameter value for ClusterMode:partial.' — the space after the colon is dropped and a trailing period is added.
  Why: clients, consoles and log scrapers that match the refusal text see a message AWS never emits, and anything parsing the value after ': ' reads a different token.
  Fix: the CreateReplicationGroup handler's enum-validation refusal message (the shared 'Invalid parameter value for ...' formatter).
  Traces: elasticache-create-replication-group-cluster-mode-outside-enum-refused#task#1, elasticache-create-replication-group-durability-outside-enum-refused#task#1.

Cause 2 of 3 — CreateReplicationGroup invents a mandatory TransitEncryptionEnabled and raises it before resolving CacheSubnetGroupName, so the wrong error class is returned for a request AWS accepts past its shape checks. Fixture elasticache-create-replication-group-cluster-mode-outside-enum-refused step task#2 (cluster also task#3 of that fixture and task#2/task#3 of elasticache-create-replication-group-durability-outside-enum-refused).
  AWS: Smithy — TransitEncryptionEnabled is an OPTIONAL BooleanOptional member of CreateReplicationGroupMessage (no @required, no @default), and CacheSubnetGroupNotFoundFault is modelled (awsQueryError code CacheSubnetGroupNotFoundFault, HTTP 400). Recorded behavior: with TransitEncryptionEnabled omitted and an in-enum ClusterMode/Durability, the request clears the shape checks and is refused by the subnet-group lookup with 400 CacheSubnetGroupNotFoundFault and the message "Cache subnet group '<cache-subnet-group-name>' does not exist." — fixed text with the CacheSubnetGroupName from the request interpolated (the recording's name is a per-run generated value, not a requirement).
  Emulator: 400 with error code InvalidParameterValue and the message 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.' — a requirement AWS does not impose on this operation, raised ahead of the subnet-group resolution, so the named cache subnet group is never looked up.
  Why: a client that legally omits TransitEncryptionEnabled cannot create a replication group against the emulator at all, and error handling keyed on CacheSubnetGroupNotFoundFault never fires — the missing-subnet-group path is unreachable and untestable.
  Fix: CreateReplicationGroup request validation — drop the invented mandatory TransitEncryptionEnabled check (or default it) and resolve CacheSubnetGroupName before any transit-encryption rule.
  Traces: elasticache-create-replication-group-cluster-mode-outside-enum-refused#task#2 (cluster: task#3 and elasticache-create-replication-group-durability-outside-enum-refused#task#2, #task#3). Note: the OPEN behavioral issue 20261229T132503Z-elasticache-10-net-new-causes-createreplicationgroup-createglobalreplicationgroup-accept.md describes this same emulator behavior as its Cause 6, but it is grounded in behavioral checks and carries no wire replay key — the replay reports owned_by empty for this cluster, so this wire cause is filed here with its own fixture/step binding and the two should be reconciled.

Cause 3 of 3 — IncreaseNodeGroupsInGlobalReplicationGroup refuses ApplyImmediately=false with an emulator-authored message. Fixture elasticache-increase-global-node-groups-deferred-apply-rejected step task#1.
  AWS: Smithy — IncreaseNodeGroupsInGlobalReplicationGroup(GlobalReplicationGroupId required, NodeGroupCount required, RegionalConfigurations, ApplyImmediately required) models InvalidParameterValueException (awsQueryError code InvalidParameterValue, HTTP 400). Recorded behavior: ApplyImmediately=false is refused 400 InvalidParameterValue with the message 'Request cannot be executed in maintenance window.' — all fixed text, no variable parts.
  Emulator: 400 InvalidParameterValue with 'Invalid value false for ApplyImmediately: this emulator applies a Global datastore change at once, and the GlobalReplicationGroup shape has no member to report a pending one.' — an emulator-authored sentence that also discloses an implementation note in a customer-visible message.
  Why: a client testing the deferred-apply refusal matches on AWS's sentence and sees prose AWS never emits; the message additionally leaks emulator internals into the API surface.
  Fix: the IncreaseNodeGroupsInGlobalReplicationGroup handler's refusal message for ApplyImmediately=false.
  Traces: elasticache-increase-global-node-groups-deferred-apply-rejected#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against this checkout: 589 steps, 553 passed, 36 mismatched, score 93.9%. Three mismatch clusters, service=elasticache, all stub_path empty and owned_by empty.

Cluster 1 — operation=CreateReplicationGroup, fixture_id=elasticache-create-replication-group-cluster-mode-outside-enum-refused, step_key=task#1, affected also elasticache-create-replication-group-durability-outside-enum-refused#task#1, expected_status=400 / actual_status=400:
  $.ErrorResponse.Error.Message: value_mismatch (expected 'Invalid parameter value for ClusterMode: partial', got 'Invalid parameter value for ClusterMode:partial.')
  Fixed text: 'Invalid parameter value for ' + <member name> + ': ' + <submitted value>, no trailing period. Variable parts: the member name and the value, both from the request.

Cluster 2 — operation=CreateReplicationGroup, fixture_id=elasticache-create-replication-group-cluster-mode-outside-enum-refused, step_key=task#2, affected also task#3 and elasticache-create-replication-group-durability-outside-enum-refused#task#2/#task#3, expected_status=400 / actual_status=400:
  $.ErrorResponse.Error.Code: value_mismatch (expected 'CacheSubnetGroupNotFoundFault', got 'InvalidParameterValue')
  $.ErrorResponse.Error.Message: value_mismatch (expected "Cache subnet group '<cache-subnet-group-name>' does not exist.", recorded with the per-run generated name 'sim2real-probe-eccm-nosng-8529e7df'; got 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.')
  Fixed text: "Cache subnet group '" + <CacheSubnetGroupName from the request> + "' does not exist." The generated subnet-group name is a per-run value, not a requirement.

Cluster 3 — operation=IncreaseNodeGroupsInGlobalReplicationGroup, fixture_id=elasticache-increase-global-node-groups-deferred-apply-rejected, step_key=task#1, expected_status=400 / actual_status=400:
  $.ErrorResponse.Error.Message: value_mismatch (expected 'Request cannot be executed in maintenance window.', got 'Invalid value false for ApplyImmediately: this emulator applies a Global datastore change at once, and the GlobalReplicationGroup shape has no member to report a pending one.')
  Fixed text: the whole sentence 'Request cannot be executed in maintenance window.' — no variable parts.

## Steps to Reproduce
0. Build and boot the emulator from this checkout, then replay trace set simparity-wire-aws-v1.
1. Cause 1: replay elasticache-create-replication-group-cluster-mode-outside-enum-refused step task#1 — CreateReplicationGroup with ClusterMode set to a value outside the ClusterMode enum. EXPECT 400 InvalidParameterValue 'Invalid parameter value for ClusterMode: <value>' (space after the colon, no trailing period); OBSERVE 'Invalid parameter value for ClusterMode:<value>.'. Repeat with an out-of-enum Durability (elasticache-create-replication-group-durability-outside-enum-refused#task#1).
2. Cause 2: replay the same fixture's step task#2 — CreateReplicationGroup with an in-enum ClusterMode, TransitEncryptionEnabled OMITTED, and CacheSubnetGroupName naming a cache subnet group that does not exist. EXPECT 400 CacheSubnetGroupNotFoundFault "Cache subnet group '<name>' does not exist."; OBSERVE 400 InvalidParameterValue 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.'. Same for task#3 and for the durability fixture's task#2/task#3.
3. Cause 3: replay elasticache-increase-global-node-groups-deferred-apply-rejected step task#1 — IncreaseNodeGroupsInGlobalReplicationGroup(GlobalReplicationGroupId=<an existing datastore>, NodeGroupCount=<more shards>, ApplyImmediately=false). EXPECT 400 InvalidParameterValue 'Request cannot be executed in maintenance window.'; OBSERVE the emulator's own sentence about applying Global datastore changes at once.
4. Re-replay all three representative steps and their cluster members; all must pass.
