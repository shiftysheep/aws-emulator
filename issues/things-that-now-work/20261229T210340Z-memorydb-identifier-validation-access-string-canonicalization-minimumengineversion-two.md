Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: memorydb.cluster-created-without-tls-or-engine-version-takes-tls-the-default-version-and-its-parameter-group memorydb.create-snapshot-cluster-name-ending-in-hyphen-rejected memorydb.parameter-group-name-ending-in-hyphen-rejected memorydb.create-user-unknown-key-permission-letter-rejected memorydb.key-permission-access-string-sets-user-and-acl-minimum-engine-version memorydb.subnet-group-spanning-two-vpcs-rejected memorydb.tag-count-past-fifty-per-resource-rejected
Issue-Shape-Id: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Key: memorydb.cluster-created-without-tls-or-engine-version-takes-tls-the-default-version-and-its-parameter-group|run#15|AssertionError|assert len(defaults) == 1, (
Issue-Key: memorydb.create-snapshot-cluster-name-ending-in-hyphen-rejected|run#7|AssertionError|assert (code, message) == (
Issue-Key: memorydb.parameter-group-name-ending-in-hyphen-rejected|run#14|AssertionError|assert looked_up == ("InvalidParameterValueException", _INVALID_NAME), f"describing the refused name gave {looked_up!r}"
Issue-Key: memorydb.create-user-unknown-key-permission-letter-rejected|run#18|AssertionError|assert stored["AccessString"] == "on ~cart:* resetchannels +@all", (
Issue-Key: memorydb.key-permission-access-string-sets-user-and-acl-minimum-engine-version|run#15|AssertionError|assert second["MinimumEngineVersion"] == "7.0", (
Issue-Key: memorydb.subnet-group-spanning-two-vpcs-rejected|run#15|AssertionError|assert got in _two_vpc_refusals(sub_a, sub_b), f"creating a two-VPC subnet group gave {got!r}"
Issue-Key: memorydb.tag-count-past-fifty-per-resource-rejected|_refusal#7|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Trace-Services: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# memorydb: identifier validation, access-string canonicalization, MinimumEngineVersion, two-VPC subnet refusal, the 50-tag quota and DefaultOnly engine versions all diverge

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineVersions,CreateSnapshot,DescribeParameterGroups,CreateUser,CreateSubnetGroup,UpdateSubnetGroup,CreateParameterGroup,TagResource

## Description
Seven unrelated root causes in the MemoryDB emulator outside CreateCluster, each grounded in its own failing check. Seven causes.

Cause 1 of 7: DescribeEngineVersions with DefaultOnly=true names more than one default version per engine.
AWS: Smithy: DescribeEngineVersions input member DefaultOnly -> Boolean (default false), output EngineVersions -> EngineVersionInfoList of EngineVersionInfo {Engine, EngineVersion, EnginePatchVersion, ParameterGroupFamily}. Recorded behavior: DescribeEngineVersions(Engine='redis', DefaultOnly=true) returns exactly one EngineVersionInfo — the one default version for that engine — and a cluster created without EngineVersion runs that version and the 'default.' + ParameterGroupFamily (underscores replaced by hyphens) parameter group.
Emulator: returns two entries for Engine='redis', DefaultOnly=true — EngineVersion '6.2' (family memorydb_redis6) and '7.1' (family memorydb_redis7) — so the engine has no single default.
Why: a client that resolves "the default engine version" (to pin a version, or to derive the default parameter group family) cannot: the answer is ambiguous, and any selection it makes may disagree with the version the service actually assigns.
Fix: the DescribeEngineVersions handler / the engine-version catalogue in MemoryDB state — exactly one version per engine must be flagged default, and the DefaultOnly filter must return only it.
Traces: memorydb.cluster-created-without-tls-or-engine-version-takes-tls-the-default-version-and-its-parameter-group.

Cause 2 of 7: CreateSnapshot does not validate ClusterName as an identifier.
AWS: Smithy: CreateSnapshot.ClusterName -> String (required); modeled errors InvalidParameterValueException (client, 400) and ClusterNotFoundFault (client, 404). Recorded behavior: a ClusterName ending with a hyphen is refused 400 InvalidParameterValueException "Cluster name specified is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." (entirely fixed text), no snapshot is made, and the same name without the trailing hyphen passes the name rule and is refused only as ClusterNotFoundFault "Cluster not found: <name>" (variable part: the requested cluster name).
Emulator: answers the trailing-hyphen name with ('ClusterNotFoundFault', 'Cluster not found: <name>-'), i.e. it skips the identifier rule and goes straight to the lookup.
Why: a client cannot distinguish a syntactically impossible name from a cluster that does not exist; retry/creation logic keyed on ClusterNotFoundFault will keep trying a name the service can never accept.
Fix: CreateSnapshot's input validation (the ClusterName identifier rule), ordered before the cluster lookup.
Traces: memorydb.create-snapshot-cluster-name-ending-in-hyphen-rejected.

