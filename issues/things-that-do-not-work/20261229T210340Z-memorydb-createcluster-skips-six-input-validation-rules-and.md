Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: memorydb.create-cluster-ip-discovery-incompatible-with-network-type-rejected memorydb.create-cluster-malformed-sns-topic-arn-rejected memorydb.maintenance-and-snapshot-window-format-and-overlap-rejected memorydb.parameter-group-of-another-engine-rejected memorydb.snapshot-retention-limit-above-thirty-five-days-rejected memorydb.subnet-group-network-types-track-subnet-ipv6-association
Issue-Shape-Id: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Key: memorydb.create-cluster-ip-discovery-incompatible-with-network-type-rejected|_refusal#9|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: memorydb.create-cluster-malformed-sns-topic-arn-rejected|run#32|AssertionError|assert got == ("InvalidParameterValueException", _BAD_TOPIC), (
Issue-Key: memorydb.maintenance-and-snapshot-window-format-and-overlap-rejected|run#15|AssertionError|assert bad_weekly == (
Issue-Key: memorydb.parameter-group-of-another-engine-rejected|run#12|AssertionError|assert valkey_on_redis == (
Issue-Key: memorydb.snapshot-retention-limit-above-thirty-five-days-rejected|run#13|AssertionError|assert refused == (
Issue-Key: memorydb.subnet-group-network-types-track-subnet-ipv6-association|run#24|AssertionError|assert before == ("InvalidVPCNetworkStateFault", _NO_IPV6), (
Issue-Finder-Service: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Trace-Services: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# memorydb CreateCluster skips six input-validation rules and accepts (or mis-refuses) requests AWS rejects

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
MemoryDB's CreateCluster handler performs almost no request validation: it resolves the ACL (and, for one case, nothing at all) and never applies the parameter rules AWS enforces before the ACL lookup. Each cause below is a separate missing rule, proven by its own failing check. In five of the six the emulator answers the request with the ACL refusal that the check only expects for a *valid* request (the checks deliberately name an absent ACL so a valid request stops harmlessly at ACLNotFoundFault); in the sixth the emulator creates the cluster outright. Six causes, all in the CreateCluster handler of service-com-amazonaws-memorydb-amazonmemorydb.

Cause 1 of 6: IpDiscovery is not checked against NetworkType.
AWS: Smithy: CreateCluster.NetworkType -> NetworkType enum, CreateCluster.IpDiscovery -> IpDiscovery enum; modeled error InvalidParameterValueException (client, HTTP 400). Recorded behavior: NetworkType=ipv4 with IpDiscovery=ipv6 is refused 400 InvalidParameterValueException with the message "ipv4 network type does not support ipv6 ip discovery" — fixed text "network type does not support" / "ip discovery" around the two values taken from the request (the NetworkType value, then the IpDiscovery value) — and no cluster is created, so DescribeClusters answers ClusterNotFoundFault "Cluster <name> not found." The rule is applied before the ACL lookup: the same mismatch with an absent ACL still yields the IpDiscovery refusal.
Emulator: returns HTTP 200 and a created Cluster carrying 'NetworkType': 'ipv4' together with 'IpDiscovery': 'ipv6', i.e. it stores the contradictory pair and bills a cluster the request should never have made.
Why: a client that relies on the refusal to catch an unreachable addressing configuration gets an "available" cluster whose nodes cannot be discovered the way it asked, and its negative-path error handling is never exercised.
Fix: the CreateCluster handler's input validation (the NetworkType/IpDiscovery compatibility rule), ordered before the ACL lookup.
Traces: memorydb.create-cluster-ip-discovery-incompatible-with-network-type-rejected.

Cause 2 of 6: SnsTopicArn is not validated as an ARN.
AWS: Smithy: CreateCluster.SnsTopicArn -> String (no pattern in the model); modeled error InvalidParameterValueException (client, 400). Recorded behavior: a SnsTopicArn whose value is not an SNS topic ARN is refused 400 InvalidParameterValueException with the fixed message "The provided customer sns topic arn is invalid" (no variable part), and this check runs before the ACL is resolved; the ARN of the caller's own topic — and of one already deleted — passes it and the request proceeds to the ACL lookup.
Emulator: ignores SnsTopicArn entirely and answers the malformed-ARN request with ('ACLNotFoundFault', 'ACL <acl> not found'), the refusal reserved for a well-formed request.
Why: a client cannot tell a malformed notification target from a missing ACL; it fixes the wrong field, and a cluster created with a valid ACL would silently publish no notifications.
Fix: the CreateCluster handler's input validation (SnsTopicArn shape check), ordered before the ACL lookup.
Traces: memorydb.create-cluster-malformed-sns-topic-arn-rejected.

