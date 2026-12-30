Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-cluster-pgaudit-log-class-list-subtraction-and-unknown-class
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-cluster-pgaudit-log-class-list-subtraction-and-unknown-class rds-db-parameters-pagination
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBClusterParameters|2xx->4xx|$.DescribeDBClusterParametersResponse
Issue-Key: rds|DescribeDBClusterParameters|2xx->4xx|status
Issue-Key: rds|DescribeDBClusterParameters|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|DescribeDBClusterParameters|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeDBClusterParameters|4xx->4xx|status
Issue-Key: rds|DescribeDBParameters|2xx->4xx|$.DescribeDBParametersResponse
Issue-Key: rds|DescribeDBParameters|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# rds parameter describes refuse the modelled Filters member instead of serving the page (3 causes)

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusterParameters

## Description
DescribeDBClusterParameters and DescribeDBParameters answer a 400 ValidationException saying the request's Filters member is unsupported, in place of the normal 200 page — and that blanket refusal also pre-empts the group-existence check, so an unknown parameter group is reported as a filter problem rather than as DBParameterGroupNotFound.

AWS (Smithy: DescribeDBClusterParameters input members DBClusterParameterGroupName (required), Source, Filters -> FilterList, MaxRecords, Marker; DescribeDBParameters has the identical shape; both model exactly one error, DBParameterGroupNotFoundFault, errorKind client, httpError 404, awsQueryError code 'DBParameterGroupNotFound'): Filters is a first-class request member, so a request carrying it is served — 200 with DescribeDBClusterParametersResult.Parameters filtered accordingly. ValidationException is not in either operation's error set and the service never names Filters as unsupported. When the named group does not exist the answer is 404 / DBParameterGroupNotFound with the message 'DBClusterParameterGroup not found: <groupName>' (fixed text 'DBClusterParameterGroup not found: ', variable part the DBClusterParameterGroupName from the request).
Emulator: 400, Error.Code 'ValidationException', Error.Message 'Filters is not currently supported by DescribeDBClusterParameters' — for a valid existing group and for a nonexistent group alike.
Why: any client that pages parameters with a filter (the documented way to read only the user-set or only the engine-default rows) gets a hard 400 instead of data, and a client probing for a missing group gets the wrong status (400 vs 404) and the wrong error code, so its DBParameterGroupNotFound handler never fires and the missing group looks like a malformed request.
Fix: the DescribeDBClusterParameters / DescribeDBParameters handlers — implement Filters in the read path (or at minimum stop rejecting it), and order the DBParameterGroupName lookup before any request-shape guard so an absent group yields DBParameterGroupNotFound.

Cause 1 of 3: DescribeDBClusterParameters with Filters over an existing cluster parameter group.
AWS: 200 with the pgaudit.log Parameter (ParameterName 'pgaudit.log', ParameterValue 'write', DataType 'list', ApplyType 'dynamic', Source 'user', IsModifiable 'true', AllowedValues the pgaudit class set, SupportedEngineModes member 'provisioned') inside DescribeDBClusterParametersResult.Parameters.
Emulator: 400 ValidationException 'Filters is not currently supported by DescribeDBClusterParameters'; no result body at all.
Traces: rds-aurora-cluster-pgaudit-log-class-list-subtraction-and-unknown-class#task#3 (cluster also covers #task#5 and #task#8 of the same fixture).

Cause 2 of 3: DescribeDBClusterParameters naming a cluster parameter group that does not exist.
AWS: 404, Error.Code 'DBParameterGroupNotFound', Message 'DBClusterParameterGroup not found: <groupName>' (the recorded run names the probe group it created earlier in the fixture).
Emulator: 400, Code 'ValidationException', Message 'Filters is not currently supported by DescribeDBClusterParameters' — the filter guard short-circuits the lookup.
Traces: rds-aurora-cluster-pgaudit-log-class-list-subtraction-and-unknown-class#task#10.

Cause 3 of 3: DescribeDBParameters paging a mysql-family group returns 400 where AWS returns 200 with the page of Parameter rows (host_cache_size, information_schema_stats_expiry, innodb_* ... each with AllowedValues/ApplyType/DataType/Description/IsModifiable/Source/ApplyMethod/ParameterValue). Hypothesis: the same Filters guard on DescribeDBParameters, which the replay reports with the sibling wording 'Filters is not currently supported by DescribeDBParameters'.
Traces: rds-db-parameters-pagination#task#8.

## Evidence
Replay, 3 clusters:
- DescribeDBClusterParameters: status expected 200, got 400; $.DescribeDBClusterParametersResponse missing (expected DescribeDBClusterParametersResult.Parameters.Parameter = {'ParameterName': 'pgaudit.log', 'ParameterValue': 'write', 'AllowedValues': 'ddl,function,misc,read,role,write,none,all,-ddl,-function,-misc,-read,-role,-write', 'ApplyType': 'dynamic', 'DataType': 'list', 'Description': 'Specifies which classes of statements will be logged by session audit logging.', 'ApplyMethod': 'immediate', 'Source': 'user', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}}, got None). affected_count=3.
- DescribeDBClusterParameters on an absent group: status expected 404, got 400; Error.Code expected 'DBParameterGroupNotFound', got 'ValidationException'; Error.Message expected 'DBClusterParameterGroup not found: <groupName>', got 'Filters is not currently supported by DescribeDBClusterParameters'.
- DescribeDBParameters: status expected 200, got 400; $.DescribeDBParametersResponse missing (expected a Parameters.Parameter list of mysql-family rows).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateDBClusterParameterGroup, ModifyDBClusterParameterGroup to set pgaudit.log, then DescribeDBClusterParameters on that group with Filters.member.1.Name/Values set (e.g. source=user) -> 400 ValidationException instead of the 200 page.
3. DescribeDBClusterParameters with the same Filters but a DBClusterParameterGroupName that was never created -> still the 400 ValidationException, not 404 DBParameterGroupNotFound 'DBClusterParameterGroup not found: <groupName>'.
4. DescribeDBParameters paging a mysql-family parameter group as in rds-db-parameters-pagination -> 400 instead of 200.
5. Re-replay rds-aurora-cluster-pgaudit-log-class-list-subtraction-and-unknown-class (task#3, task#10) and rds-db-parameters-pagination (task#8).