Cause 3 of 7: DescribeParameterGroups does not validate ParameterGroupName as an identifier.
AWS: Smithy: DescribeParameterGroups.ParameterGroupName -> String; modeled errors InvalidParameterValueException (client, 400) and ParameterGroupNotFoundFault (client, 404). Recorded behavior: describing a name that ends with a hyphen is refused 400 InvalidParameterValueException "The parameter ParameterGroupName is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." — fixed text with the member name ParameterGroupName as its only variable part. (CreateParameterGroup already refuses the same name with that message in the emulator, so the rule exists; the read path does not apply it.)
Emulator: answers ('ParameterGroupNotFoundFault', 'Parameter Group not found.').
Why: the same name is classified differently by create and describe, so a client probing whether a name is usable gets "not found" for a name that is in fact invalid.
Fix: DescribeParameterGroups' input validation — share the identifier rule CreateParameterGroup uses, applied before the lookup.
Traces: memorydb.parameter-group-name-ending-in-hyphen-rejected.

Cause 4 of 7: an access string's %RW~ key-permission selector is not canonicalized to the plain ~ pattern.
AWS: Smithy: CreateUser.AccessString -> AccessString (@pattern "\\S", required); User.AccessString is "Access permissions string used for this user." Recorded behavior: a selector that grants both read and write (%RW~<pattern>) is equivalent to the plain key pattern, and the stored string reads back with the plain form and the canonical additions the service makes, e.g. "on %RW~cart:* +@all" is stored as "on ~cart:* resetchannels +@all". (An unknown selector letter, e.g. %X~, is refused 400 InvalidParameterValueException "The access-string is invalid." — the emulator already does this correctly.)
Emulator: stores the request's text verbatim, 'on %RW~cart:* resetchannels +@all' — the resetchannels normalization is applied but %RW~ is left uncollapsed.
Why: a client that compares the access string it submitted with the one DescribeUsers reports (drift detection, idempotent reconciliation) sees a permanent difference against AWS, and two requests AWS treats as identical read back as different users.
Fix: the access-string parser/serializer behind CreateUser and UpdateUser (canonicalization of key-permission selectors) in MemoryDB's user state.
Traces: memorydb.create-user-unknown-key-permission-letter-rejected.

Cause 5 of 7: MinimumEngineVersion ignores key-permission selectors on users and on the ACLs holding them.
AWS: Smithy: User.MinimumEngineVersion -> String, "The minimum engine version supported for the user"; the ACL likewise reports MinimumEngineVersion. Recorded behavior: a user whose access string uses a key-permission selector (%R~ / %W~) requires engine 7.0 and reports MinimumEngineVersion '7.0'; a user with only plain key patterns reports '6.2'; an ACL reports the highest requirement among its members ('7.0' while it holds the keyed user), and rewriting that member's string to plain patterns lowers the user and the ACL back to '6.2'.
Emulator: the keyed user (AccessString 'on %R~orders:* &* -@all +@read', stored correctly) reports MinimumEngineVersion '6.2'; the requirement is never derived from the access string, so the ACL's reported minimum cannot rise either.
Why: a client that reads MinimumEngineVersion to decide whether a cluster's engine can carry an ACL will attach a user the engine cannot support, and sees the value never change when access strings are rewritten.
Fix: the MinimumEngineVersion derivation in MemoryDB's user/ACL state (compute from the parsed access string; propagate the maximum over an ACL's members on create and on UpdateUser).
Traces: memorydb.key-permission-access-string-sets-user-and-acl-minimum-engine-version.

Cause 6 of 7: a subnet group spanning two VPCs is refused with the wrong error code and message.
AWS: Smithy: CreateSubnetGroup and UpdateSubnetGroup both declare InvalidSubnet (client, HTTP 400) and SubnetNotAllowedFault (client, 400). Recorded behavior: giving CreateSubnetGroup (or UpdateSubnetGroup) subnets from two different VPCs is refused 400 InvalidSubnet with the message "Subnets <subnet-a> and <subnet-b> are not in the same VPC." — fixed text "Subnets" / "and" / "are not in the same VPC." with the two subnet ids from the request as the variable parts, listed in either order. Nothing is created and an existing group keeps its original subnets.
Emulator: refuses with ('SubnetNotAllowedFault', 'The requested subnets are not all in a common VPC.') — a different modeled error code and a message that names neither subnet.
Why: a client branching on the error code (InvalidSubnet) treats the refusal as a different class of failure, and the message identifies no subnet, so it cannot tell which member of the set is the offender.
Fix: the CreateSubnetGroup/UpdateSubnetGroup handlers' VPC-consistency check — raise InvalidSubnet and render the message from the two conflicting subnet ids.
Traces: memorydb.subnet-group-spanning-two-vpcs-rejected.

