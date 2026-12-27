Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-metric-data-query-definition-input-bounds
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-metric-data-query-definition-input-bounds cloudwatch-metric-data-query-definition-lifecycle cloudwatch-query-definition-id-and-path-pattern cloudwatch-query-definition-id-length-edge query-definition-delete-id-64-characters-accepted-65-refused cloudwatch-metric-data-query-definition-tag-round-trip cw-alarm-mute-rule-tag-key-128-accepted-129-refused
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|PutMetricDataQueryDefinition|2xx->4xx|$.Arn
Issue-Key: monitoring|PutMetricDataQueryDefinition|2xx->4xx|$.CreatedAt
Issue-Key: monitoring|PutMetricDataQueryDefinition|2xx->4xx|$.Expression
Issue-Key: monitoring|PutMetricDataQueryDefinition|2xx->4xx|$.Id
Issue-Key: monitoring|PutMetricDataQueryDefinition|2xx->4xx|$.Path
Issue-Key: monitoring|PutMetricDataQueryDefinition|2xx->4xx|$.Type
Issue-Key: monitoring|PutMetricDataQueryDefinition|2xx->4xx|$.UpdatedAt
Issue-Key: monitoring|PutMetricDataQueryDefinition|2xx->4xx|status
Issue-Key: monitoring|GetMetricDataQueryDefinition|2xx->4xx|$.Arn
Issue-Key: monitoring|GetMetricDataQueryDefinition|2xx->4xx|$.CreatedAt
Issue-Key: monitoring|GetMetricDataQueryDefinition|2xx->4xx|$.Expression
Issue-Key: monitoring|GetMetricDataQueryDefinition|2xx->4xx|$.Id
Issue-Key: monitoring|GetMetricDataQueryDefinition|2xx->4xx|$.Path
Issue-Key: monitoring|GetMetricDataQueryDefinition|2xx->4xx|$.Type
Issue-Key: monitoring|GetMetricDataQueryDefinition|2xx->4xx|$.UpdatedAt
Issue-Key: monitoring|GetMetricDataQueryDefinition|2xx->4xx|status
Issue-Key: monitoring|GetMetricDataQueryDefinition|4xx->4xx|$.Message
Issue-Key: monitoring|PutMetricDataQueryDefinition|4xx->4xx|$.Message
Issue-Key: monitoring|PutMetricDataQueryDefinition|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|PutMetricDataQueryDefinition|4xx->4xx|status
Issue-Key: monitoring|ListTagsForResource|2xx->4xx|$.Tags
Issue-Key: monitoring|ListTagsForResource|2xx->4xx|status
Issue-Key: monitoring|TagResource|2xx->4xx|$
Issue-Key: monitoring|TagResource|2xx->4xx|status
Issue-Key: monitoring|UntagResource|2xx->4xx|$
Issue-Key: monitoring|UntagResource|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 2fb01b606c76263b33da6d5fd5b2de87415c71e7

# CloudWatch metric data query definitions are not persisted or addressable

