Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.async-durability-needs-cluster-mode-and-graviton-rejected elasticache.sync-durability-on-burstable-node-type-rejected elasticache.data-tiering-outside-ssd-node-families-rejected elasticache.create-replication-group-auth-token-with-preferred-transit-mode-rejected elasticache.cluster-mode-group-with-cluster-disabled-parameter-group-rejected elasticache.num-cache-clusters-outside-one-to-six-rejected elasticache.replicas-per-node-group-above-five-rejected elasticache.global-datastore-burstable-primary-rejected elasticache.global-datastore-from-redis-4-primary-rejected elasticache.delete-user-group-in-use-by-replication-group-rejected elasticache.replication-group-tags-follow-onto-member-cluster
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.async-durability-needs-cluster-mode-and-graviton-rejected|run#12|AssertionError|assert unsharded == (
Issue-Key: elasticache.sync-durability-on-burstable-node-type-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: elasticache.data-tiering-outside-ssd-node-families-rejected|run#11|AssertionError|assert small == (
Issue-Key: elasticache.create-replication-group-auth-token-with-preferred-transit-mode-rejected|_refused#12|AssertionError|raise AssertionError(f"the request was accepted, not refused: {answer!r}")
Issue-Key: elasticache.cluster-mode-group-with-cluster-disabled-parameter-group-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: elasticache.num-cache-clusters-outside-one-to-six-rejected|run#13|AssertionError|assert six == (
Issue-Key: elasticache.replicas-per-node-group-above-five-rejected|run#11|AssertionError|assert at_bound == (
Issue-Key: elasticache.global-datastore-burstable-primary-rejected|_refused#13|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: elasticache.global-datastore-from-redis-4-primary-rejected|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Key: elasticache.delete-user-group-in-use-by-replication-group-rejected|run#23|AssertionError|assert got == ("InvalidUserGroupState", expected), (
Issue-Key: elasticache.replication-group-tags-follow-onto-member-cluster|_until#25|AssertionError|raise AssertionError(f"gave up waiting for {what}")
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 2f9d51fd77ad9da5d9a60989d650554f85d8ba70

# elasticache: 10 net-new causes — CreateReplicationGroup/CreateGlobalReplicationGroup accept shapes AWS refuses, one spurious required-parameter refusal, a mis-worded DeleteUserGroup refusal, and group tag changes never reach member clusters