Cause 7 of 7: the 50-tags-per-resource quota is not enforced.
AWS: Smithy: CreateParameterGroup.Tags / CreateCluster.Tags / TagResource.Tags -> TagList (@length max 200 in the model, which does not express the service quota); modeled error TagQuotaPerResourceExceeded (client, HTTP 400) on CreateParameterGroup, CreateCluster, CreateSnapshot, CreateSubnetGroup, CreateUser and TagResource. Recorded behavior (https://docs.aws.amazon.com/memorydb/latest/devguide/tagging-resources.html, Tag restrictions: 50 tags per resource): a create carrying 51 tags, and a TagResource that would take a resource from 50 to 51, are each refused 400 TagQuotaPerResourceExceeded with the fixed message "You have exceeded the number of tags per resource."; nothing is created and no tag is changed, while exactly 50 tags are accepted, an overwrite of an existing key at 50 succeeds, and a new key is accepted once a slot is freed by UntagResource.
Emulator: CreateParameterGroup with 51 tags returns HTTP 200 and creates the group; the quota is not applied on the create path (the check never reaches the TagResource half).
Why: a client that relies on the quota refusal to keep a resource within AWS's tag limit builds state the real service would have rejected, and its handling of TagQuotaPerResourceExceeded is never exercised.
Fix: a shared tag-quota check in MemoryDB's tagging state, applied by every create that accepts Tags and by TagResource (count after merge, overwrites of existing keys not counted as new).
Traces: memorydb.tag-count-past-fifty-per-resource-rejected.

## Evidence
Cause 1 — DescribeEngineVersions(Engine='redis', DefaultOnly=True) expected 1 entry; actual 2: [{'Engine': 'redis', 'EngineVersion': '6.2', 'EnginePatchVersion': '6.2.6', 'ParameterGroupFamily': 'memorydb_redis6'}, {'Engine': 'redis', 'EngineVersion': '7.1', 'EnginePatchVersion': '7.1.1', 'ParameterGroupFamily': 'memorydb_redis7'}].
Cause 2 — CreateSnapshot(ClusterName='<stem>-') expected ('InvalidParameterValueException', 'Cluster name specified is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.'); actual ('ClusterNotFoundFault', 'Cluster not found: <stem>-').
Cause 3 — DescribeParameterGroups(ParameterGroupName='<stem>-') expected ('InvalidParameterValueException', 'The parameter ParameterGroupName is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.'); actual ('ParameterGroupNotFoundFault', 'Parameter Group not found.').
Cause 4 — CreateUser(AccessString='on %RW~cart:* +@all') expected DescribeUsers AccessString 'on ~cart:* resetchannels +@all'; actual 'on %RW~cart:* resetchannels +@all'.
Cause 5 — CreateUser(AccessString='on %R~orders:* &* +@read') expected MinimumEngineVersion '7.0' (and the holding ACL '7.0'); actual '6.2'.
Cause 6 — CreateSubnetGroup(SubnetIds=[<subnet-a>, <subnet-b>] from two VPCs) expected ('InvalidSubnet', 'Subnets <subnet-a> and <subnet-b> are not in the same VPC.') in either subnet order; actual ('SubnetNotAllowedFault', 'The requested subnets are not all in a common VPC.').
Cause 7 — CreateParameterGroup(Family='memorydb_valkey7', Tags=[51 tags]) expected ('TagQuotaPerResourceExceeded', 'You have exceeded the number of tags per resource.'); actual HTTP 200 with {'ParameterGroup': {'Name': '<name>', 'Family': 'memorydb_valkey7', 'Description': 'tag limit', 'ARN': 'arn:aws:memorydb:<region>:<account>:parametergroup/<name>'}}.

## Steps to Reproduce
1. memorydb DescribeEngineVersions(Engine='redis', DefaultOnly=True) — expect exactly one EngineVersionInfo.
2. memorydb CreateSnapshot(ClusterName='<name>-', SnapshotName='<name>-copy') — expect the invalid-identifier refusal; then CreateSnapshot with '<name>' (no trailing hyphen) — expect ClusterNotFoundFault 'Cluster not found: <name>'.
3. CreateParameterGroup(ParameterGroupName='<name>-', Family='memorydb_valkey7') — already refused as invalid; then DescribeParameterGroups(ParameterGroupName='<name>-') — expect the same InvalidParameterValueException, not ParameterGroupNotFoundFault.
4. CreateUser(UserName=..., AuthenticationMode={'Type':'password','Passwords':[...]}, AccessString='on %RW~cart:* +@all'); poll DescribeUsers until active and read AccessString.
5. CreateUser with AccessString='on %R~orders:* &* +@read' and read MinimumEngineVersion; CreateACL holding it and read the ACL's MinimumEngineVersion; UpdateUser to 'on ~orders:* &* +@read' and re-read both.
6. Create two VPCs with one subnet each (ec2 CreateVpc/CreateSubnet), then memorydb CreateSubnetGroup(SubnetIds=[subnet_a, subnet_b]); likewise UpdateSubnetGroup on an existing one-VPC group.
7. CreateParameterGroup(Family='memorydb_valkey7', Tags=<51 distinct tags>) — expect TagQuotaPerResourceExceeded and no group; then create with exactly 50 and TagResource one more key — expect the same refusal with the tags unchanged.