> _Note: this issue was identified against the code base at commit `2fb01b606c76263b33da6d5fd5b2de87415c71e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricDataQueryDefinition

## Description
The MetricDataQueryDefinition resource in the monitoring (CloudWatch) emulator is effectively unusable: a create returns ResourceNotFoundException, the read-back of a definition that was created returns 404, the 404 body is empty, a duplicate-path create returns the wrong status/code/message, and the three tagging operations refuse a metric-query-definition ARN outright. 7 distinct causes, all in the query-definition store and its ARN handling.

Cause 1 of 7 — PutMetricDataQueryDefinition 404s instead of creating the definition.
AWS: Smithy PutMetricDataQueryDefinition takes Id (DefinitionId, @length 1-64, @pattern ^[a-zA-Z0-9-]{1,64}$), required Path, Expression and Type, and on success returns 200 with the required members Id, Arn, Path, Expression, Type, CreatedAt and UpdatedAt. The operation is @idempotent — a Put on an Id that does not exist yet creates it; ResourceNotFoundException (404) is modeled only for the case where a referenced resource is genuinely absent.
Emulator: returns HTTP 404 with no Arn/Id/Path/Expression/Type/CreatedAt/UpdatedAt, i.e. it treats Put as update-only and refuses to create.
Why: no client can ever create a metric data query definition — every create fails, and every subsequent read, list, tag and delete in the flow fails with it.
Fix: the PutMetricDataQueryDefinition handler/state — it must upsert into the query-definition store and return the full output shape rather than resolving an existing record first.
Traces: cloudwatch-metric-data-query-definition-input-bounds#task#8 (also input-bounds#task#13 family, lifecycle#task#10, query-definition-id-and-path-pattern#task#3, query-definition-id-length-edge#task#2, query-definition-delete-id-64-characters-accepted-65-refused#task#1).

Cause 2 of 7 — GetMetricDataQueryDefinition 404s for a definition that exists.
AWS: Smithy GetMetricDataQueryDefinition is @readonly and returns 200 with required Id, Arn, Path, Expression, Type, CreatedAt, UpdatedAt; ResourceNotFoundException only when no definition with that Id exists.
Emulator: HTTP 404 with an empty body for an Id that was just created by the fixture's Put.
Why: a client cannot read back a definition it created, so round-trip verification and any read-modify-write flow is impossible.
Fix: the GetMetricDataQueryDefinition handler's lookup against the query-definition store.
Traces: cloudwatch-metric-data-query-definition-input-bounds#task#9.

Cause 3 of 7 — the ResourceNotFoundException body omits Message.
AWS: Smithy ResourceNotFoundException carries ResourceType, ResourceId and Message; the recorded 404 for a missing query definition carries $.Message = "No query found with id '<id>'." — fixed text "No query found with id '" + the Id taken verbatim from the request + "'.".
Emulator: returns the 404 with $.Message absent entirely.
Why: SDK clients surface an empty error message, so callers cannot tell a missing definition from any other 404 and error-handling branches keyed on the message text do not fire.
Fix: the ResourceNotFoundException serializer/construction for the query-definition operations — populate Message with the modeled template.
Traces: cloudwatch-metric-data-query-definition-input-bounds#task#11.

Cause 4 of 7 — duplicate Path conflict returns the wrong status, error and message.
AWS: creating a second definition whose Path is already taken is refused with HTTP 400, header x-amzn-query-error: ConflictException;Sender, and $.Message = "A query with path '<path>' already exists." (fixed text around the Path value copied from the request). ConflictException is modeled on PutMetricDataQueryDefinition; under awsQuery the service reports it at 400 with the ConflictException;Sender query-error header.
Emulator: HTTP 409 with $.Message 'The path must be unique in your account and Region.' and no x-amzn-query-error header.
Why: awsQuery clients key off the x-amzn-query-error header and the 400 status; a bare 409 with no query-error header is not mapped to ConflictException, so the conflict is surfaced as an unmodeled transport error and retry/rename logic never triggers.
Fix: PutMetricDataQueryDefinition's conflict path — status, query-error header and message template.
Traces: cloudwatch-metric-data-query-definition-lifecycle#task#5.

Cause 5 of 7 — ListTagsForResource refuses a metric-query-definition ARN.
AWS: Smithy ListTagsForResource takes ResourceARN (AmazonResourceName, @length 1-1024) and returns 200 with the resource's Tags; the recorded response lists the tags that were attached at create time. Metric query definitions are taggable resources whose ARN is of the form arn:aws:cloudwatch:<region>:<account>:metric-query-definition/<id>.
Emulator: HTTP 400 and no Tags member.
Why: tags set on a query definition can never be read back, so tag-based inventory and policy checks fail.
Fix: the ARN parser used by the tagging operations — it does not recognise the metric-query-definition resource type.
Traces: cloudwatch-metric-data-query-definition-tag-round-trip#task#3.

Cause 6 of 7 — TagResource refuses a metric-query-definition ARN as malformed.
AWS: TagResource returns 200 with an empty body for a valid CloudWatch resource ARN; InvalidParameterValueException (400, awsQueryError InvalidParameterValue) is for an ARN that is actually malformed.
Emulator: HTTP 400 with {"__type": "com.amazon.coral.service#InvalidParameterValueException", "message": "ARN is invalid."} for a well-formed metric-query-definition ARN.
Why: tagging a query definition after creation is impossible, and the error wrongly blames the caller's ARN.
Fix: the TagResource handler's ARN recognition/validation.
Traces: cloudwatch-metric-data-query-definition-tag-round-trip#task#6.

Cause 7 of 7 — UntagResource refuses the same ARN.
AWS: UntagResource returns 200 with an empty body when the tag keys are removed.
Emulator: HTTP 400 with {"__type": "com.amazon.coral.service#InvalidParameterValueException", "message": "resourceARN is invalid."} — note it also names the member in a different case than cause 6, so the two handlers validate independently.
Why: tags cannot be removed from a query definition.
Fix: the UntagResource handler's ARN recognition/validation (share it with TagResource/ListTagsForResource).
Traces: cloudwatch-metric-data-query-definition-tag-round-trip#task#8.

## Evidence
Cause 1: expected 200 with $.Arn/$.Id/$.Path/$.Expression/$.Type/$.CreatedAt/$.UpdatedAt; actual 404 with all of them missing (cloudwatch-metric-data-query-definition-input-bounds#task#8, cluster of 5 steps).
Cause 2: expected 200 with the same seven members; actual 404, all missing (input-bounds#task#9, cluster of 5 steps).
Cause 3: expected $.Message "No query found with id '<id>'."; actual $.Message missing from the 404 body (input-bounds#task#11, cluster of 10 steps).
Cause 4: expected status 400, $.Message "A query with path '<path>' already exists.", header x-amzn-query-error 'ConflictException;Sender'; actual status 409, $.Message 'The path must be unique in your account and Region.', header absent (lifecycle#task#5, cluster of 2 steps).
Cause 5: expected 200 with Tags [{Key,Value},...]; actual 400 with Tags missing (tag-round-trip#task#3, cluster of 4 steps).
Cause 6: expected 200 {}; actual 400 {'__type': 'com.amazon.coral.service#InvalidParameterValueException', 'message': 'ARN is invalid.'} (tag-round-trip#task#6).
Cause 7: expected 200 {}; actual 400 {'__type': 'com.amazon.coral.service#InvalidParameterValueException', 'message': 'resourceARN is invalid.'} (tag-round-trip#task#8).
Smithy references: PutMetricDataQueryDefinition (@idempotent, required output Id/Arn/Path/Expression/Type/CreatedAt/UpdatedAt, errors ConflictException[409]/LimitExceededException/ResourceNotFoundException), GetMetricDataQueryDefinition (@readonly, same required output), ResourceNotFoundException {ResourceType, ResourceId, Message}, ConflictException {Message @length 1-255}, TagResource/ListTagsForResource/UntagResource ResourceARN AmazonResourceName @length 1-1024 with InvalidParameterValueException/ResourceNotFoundException.

## Steps to Reproduce
1. Replay fixture cloudwatch-metric-data-query-definition-input-bounds against the emulator and stop at step task#8: PutMetricDataQueryDefinition with a fresh Id, a Path, Expression 'AVG(METRICS())' and Type METRIC_MATH returns 404 instead of 200 with the definition.
2. Same fixture, step task#9: GetMetricDataQueryDefinition for that Id returns 404 instead of the definition.
3. Same fixture, step task#11: GetMetricDataQueryDefinition for an id that does not exist returns 404 with no $.Message.
4. Replay cloudwatch-metric-data-query-definition-lifecycle step task#5: PutMetricDataQueryDefinition reusing an existing Path returns 409 'The path must be unique in your account and Region.' instead of 400 + x-amzn-query-error: ConflictException;Sender + "A query with path '<path>' already exists.".
5. Replay cloudwatch-metric-data-query-definition-tag-round-trip steps task#3, task#6 and task#8: ListTagsForResource, TagResource and UntagResource on arn:aws:cloudwatch:<region>:<account>:metric-query-definition/<id> all return 400 instead of 200.
