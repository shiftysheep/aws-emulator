Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__xray.xray-enabled-api-records-caller-trace-with-resolver-subsegment
Issue-Key: appsync__xray.xray-enabled-api-records-caller-trace-with-resolver-subsegment|run#28|AssertionError|assert {k: detail.get(k) for k in want} == want, f"resolver subsegment {detail!r}"
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.xray#AWSXRay
Issue-Commit: 65d27c8320acbd6808940ea2d2f65090cdb3b1b0

# appsync__xray: the resolver subsegment of a traced GraphQL request carries the segment-level aws.app_sync block instead of the resolver's own fields (no type_name/resolver_type/resolver_datasource_type/resolver_datasource_name)

> _Note: this issue was identified against the code base at commit `65d27c8320acbd6808940ea2d2f65090cdb3b1b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetTraces

## Description
One net-new cause.

Cause 1 of 1: a query against an xrayEnabled GraphQL API does produce an AppSync segment and a per-resolver subsegment named `<ParentType>.<fieldName>`, but the subsegment's `aws.app_sync` block is populated with the SEGMENT's fields plus two keys AWS does not use, and none of the resolver-describing fields AWS puts there. Failing check: appsync__xray.xray-enabled-api-records-caller-trace-with-resolver-subsegment.

AWS: recorded behavior only — the segment document is an opaque JSON string in X-Ray's `Trace$Segments[].Document` (BatchGetTraces), so no Smithy shape constrains it; AppSync's X-Ray tracing documentation (https://docs.aws.amazon.com/appsync/latest/devguide/x-ray-tracing.html) is the contract. For a traced request AppSync emits one segment with `origin` `AWS::AppSync::GraphQLAPI` whose `aws.app_sync` names the API and the request (`graphql_api_id`, `operation`, `request_id`), and, nested under it, one subsegment per resolver that ran, named `<ParentType>.<fieldName>`, whose `aws.app_sync` describes THAT RESOLVER: `type_name` (the parent GraphQL type), `field_name`, `resolver_type` (`UNIT` for a unit resolver, `PIPELINE` for a pipeline resolver), `resolver_datasource_type` (the `type` of the data source the resolver names — e.g. `NONE`, `AMAZON_DYNAMODB`, `AWS_LAMBDA`) and `resolver_datasource_name` (that data source's name). These values are taken from the resolver and data-source records the API holds, never from the request.

Emulator: the segment itself matches (the check's segment-level assertions on trace_id, name, resource_arn, aws.app_sync.graphql_api_id, operation, request_id and http.response.status all passed, and exactly one `Query.greeting` subsegment exists), but the subsegment's `aws.app_sync` is `{'graphql_api_id': ..., 'request_id': ..., 'field_name': 'greeting', 'parent_type': 'Query', 'resolver_arn': 'arn:aws:appsync:<region>:<account>:apis/<apiId>/types/Query/resolvers/greeting', 'operation': 'QUERY'}`. So: the parent type is reported under the key `parent_type` instead of `type_name`; `resolver_type`, `resolver_datasource_type` and `resolver_datasource_name` are absent altogether; and the segment-level keys `graphql_api_id`, `request_id`, `operation` plus a `resolver_arn` key are repeated on the subsegment, which AWS's resolver subsegment does not carry. (The ids/ARN quoted above are this run's generated values and are not part of the requirement — the keys and their provenance are.)

Why: a client that reads the resolver subsegment as AWS documents it — a trace viewer, a service map, or any consumer grouping resolver latency by type/field or by data source — gets a missing key or `None` for `type_name`, `resolver_type`, `resolver_datasource_type` and `resolver_datasource_name`, so it cannot tell which data source a resolver hit or whether the resolver was UNIT or PIPELINE, and keys off `parent_type`/`resolver_arn` only if written against this emulator.

Fix: the AppSync GraphQL data plane's X-Ray emission, where the per-resolver subsegment is built — the subsegment's `aws.app_sync` block must be built from the resolver record (parent type under `type_name`, `field_name`, `resolver_type` from whether the resolver is unit or pipeline) and the data-source record it names (`resolver_datasource_type`, `resolver_datasource_name`), rather than cloned from the segment-level block.

Traces: appsync__xray.xray-enabled-api-records-caller-trace-with-resolver-subsegment.

## Evidence
Check appsync__xray.xray-enabled-api-records-caller-trace-with-resolver-subsegment, line 136:
    assert {k: detail.get(k) for k in want} == want, f"resolver subsegment {detail!r}"
AssertionError: resolver subsegment {'graphql_api_id': 'bgxzuby3raaffantiiz2gkznvd', 'request_id': 'b5de6f03-fc25-4742-897f-96e4404a1547', 'field_name': 'greeting', 'parent_type': 'Query', 'resolver_arn': 'arn:aws:appsync:us-west-2:000000000000:apis/bgxzuby3raaffantiiz2gkznvd/types/Query/resolvers/greeting', 'operation': 'QUERY'}

Expected (AWS) for the `Query.greeting` subsegment's aws.app_sync:
    type_name = 'Query'
    field_name = 'greeting'
    resolver_type = 'UNIT'
    resolver_datasource_type = 'NONE'
    resolver_datasource_name = 'local'   (the data source the resolver names)

Actual (emulator): type_name, resolver_type, resolver_datasource_type and resolver_datasource_name are all absent; the parent type appears as 'parent_type' and the block additionally repeats the segment-level graphql_api_id/request_id/operation and adds resolver_arn.

Everything up to that point passed: the response was HTTP 200 with {"data": {"greeting": "hello from a local resolver"}}, X-Amzn-Trace-Id echoed the sent root, exactly one segment with origin AWS::AppSync::GraphQLAPI appeared under that root with the correct name/resource_arn/aws.app_sync/http status, and exactly one subsegment named 'Query.greeting' was present.

## Steps to Reproduce
1. Boot the emulator (appsync + xray).
2. CreateGraphqlApi with authenticationType=API_KEY and xrayEnabled=true; StartSchemaCreation with `type Query { greeting: String }\nschema { query: Query }`; wait for GetSchemaCreationStatus = SUCCESS.
3. CreateDataSource name='local', type='NONE'; CreateResolver typeName='Query', fieldName='greeting', dataSourceName='local' with a local request template; CreateApiKey.
4. POST {"query": "{ greeting }"} to the API's GRAPHQL uri with headers x-api-key: <key> and X-Amzn-Trace-Id: Root=<root>;Sampled=1.
5. Call xray BatchGetTraces(TraceIds=[<root>]), parse Segments[].Document, take the segment whose origin is AWS::AppSync::GraphQLAPI, and read the subsegment named 'Query.greeting'.
6. Observe its aws.app_sync lacks type_name, resolver_type, resolver_datasource_type and resolver_datasource_name, and instead carries parent_type, resolver_arn and the segment-level graphql_api_id/request_id/operation.