Cause 3 of 6: MaintenanceWindow and SnapshotWindow formats, and their overlap, are not validated.
AWS: Smithy: CreateCluster.MaintenanceWindow / .SnapshotWindow -> String; modeled error InvalidParameterValueException (client, 400). Recorded behavior (see https://docs.aws.amazon.com/memorydb/latest/devguide/snapshots-automatic.html): a MaintenanceWindow not of the form ddd:hh24:mi-ddd:hh24:mi is refused 400 InvalidParameterValueException "Invalid maintenance window format. Should be specified as a range ddd:hh24:mi-ddd:hh24:mi (24H Clock UTC). Example: Sun:23:15-Mon:03:15"; a SnapshotWindow not of the form hh24:mi-hh24:mi is refused "Invalid backup window format. Should be specified as a range hh24:mi-hh24:mi (24H Clock UTC). Example: 03:15-08:15"; two well-formed windows whose spans intersect are refused "The snapshot window and maintenance window must not overlap." All three messages are fixed text with no values from the request. Nothing is created, and a well-formed disjoint pair reaches the ACL lookup.
Emulator: all three requests are answered ('ACLNotFoundFault', 'ACL <acl> not found') — the window strings are accepted unparsed.
Why: a client's scheduling mistakes (a human-readable window, overlapping maintenance and backup spans) are reported as a missing ACL, and against a valid ACL would be stored as a schedule AWS would never have accepted.
Fix: the CreateCluster handler's input validation (window format parsing and overlap check), ordered before the ACL lookup.
Traces: memorydb.maintenance-and-snapshot-window-format-and-overlap-rejected.

Cause 4 of 6: a parameter group belonging to the other engine's family is accepted.
AWS: Smithy: CreateCluster.ParameterGroupName -> String, CreateCluster.Engine -> String; modeled error InvalidParameterCombinationException (client, 400). Recorded behavior (https://docs.aws.amazon.com/memorydb/latest/devguide/parametergroups.redis.html): Engine=valkey with a redis-family parameter group is refused 400 InvalidParameterCombinationException "durable_redis parameter group is not applicable to engine durable_valkey", and the mirror case Engine=redis with a valkey-family group "durable_valkey parameter group is not applicable to engine durable_redis" — fixed text "parameter group is not applicable to engine" with the group's engine family and the requested engine (in AWS's durable_<engine> spelling) as the variable parts. Nothing is created, and each engine paired with its own family reaches the ACL lookup.
Emulator: both mismatched pairs are answered ('ACLNotFoundFault', 'ACL <acl> not found'); the family/engine pairing is never compared.
Why: a client that mixes engines and families gets no signal at create time and, with a valid ACL, a cluster whose parameter group does not belong to its engine.
Fix: the CreateCluster handler's input validation (Engine vs ParameterGroupName family pairing), ordered before the ACL lookup.
Traces: memorydb.parameter-group-of-another-engine-rejected.

Cause 5 of 6: SnapshotRetentionLimit is not bounded at 35 days.
AWS: Smithy: CreateCluster.SnapshotRetentionLimit -> IntegerOptional (no @range in the model); modeled error InvalidParameterValueException (client, 400). Recorded behavior (https://docs.aws.amazon.com/memorydb/latest/devguide/snapshots-automatic.html): a value one past the 35-day maximum is refused 400 InvalidParameterValueException "Invalid snapshot retention limit: <value>. Retention limit must be between 0 and 35." — fixed text "Invalid snapshot retention limit: " / "Retention limit must be between 0 and 35." with the rejected value from the request filled in. Nothing is created; 35 and 0 pass the rule and reach the ACL lookup.
Emulator: the out-of-range value is answered ('ACLNotFoundFault', 'ACL <acl> not found'); the bound is never applied.
Why: a client validating its retention configuration against the API gets a misleading ACL error, and with a valid ACL stores a retention period AWS cannot honour.
Fix: the CreateCluster handler's input validation (SnapshotRetentionLimit range 0..35), ordered before the ACL lookup.
Traces: memorydb.snapshot-retention-limit-above-thirty-five-days-rejected.

Cause 6 of 6: NetworkType=dual_stack is accepted on a subnet group whose subnets carry no IPv6 CIDR.
AWS: Smithy: CreateCluster.NetworkType -> NetworkType enum; modeled error InvalidVPCNetworkStateFault (client, HTTP 400). Recorded behavior: requesting dual_stack against a subnet group whose SupportedNetworkTypes is ['ipv4'] is refused 400 InvalidVPCNetworkStateFault "Cannot create Cluster with requested network type:dual_stack without subnets with ipv6 cidr." — fixed text with the requested network type as the only variable part — and the same request succeeds past that rule (reaching the ACL lookup) once an IPv6 block is associated to the subnet, then is refused again after it is disassociated.
Emulator: answers the dual_stack request on the IPv4-only group with ('ACLNotFoundFault', 'ACL <acl> not found'); the requested network type is never checked against the subnet group's SupportedNetworkTypes.
Why: a client cannot discover that its VPC/subnet addressing does not support the cluster it asked for; the condition surfaces later as an unreachable dual-stack endpoint instead of a create-time refusal.
Fix: the CreateCluster handler's input validation (NetworkType vs the resolved subnet group's / subnets' SupportedNetworkTypes), ordered before the ACL lookup.
Traces: memorydb.subnet-group-network-types-track-subnet-ipv6-association.

## Evidence
Cause 1 — expected ('InvalidParameterValueException', 'ipv4 network type does not support ipv6 ip discovery'); actual HTTP 200 with Cluster {'Name': '<cluster>', 'Status': 'creating', ..., 'NetworkType': 'ipv4', 'IpDiscovery': 'ipv6'} (no error raised).
Cause 2 — expected ('InvalidParameterValueException', 'The provided customer sns topic arn is invalid'); actual ('ACLNotFoundFault', 'ACL <acl-name> not found').
Cause 3 — expected ('InvalidParameterValueException', 'Invalid maintenance window format. Should be specified as a range ddd:hh24:mi-ddd:hh24:mi (24H Clock UTC). Example: Sun:23:15-Mon:03:15') for MaintenanceWindow='sunday-early'; actual ('ACLNotFoundFault', 'ACL <acl-name> not found'). The same substitution is expected for SnapshotWindow='eight-to-nine' ('Invalid backup window format. ...') and for the overlapping pair ('The snapshot window and maintenance window must not overlap.').
Cause 4 — expected ('InvalidParameterCombinationException', 'durable_redis parameter group is not applicable to engine durable_valkey') for Engine=valkey + default.memorydb-redis7; actual ('ACLNotFoundFault', 'ACL <acl-name> not found').
Cause 5 — expected ('InvalidParameterValueException', 'Invalid snapshot retention limit: 36. Retention limit must be between 0 and 35.'); actual ('ACLNotFoundFault', 'ACL <acl-name> not found').
Cause 6 — expected ('InvalidVPCNetworkStateFault', 'Cannot create Cluster with requested network type:dual_stack without subnets with ipv6 cidr.'); actual ('ACLNotFoundFault', 'ACL <acl-name> not found').

## Steps to Reproduce
For every cause, create a subnet group over the region's subnets, then call memorydb CreateCluster with ClusterName/NodeType=db.t4g.small/NumShards=1/NumReplicasPerShard=0/SubnetGroupName=<that group> and ACLName set to a name no ACL uses, adding the cause's field:
1. NetworkType='ipv4', IpDiscovery='ipv6' (and, with ACLName='open-access', observe the cluster is created at all).
2. SnsTopicArn='not-an-arn'.
3. MaintenanceWindow='sunday-early' + SnapshotWindow='08:00-09:00'; then MaintenanceWindow='sun:05:00-sun:06:00' + SnapshotWindow='eight-to-nine'; then MaintenanceWindow='sun:05:00-sun:06:00' + SnapshotWindow='05:00-06:00'.
4. Engine='valkey', ParameterGroupName='default.memorydb-redis7' (and the mirror Engine='redis', ParameterGroupName='default.memorydb-valkey7').
5. SnapshotRetentionLimit=36 (then 35 and 0, which must reach the ACL refusal).
6. Build a subnet group over a subnet with no IPv6 CIDR (DescribeSubnetGroups shows SupportedNetworkTypes ['ipv4']) and call CreateCluster with NetworkType='dual_stack'.
Each call must be refused with the code/message in the evidence before the ACL is resolved, and DescribeClusters must answer ClusterNotFoundFault afterwards.