> _Note: this issue was identified against the code base at commit `2f9d51fd77ad9da5d9a60989d650554f85d8ba70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReplicationGroup

## Description
THIS BUNDLE CARRIES 10 CAUSES (Cause 1 of 10 ... Cause 10 of 10); every one must be closed before submitting.

Cause 1 of 10 — CreateReplicationGroup does not enforce that Durability requires cluster mode enabled. Failing check: elasticache.async-durability-needs-cluster-mode-and-graviton-rejected.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — CreateReplicationGroup input carries Durability (enum Durability) and ClusterMode (enum ClusterMode), and models InvalidParameterCombinationException (awsQueryError code InvalidParameterCombination, HTTP 400). Recorded behavior: a request with Durability='async' and ClusterMode='disabled' (NumCacheClusters=2) is refused 400 InvalidParameterCombination with the message 'Durability is supported only when cluster mode is enabled' — fixed text, no variable parts — and the refusal is reached BEFORE the UserGroupIds lookup, so nothing is created.
  Emulator: the same request is let through that rule and refused later by the user-group lookup: 404 UserGroupNotFound 'User group <user-group-id> not found.'
  Why: a client that relies on the durability rule being enforced sees an unrelated error class/code locally and, worse, a shape AWS rejects can be built in the emulator once a real user group exists; validation-ordering tests and error handling keyed on InvalidParameterCombination never fire.
  Fix: CreateReplicationGroup request validation (the durability rule must run before resource lookups).
  Traces: elasticache.async-durability-needs-cluster-mode-and-graviton-rejected.

Cause 2 of 10 — CreateReplicationGroup does not enforce that Durability is only offered on supported (Graviton R/M/C family) node types. Failing checks: elasticache.sync-durability-on-burstable-node-type-rejected, and the second leg of elasticache.async-durability-needs-cluster-mode-and-graviton-rejected.
  AWS: Smithy — Durability member on CreateReplicationGroupMessage; InvalidParameterValueException (awsQueryError code InvalidParameterValue, HTTP 400). Recorded behavior: Durability='sync' (or 'async') on a burstable node type (cache.t4g.micro) with cluster mode enabled is refused 400 InvalidParameterValue 'Durability is not supported for the node type selected. Please select a supported node type.' — all fixed text — and no replication group is created; the identical request with Durability omitted is accepted.
  Emulator: the create SUCCEEDS with HTTP 200, returning a ReplicationGroup with Status='creating', CacheNodeType='cache.t4g.micro' and the requested Durability echoed back, and provisions member clusters.
  Why: an unsupported node/durability combination silently provisions locally and then fails against AWS; a client testing its error path gets no refusal at all.
  Fix: CreateReplicationGroup request validation (node-type eligibility for Durability).
  Traces: elasticache.sync-durability-on-burstable-node-type-rejected, elasticache.async-durability-needs-cluster-mode-and-graviton-rejected.

Cause 3 of 10 — CreateReplicationGroup does not validate DataTieringEnabled against the node family. Failing check: elasticache.data-tiering-outside-ssd-node-families-rejected.
  AWS: Smithy — DataTieringEnabled (BooleanOptional) on CreateReplicationGroupMessage; InvalidParameterCombinationException (code InvalidParameterCombination, HTTP 400). Recorded behavior: DataTieringEnabled=true on a non-SSD node type is refused 400 InvalidParameterCombination 'Data tiering is not supported for the node type <cache-node-type>.' (fixed text with the requested CacheNodeType interpolated), and an SSD (r6gd-family) node type WITHOUT data tiering is refused 'When using the <cache-node-type> node type, you must enable data tiering.'; the matching combination then proceeds to the UserGroupIds lookup.
  Emulator: the data-tiering rules never run — the t4g+DataTieringEnabled=true request falls straight through to the user-group lookup and is answered 404 UserGroupNotFound 'User group <user-group-id> not found.'
  Why: a client gets the wrong error class for an unsupported tiering shape, and the shape is accepted outright once the referenced user group exists.
  Fix: CreateReplicationGroup request validation (data-tiering node-family rules, before resource lookups).
  Traces: elasticache.data-tiering-outside-ssd-node-families-rejected.

Cause 4 of 10 — CreateReplicationGroup accepts an AuthToken together with TransitEncryptionMode='preferred'. Failing check: elasticache.create-replication-group-auth-token-with-preferred-transit-mode-rejected.
  AWS: Smithy — AuthToken, TransitEncryptionEnabled and TransitEncryptionMode (enum TransitEncryptionMode) on CreateReplicationGroupMessage; InvalidParameterCombinationException (400). Recorded behavior: TransitEncryptionEnabled=true with TransitEncryptionMode='preferred' and an AuthToken is refused 400 InvalidParameterCombination 'Transit encryption preferred is not supported with access control enabled clusters.' (all fixed text), creating nothing; with mode 'required' a too-short token is then refused 400 InvalidParameterValue 'Invalid AuthToken provided.'
  Emulator: the 'preferred' + AuthToken request SUCCEEDS with HTTP 200 and returns a ReplicationGroup with AuthTokenEnabled=true, TransitEncryptionMode='preferred' and Status='creating'.
  Why: a client can stand up an auth-token cluster in 'preferred' transit mode locally — a combination AWS never allows — so the mis-configuration is only discovered in the real account.
  Fix: CreateReplicationGroup request validation (AuthToken vs TransitEncryptionMode combination).
  Traces: elasticache.create-replication-group-auth-token-with-preferred-transit-mode-rejected.

Cause 5 of 10 — CreateReplicationGroup with ClusterMode='enabled' does not check the named cache parameter group's cluster-enabled value or its family. Failing check: elasticache.cluster-mode-group-with-cluster-disabled-parameter-group-rejected.
  AWS: Smithy — CacheParameterGroupName and ClusterMode on CreateReplicationGroupMessage; InvalidParameterCombinationException (400). Recorded behavior: a cluster-mode-enabled create naming a parameter group whose user-set cluster-enabled is 'no' is refused 400 InvalidParameterCombination "The cluster-enabled parameter must also be set to 'yes'." (all fixed text) and leaves no replication group; naming a group of an older engine family is refused 400 InvalidParameterCombination 'Expected a parameter group of family <requested-engine-family> but found one of family <named-group-family>' (fixed text with the two family names from the request and from the named group); after the parameter group is modified to cluster-enabled='yes' the identical request is accepted and the member cluster reports that parameter group.
  Emulator: the create SUCCEEDS with HTTP 200 (ReplicationGroup Status='creating', ClusterEnabled=true, ClusterMode='enabled') despite the named group holding cluster-enabled='no'.
  Why: the parameter group a client ships is never cross-checked against the requested cluster mode or engine family, so a cluster that could never start on AWS starts locally.
  Fix: CreateReplicationGroup request validation (resolve CacheParameterGroupName and compare its cluster-enabled value and CacheParameterGroupFamily against the requested ClusterMode/Engine/EngineVersion).
  Traces: elasticache.cluster-mode-group-with-cluster-disabled-parameter-group-rejected.

Cause 6 of 10 — CreateReplicationGroup demands an explicit TransitEncryptionEnabled and refuses before the cache-subnet-group lookup, so requests AWS accepts past its shape checks are refused with the wrong code and message. Failing checks: elasticache.num-cache-clusters-outside-one-to-six-rejected, elasticache.replicas-per-node-group-above-five-rejected.
  AWS: Smithy — TransitEncryptionEnabled is an optional BooleanOptional member (no @required, no @default) and CacheSubnetGroupNotFoundFault is modelled (awsQueryError CacheSubnetGroupNotFoundFault, HTTP 400). Recorded behavior: for Engine='valkey', CacheNodeType='cache.t4g.micro' and NO TransitEncryptionEnabled, a request at the shape bounds (NumCacheClusters=6 or 1; ClusterMode='enabled' with ReplicasPerNodeGroup=5) clears the count checks and is refused by the subnet lookup with 400 CacheSubnetGroupNotFoundFault "Cache subnet group '<cache-subnet-group-name>' does not exist." — fixed text with the requested CacheSubnetGroupName interpolated. (Out-of-bound counts are refused earlier with 400 InvalidParameterValue 'The number of replicas per node group must be within 0 and 5.', which the emulator does get right.)
  Emulator: the in-bounds requests are refused 400 InvalidParameterValue 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.' — a requirement AWS does not impose here, raised ahead of the subnet-group resolution.
  Why: a client that omits TransitEncryptionEnabled (legal on AWS) cannot create a replication group at all against the emulator, and error handling that keys on CacheSubnetGroupNotFoundFault sees InvalidParameterValue instead; the validation order is also wrong, hiding missing-subnet-group handling.
  Fix: CreateReplicationGroup request validation (drop the invented mandatory TransitEncryptionEnabled check / default it, and resolve CacheSubnetGroupName before any transit-encryption rule).
  Traces: elasticache.num-cache-clusters-outside-one-to-six-rejected, elasticache.replicas-per-node-group-above-five-rejected.

Cause 7 of 10 — CreateGlobalReplicationGroup accepts a primary running on a burstable node type. Failing check: elasticache.global-datastore-burstable-primary-rejected.
  AWS: Smithy — CreateGlobalReplicationGroup(GlobalReplicationGroupIdSuffix, PrimaryReplicationGroupId) models InvalidParameterValueException (code InvalidParameterValue, HTTP 400). Recorded behavior: founding a global datastore on a primary whose CacheNodeType is burstable (cache.t4g.*) is refused 400 InvalidParameterValue 'Global replication group is not supported for the node type.' (all fixed text); no datastore is listed afterwards and the primary reports no GlobalReplicationGroupInfo. After the primary is scaled to a supported large node the identical call succeeds.
  Emulator: the call SUCCEEDS with HTTP 200 and returns a GlobalReplicationGroup with Status='creating' and CacheNodeType='cache.t4g.micro', i.e. a datastore AWS would never found.
  Why: a client's node-type eligibility checks and the error path for an ineligible primary are untestable, and the emulator's global datastore diverges from the account's real one.
  Fix: CreateGlobalReplicationGroup handler validation (primary node-type eligibility).
  Traces: elasticache.global-datastore-burstable-primary-rejected.

Cause 8 of 10 — CreateGlobalReplicationGroup accepts a primary below the minimum engine version. Failing check: elasticache.global-datastore-from-redis-4-primary-rejected.
  AWS: Smithy — same operation, InvalidParameterValueException (400). Recorded behavior (and https://docs.aws.amazon.com/AmazonElastiCache/latest/dg/Redis-Global-Datastores-Console.html): a Redis OSS 4.0.10 primary is refused 400 InvalidParameterValue 'Global Replication Group requires minimum <minimum-version> version. Please upgrade to <minimum-version> or higher before retrying.' — fixed text with the service's documented floor version (5.0.6 in the recording) interpolated — and no datastore is created; once the group is upgraded to the floor version the identical call succeeds.
  Emulator: the call SUCCEEDS with HTTP 200 and returns a GlobalReplicationGroup whose EngineVersion is the below-floor version.
  Why: engine-version eligibility for Global Datastore is not enforced, so a configuration AWS refuses works locally.
  Fix: CreateGlobalReplicationGroup handler validation (minimum engine version of the primary).
  Traces: elasticache.global-datastore-from-redis-4-primary-rejected.

Cause 9 of 10 — DeleteUserGroup's in-use refusal message is emulator-authored. Failing check: elasticache.delete-user-group-in-use-by-replication-group-rejected.
  AWS: Smithy — DeleteUserGroup models InvalidUserGroupStateFault (awsQueryError code InvalidUserGroupState, HTTP 400). Recorded behavior: deleting an active user group that an available replication group uses is refused 400 InvalidUserGroupState with 'User group <user-group-id> can't be deleted because it is still associated with at least 1 replication group or serverless cache.' — the only variable part is the UserGroupId from the request; the count phrase is the fixed text 'at least 1 replication group or serverless cache' and no replication-group id appears.
  Emulator: correct code and status, wrong message: 'User group <user-group-id> is associated with <replication-group-id>; it must be disassociated before it can be deleted.' — it invents wording and leaks the associated replication group id into the message.
  Why: clients and tests that match on the refusal text (log scraping, user-facing surfacing) see a message AWS never emits.
  Fix: the DeleteUserGroup handler's refusal message for InvalidUserGroupState.
  Traces: elasticache.delete-user-group-in-use-by-replication-group-rejected.

Cause 10 of 10 — Tag changes made on a replication group ARN never propagate to its member cache clusters. Failing check: elasticache.replication-group-tags-follow-onto-member-cluster.
  AWS: Smithy — AddTagsToResource(ResourceName, Tags) / RemoveTagsFromResource and ListTagsForResource accept both replicationgroup and cluster ARNs. Recorded behavior: tags given at CreateReplicationGroup appear on the group AND on each member cluster ARN, and a tag ADDED to the group ARN afterwards appears on the member cluster too (earlier tags kept), while a tag REMOVED from the group ARN leaves the member cluster (the others kept).
  Emulator: the create-time tags do reach the member cluster, but after AddTagsToResource on the group ARN, ListTagsForResource on the member cluster ARN never shows the added key within the check's bounded wait (300 s) — the propagation of post-create tag add/remove is missing.
  Why: cost-allocation and resource-group tooling that tags a replication group and then queries the member clusters (or resourcegroupstaggingapi) sees clusters missing tags that AWS would carry.
  Fix: ElastiCache tag state/propagation for replication groups (AddTagsToResource and RemoveTagsFromResource on a replicationgroup ARN must fan out to MemberClusters, as the create path already does).
  Traces: elasticache.replication-group-tags-follow-onto-member-cluster.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 213/247 passed (86.2%); 26 mismatched, 8 errored, 0 skipped, 0 unloadable. Service elasticache: 191/213 (90%), 22 failed — the 11 checks below are the ones the report marked neither 'ALREADY FILED' nor 'OWNED by'.

Under the report heading `### elasticache`:
  [mismatch] async-durability-needs-cluster-mode-and-graviton-rejected
    AssertionError: async durability with cluster mode disabled was answered with ('UserGroupNotFound', 'User group sim2real-dur-noug-<id> not found.')
    Expected: ('InvalidParameterCombination', 'Durability is supported only when cluster mode is enabled')
  [mismatch] sync-durability-on-burstable-node-type-rejected
    AssertionError: expected a refusal, but the call succeeded: {'ReplicationGroup': {... 'Status': 'creating', 'CacheNodeType': 'cache.t4g.micro', 'ClusterMode': 'enabled', 'Engine': 'valkey', 'Durability': 'sync' ...}, HTTPStatusCode 200}
    Expected: ('InvalidParameterValue', 'Durability is not supported for the node type selected. Please select a supported node type.')
  [mismatch] data-tiering-outside-ssd-node-families-rejected
    AssertionError: data tiering on a t4g node was answered with ('UserGroupNotFound', 'User group sim2real-dtier-noug-<id> not found.')
    Expected: ('InvalidParameterCombination', 'Data tiering is not supported for the node type cache.t4g.micro.')
  [mismatch] create-replication-group-auth-token-with-preferred-transit-mode-rejected
    AssertionError: the request was accepted, not refused: {'ReplicationGroup': {... 'AuthTokenEnabled': True, 'TransitEncryptionMode': 'preferred', 'Status': 'creating' ...}}
    Expected: ('InvalidParameterCombination', 'Transit encryption preferred is not supported with access control enabled clusters.')
  [mismatch] cluster-mode-group-with-cluster-disabled-parameter-group-rejected
    AssertionError: expected a refusal, but the call succeeded: {'ReplicationGroup': {... 'ClusterEnabled': True, 'ClusterMode': 'enabled', 'Status': 'creating' ...}, HTTPStatusCode 200}
    Expected: ('InvalidParameterCombination', "The cluster-enabled parameter must also be set to 'yes'.") and, for an older-family group, ('InvalidParameterCombination', 'Expected a parameter group of family valkey8 but found one of family valkey7')
  [mismatch] num-cache-clusters-outside-one-to-six-rejected
    AssertionError: six cache clusters did not clear the count check to the subnet lookup: ('InvalidParameterValue', 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.')
    Expected: ('CacheSubnetGroupNotFoundFault', "Cache subnet group '<name>' does not exist.")
  [mismatch] replicas-per-node-group-above-five-rejected
    AssertionError: five replicas per shard did not pass the bound to the subnet lookup: ('InvalidParameterValue', 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.')
    Expected: ('CacheSubnetGroupNotFoundFault', "Cache subnet group '<name>' does not exist.")
  [mismatch] global-datastore-burstable-primary-rejected
    AssertionError: the request was expected to be refused but was accepted: {'GlobalReplicationGroup': {'Status': 'creating', 'CacheNodeType': 'cache.t4g.micro', 'Engine': 'redis', 'EngineVersion': '7.1.0', ...}, HTTPStatusCode 200}
    Expected: ('InvalidParameterValue', 'Global replication group is not supported for the node type.')
  [mismatch] global-datastore-from-redis-4-primary-rejected
    AssertionError: the call was expected to be refused but answered {'GlobalReplicationGroup': {'Status': 'creating', 'CacheNodeType': 'cache.m5.large', 'Engine': 'redis', 'EngineVersion': '4.0.10', ...}}
    Expected: ('InvalidParameterValue', 'Global Replication Group requires minimum 5.0.6 version. Please upgrade to 5.0.6 or higher before retrying.')
  [mismatch] delete-user-group-in-use-by-replication-group-rejected
    AssertionError: DeleteUserGroup on a user group in use answered ('InvalidUserGroupState', 'User group <ug-id> is associated with <rg-id>; it must be disassociated before it can be deleted.')
    Expected: ('InvalidUserGroupState', "User group <ug-id> can't be deleted because it is still associated with at least 1 replication group or serverless cache.")
  [mismatch] replication-group-tags-follow-onto-member-cluster
    AssertionError: gave up waiting for a tag added to the group to reach the member cluster (300 s bounded wait; create-time tags did arrive)

Generated ids/names, the account id, IP addresses, request ids and timestamps in the quoted responses are per-run values and are not requirements; the status codes, error codes and the fixed text of the messages above are.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
1. Cause 1: create a cache subnet group, then CreateReplicationGroup(Engine='valkey', EngineVersion='9.0', Durability='async', ClusterMode='disabled', NumCacheClusters=2, CacheNodeType='cache.m7g.large', TransitEncryptionEnabled=true, UserGroupIds=['<a user group that does not exist>']). EXPECT 400 InvalidParameterCombination 'Durability is supported only when cluster mode is enabled'; OBSERVE 404 UserGroupNotFound.
2. Cause 2: CreateReplicationGroup(Engine='valkey', EngineVersion='9.0', Durability='sync', CacheNodeType='cache.t4g.micro', ClusterMode='enabled', NumNodeGroups=1, ReplicasPerNodeGroup=1, MultiAZEnabled=true, TransitEncryptionEnabled=true). EXPECT 400 InvalidParameterValue 'Durability is not supported for the node type selected. Please select a supported node type.'; OBSERVE 200 with a provisioning group. The same request without Durability must still be accepted.
3. Cause 3: CreateReplicationGroup(Engine='valkey', CacheNodeType='cache.t4g.micro', NumCacheClusters=1, DataTieringEnabled=true, UserGroupIds=['<absent>']). EXPECT 400 InvalidParameterCombination 'Data tiering is not supported for the node type cache.t4g.micro.'; then the same with CacheNodeType='cache.r6gd.xlarge', DataTieringEnabled=false EXPECT 'When using the cache.r6gd.xlarge node type, you must enable data tiering.'; OBSERVE both fall through to UserGroupNotFound.
4. Cause 4: CreateReplicationGroup(TransitEncryptionEnabled=true, TransitEncryptionMode='preferred', AuthToken='<16+ char token>'). EXPECT 400 InvalidParameterCombination 'Transit encryption preferred is not supported with access control enabled clusters.'; OBSERVE 200.
5. Cause 5: CreateCacheParameterGroup(family 'valkey8'), ModifyCacheParameterGroup cluster-enabled='no', then CreateReplicationGroup(Engine='valkey', EngineVersion='8.0', ClusterMode='enabled', NumNodeGroups=1, CacheParameterGroupName=<that group>). EXPECT 400 InvalidParameterCombination "The cluster-enabled parameter must also be set to 'yes'." and no group created; repeat naming a 'valkey7' group and EXPECT 'Expected a parameter group of family valkey8 but found one of family valkey7'; OBSERVE 200 in both cases.
6. Cause 6: CreateReplicationGroup(Engine='valkey', CacheNodeType='cache.t4g.micro', NumCacheClusters=6, CacheSubnetGroupName='<a subnet group that does not exist>') with TransitEncryptionEnabled OMITTED. EXPECT 400 CacheSubnetGroupNotFoundFault "Cache subnet group '<name>' does not exist."; OBSERVE 400 InvalidParameterValue 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.' Same with ClusterMode='enabled', NumNodeGroups=1, ReplicasPerNodeGroup=5.
7. Cause 7: create a replication group on cache.t4g.micro, wait for 'available', then CreateGlobalReplicationGroup(GlobalReplicationGroupIdSuffix=<suffix>, PrimaryReplicationGroupId=<it>). EXPECT 400 InvalidParameterValue 'Global replication group is not supported for the node type.' with no datastore listed; OBSERVE 200. After ModifyReplicationGroup to a supported large node the call must succeed.
8. Cause 8: create a replication group with Engine='redis', EngineVersion='4.0.10' on cache.m5.large, then CreateGlobalReplicationGroup over it. EXPECT 400 InvalidParameterValue 'Global Replication Group requires minimum 5.0.6 version. Please upgrade to 5.0.6 or higher before retrying.'; OBSERVE 200.
9. Cause 9: CreateUser(UserName='default')/CreateUserGroup, CreateReplicationGroup(UserGroupIds=[<that group>]) and wait for 'available', then DeleteUserGroup(UserGroupId=<that group>). EXPECT 400 InvalidUserGroupState "User group <id> can't be deleted because it is still associated with at least 1 replication group or serverless cache."; OBSERVE the emulator's own wording naming the replication group.
10. Cause 10: create a replication group with tags, wait for 'available', AddTagsToResource(ResourceName=<group ARN>, Tags=[{costcenter,...}]) and then ListTagsForResource(ResourceName=<member cluster ARN>). EXPECT the added key on the member cluster (earlier tags kept) and, after RemoveTagsFromResource on the group ARN, the removed key gone from the member cluster; OBSERVE the member cluster never shows the added key.
11. Re-replay the 11 checks in trace_ids to confirm.
