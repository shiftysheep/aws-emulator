Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-create-resolver-conflict-detection-enum
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-create-resolver-conflict-detection-enum
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateResolver|4xx->4xx|$.message
Issue-Key: appsync|CreateResolver|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appsync|CreateResolver|4xx->4xx|status
Issue-Key: appsync|DeleteDataSource|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 09eb4c4ac205374f6ed6a1ec529b8367e4415339

# appsync: a conflict-detection DynamoDB data source is unreachable after creation — CreateResolver and DeleteDataSource both answer 404

> _Note: this issue was identified against the code base at commit `09eb4c4ac205374f6ed6a1ec529b8367e4415339`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResolver

## Description
Two net-new wire divergences in the AppSync emulator, both in the fixture appsync-create-resolver-conflict-detection-enum and both in the same area: a DynamoDB data source the fixture created on the API is not resolvable by later operations on that API, so the operation that should have validated the resolver's SyncConfig instead reports the data source as missing, and the teardown delete of that same data source fails. 2 causes in this issue; a fixer must close BOTH before submitting.

Cause 1 of 2: CreateResolver with a syncConfig over a non-versioned data source answers 404 NotFoundException "No data source found named <name>" instead of AWS's 400 BadRequestException "Data source must be configured for versioned items when specifying SyncConfig on the resolver."
AWS: Smithy (appsync) CreateResolver — POST /v1/apis/{apiId}/types/{typeName}/resolvers — takes dataSourceName (ResourceName, @pattern ^[_A-Za-z][_0-9A-Za-z]*$) and syncConfig (SyncConfig: conflictHandler, conflictDetection, lambdaConflictHandlerConfig) and models BadRequestException (httpError 400, "The request is not well formed. For example, a value is invalid or a required field is missing.") and NotFoundException (httpError 404, "The resource specified in the request was not found."). Recorded behavior: when the named data source EXISTS but its dynamodbConfig is not configured for versioned items (versioned/deltaSyncConfig absent), AWS refuses the create with 400 BadRequestException and the message "Data source must be configured for versioned items when specifying SyncConfig on the resolver." — that message is entirely fixed text, with no request or state values in it. The 404 NotFoundException class is reserved for the case where the apiId/type/data source genuinely does not exist.
Emulator: answers HTTP 404 with x-amzn-errortype NotFoundException and the message "No data source found named <dataSourceName>" (the recorded run shows the data-source name from the request interpolated into it), i.e. it cannot resolve a data source the same fixture created on that API, so the versioned-items precondition on syncConfig is never evaluated at all. Note that this emulator message is also not AWS's not-found wording for a data source (AWS uses the fixed "Data source not found."), so even on the genuine not-found path the text diverges.
Why: a client enabling conflict detection on a resolver over a non-versioned table gets a 404 "missing data source" instead of the 400 that tells it to turn on versioning. Code branching on NotFoundException re-creates the data source (or gives up believing the API has no data sources) and never fixes the actual problem, and the status change 400 -> 404 flips the error from an input error into a resource-missing error for every SDK retry/branch policy.
Fix: CreateResolver's handler — its data-source resolution for the request's apiId (it must find a data source that CreateDataSource accepted on that API) and the syncConfig validation branch that must then raise the modeled BadRequestException with the fixed message above.
Traces: appsync-create-resolver-conflict-detection-enum#task#17.

Cause 2 of 2: DeleteDataSource answers 404 for a data source created earlier in the same API's lifecycle, where AWS answers 200.
AWS: Smithy (appsync) DeleteDataSource — DELETE /v1/apis/{apiId}/datasources/{name}, http code 200, empty output — answers 200 with an empty body when the named data source exists on that API, and 404 NotFoundException only when it does not. Recorded behavior for the teardown of a data source created earlier in the same fixture is HTTP 200.
Emulator: answers HTTP 404 for that delete, i.e. the data source the emulator itself returned 200 for at create time is no longer resolvable by name on the same apiId.
Why: cleanup/teardown of an AppSync API fails against the emulator. Infrastructure tooling (CloudFormation-style delete, test teardown, CDK destroy) treats the 404 as an unexpected failure or leaks the resource, and any client that creates then deletes a data source cannot complete the lifecycle. Together with Cause 1 this points at one underlying defect: a data source created with a DynamoDB (conflict-detection) config is not durably registered in the API's data-source state, so every later lookup by name — CreateResolver's and DeleteDataSource's alike — misses it.
Fix: CreateDataSource's state write and the per-API data-source lookup shared by the DeleteDataSource/GetDataSource/CreateResolver handlers — the created data source must be keyed by (apiId, name) so later operations find it.
Traces: appsync-create-resolver-conflict-detection-enum#teardown#23.

Neither cause is covered by an existing open issue: 20261029T174359Z-appsync-control-plane-error-semantics-not-found-bad.md describes not-found/bad-request inversions and the "Data source not found." wording for CreateFunction/UpdateFunction, and 20261217T042729Z-appsync-8-net-new-causes-createfunction-createresolver-createdatasource.md describes missing CreateResolver/CreateDataSource BadRequestException refusals, but neither carries these replay keys nor the data-source-disappears-after-create behavior above, and the replay report marks both steps as owned by no issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up: true, 1457/1498 steps passed):

Cause 1 — fixture appsync-create-resolver-conflict-detection-enum, step task#17, operation CreateResolver, verdict mismatch:
  status: expected 400, got 404
  $.message: expected 'Data source must be configured for versioned items when specifying SyncConfig on the resolver.', got 'No data source found named sim2real_probe_cdtable_dad60bf2' (the trailing token is the per-run data-source name from the request; the requirement is the fixed expected sentence, which carries no variable parts)
  $headers.x-amzn-errortype: expected a shaped BadRequestException value, got 'NotFoundException'

Cause 2 — fixture appsync-create-resolver-conflict-detection-enum, step teardown#23, operation DeleteDataSource, verdict mismatch:
  status: expected 200, got 404 (affected_count 1)

Both clusters report stub_path "" and owned_by [] — neither is blocked by an unimplemented operation nor owned by an open issue.

## Steps to Reproduce
1. CreateGraphqlApi (AWS_IAM or API_KEY) and StartSchemaCreation for a schema with a type whose field will carry the resolver.
2. CreateDataSource(apiId, name='<ds>', type='AMAZON_DYNAMODB', dynamodbConfig={tableName, awsRegion} WITHOUT versioned/deltaSyncConfig, serviceRoleArn=<role>) -> HTTP 200.
3. CreateResolver(apiId, typeName, fieldName, dataSourceName='<ds>', kind=UNIT, request/responseMappingTemplate, syncConfig={conflictHandler, conflictDetection=VERSION}) -> expect 400 BadRequestException with the message 'Data source must be configured for versioned items when specifying SyncConfig on the resolver.'; the emulator answers 404 NotFoundException 'No data source found named <ds>'.
4. DeleteDataSource(apiId, name='<ds>') -> expect HTTP 200 with an empty body; the emulator answers 404.
5. GetDataSource(apiId, name='<ds>') after step 2 shows whether the create was persisted at all.
