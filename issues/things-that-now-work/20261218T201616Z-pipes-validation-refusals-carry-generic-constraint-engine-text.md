Issue-Source: trace-sweep-divergence
Issue-Trace: pipes-create-pipe-batch-depends-on-count-bound
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipes-create-pipe-batch-depends-on-count-bound pipes-create-pipe-log-group-arn-length-bound pipes-create-pipe-tag-key-length-bound pipes-ecs-target-placement-strategy-count-bound pipes-event-bus-target-endpoint-id-length-bounds pipes-s3-log-destination-bucket-name-length-bound pipes-list-pipes-name-prefix-length-bound pipes-tag-resource-key-length-limit pipes-update-pipe-desired-state-enum-edges
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|CreatePipe|4xx->4xx|$.message
Issue-Key: pipes|CreatePipe|4xx->4xx|$.fieldList
Issue-Key: pipes|TagResource|4xx->4xx|$.message
Issue-Related: 20261218T201616Z-pipes-pipename-length-and-pattern-are-enforced-where.md
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: a86e571a9ea25d6399787c00390cb1b93ed40e62

# pipes: validation refusals carry generic constraint-engine text instead of the service's own message

> _Note: this issue was identified against the code base at commit `a86e571a9ea25d6399787c00390cb1b93ed40e62`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Four root causes, all one shared fault: the emulator reaches the right HTTP status and the right error code for a refused request, but serialises a message its own generic constraint checker wrote rather than the message the pipes service sends for that error class — and in two of the four it also omits the ValidationException.fieldList member AWS populates. All four must be closed before this issue is submitted.

Cause 1 of 4: a list @length violation on CreatePipe is reported as if the list were a string.
AWS: Smithy com.amazonaws.pipes#BatchDependsOn is a list with @length min 0 max 20 (PipeTargetParameters.BatchJobParameters.DependsOn). A request with 21 entries is refused with HTTP 400 ValidationException whose message is the constraint-engine array form `[array is too long: must have at most <max> elements but instance has <n> elements]` — fixed text `[array is too long: must have at most `, ` elements but instance has `, ` elements]`, with <max> the model's @length max for the member and <n> the number of elements in the request.
Emulator: returns HTTP 400 ValidationException but with a STRING-length message built from a debug rendering of the list, i.e. `[string "<Debug rendering of the whole list>" is too long (length: <characters>, maximum allowed: <max>)]` — the reported length is the character count of the rendered list, not its element count, and the entire request payload is echoed into the message. The same serializer path produces the wrong text for the other CreatePipe constraint refusals clustered here (log-group ARN length, event-bus endpoint id length, S3 bucket-name length, tag-key length).
Why: a client matching on AWS's array-too-long message, or parsing the element counts out of it, sees an unrecognised string-constraint error, and the error leaks a debug dump of its own request.
Fix: the shared list-length constraint validation used by the CreatePipe/UpdatePipe input validators — a list member must be graded by element count and rendered with the array message, not handed to the string-length check. The open behavioral issue 20261217T085433Z-pipes-createpipe-updatepipe-listpipes-tagresource-validation-diverges-list.md reports this same serializer defect for PlacementStrategies/PlacementConstraints/FilterList; it does not carry the replay key for this fixture step or for the BatchDependsOn member.
Traces: pipes-create-pipe-batch-depends-on-count-bound#task#6, plus pipes-create-pipe-log-group-arn-length-bound#task#10, pipes-create-pipe-tag-key-length-bound#task#8, pipes-ecs-target-placement-strategy-count-bound#task#9, pipes-event-bus-target-endpoint-id-length-bounds#task#2/#task#3/#task#4, pipes-s3-log-destination-bucket-name-length-bound#task#10 in the same cluster.

Cause 2 of 4: CreatePipe's over-long-name refusal uses the generic constraint sentence and omits fieldList.
AWS: Smithy CreatePipe.Name targets PipeName (@length min 1 max 64); CreatePipe models ValidationException (400), whose shape carries both `message` and `fieldList` (a list of ValidationExceptionField {name, message}). A 65-character name is refused with HTTP 400 ValidationException where fieldList is `[{"name": "PipeName", "message": "Invalid length for pipe name. Pipe name should be up to 64 characters."}]` and message is the same content as compact JSON: `{"ValidationErrorFields":[{"Name":"PipeName","Message":"Invalid length for pipe name. Pipe name should be up to 64 characters."}]}` — all of that is fixed text (the 64 is the model's @length max), with no request value interpolated.
Emulator: returns HTTP 400 ValidationException with no fieldList at all and the generic message `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64`.
Why: a client that reads fieldList to tell the user WHICH field it got wrong finds the member missing, and message matching against the service's documented envelope fails.
Fix: CreatePipe's name validation and the pipes ValidationException serializer — the refusal must populate fieldList and render message as the ValidationErrorFields envelope.
Traces: pipes-list-pipes-name-prefix-length-bound#task#11.

Cause 3 of 4: TagResource's validation message is the serialized error BODY, not the message.
AWS: Smithy TagMap keys target TagKey (@length min 1 max 128). An over-long key is refused with HTTP 400 whose message is the plain sentence `1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]` — fixed text as written, with <key>=<value> the offending entry from the request and the two bounds taken from the model's @length.
Emulator: returns the right status and code but sets message to the whole JSON envelope re-encoded, i.e. the literal string `{"message": "1 validation error detected: Value \'{...}\' at \'addedTags\' ..."}` — the sentence is wrapped in a `{"message": ...}` object and escaped, so the body is double-encoded.
Why: every client reads Error.Message as `{"message": "..."}` instead of the sentence AWS sends, so message matching and log output are wrong for every pipes refusal serialized through this path.
Fix: the pipes error serializer for validation errors — the message member must carry the sentence, not a re-serialized body. The same defect is described in the open behavioral issue 20261217T085433Z-pipes-createpipe-updatepipe-listpipes-tagresource-validation-diverges-list.md (its Cause 7), which does not carry this fixture step's replay key.
Traces: pipes-tag-resource-key-length-limit#task#8, #task#9.

Cause 4 of 4: UpdatePipe's DesiredState enum refusal uses the generic constraint sentence.
AWS: Smithy com.amazonaws.pipes#RequestedPipeState enumerates exactly RUNNING and STOPPED, and UpdatePipe.DesiredState targets it. A value outside that set is refused with HTTP 400 ValidationException whose message is the constraint-engine enum form `[instance value ("<value>") not found in enum (possible values: ["RUNNING","STOPPED"])]` — fixed text `[instance value ("`, `") not found in enum (possible values: ["RUNNING","STOPPED"])]`, with <value> the rejected value from the request and the possible-values list taken from the model's enum.
Emulator: returns HTTP 400 ValidationException with `1 validation error detected: Value '<value>' at 'desiredState' failed to satisfy constraint: Member must satisfy enum value set: [RUNNING, STOPPED]`.
Why: the same wrong-dialect problem as Cause 1 — a client matching the service's enum message, or extracting the allowed values from it, does not recognise the emulator's sentence.
Fix: the UpdatePipe input validator's enum check and the shared ValidationException message renderer.
Traces: pipes-update-pipe-desired-state-enum-edges#task#1, #task#2.

## Evidence
Cause 1 — CreatePipe with 21 BatchDependsOn entries: expected $.message '[array is too long: must have at most 20 elements but instance has 21 elements]'; got '[string "[BatchJobDependency(type=SEQUENTIAL), ... x21]" is too long (length: 777, maximum allowed: 20)]' (status 400 and code were correct). Cluster covers 8 CreatePipe constraint refusals.
Cause 2 — CreatePipe with a 65-character name: expected $.fieldList [{'name': 'PipeName', 'message': 'Invalid length for pipe name. Pipe name should be up to 64 characters.'}] and $.message '{"ValidationErrorFields":[{"Name":"PipeName","Message":"Invalid length for pipe name. Pipe name should be up to 64 characters."}]}'; got no fieldList and message "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64".
Cause 3 — TagResource with a 129-character key: expected $.message "1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; got '{"message": "1 validation error detected: Value \\\'{...}\\\' at \\\'addedTags\\\' ..."}' — the sentence wrapped in a JSON object.
Cause 4 — UpdatePipe DesiredState=PAUSED: expected $.message '[instance value ("PAUSED") not found in enum (possible values: ["RUNNING","STOPPED"])]'; got "1 validation error detected: Value 'PAUSED' at 'desiredState' failed to satisfy constraint: Member must satisfy enum value set: [RUNNING, STOPPED]".

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: CreatePipe with a Batch job target whose TargetParameters.BatchJobParameters.DependsOn carries 21 entries; read Error.Message.
3. Cause 2: CreatePipe with a 65-character Name and inspect both Error.Message and the fieldList member of the 400 body.
4. Cause 3: TagResource on an existing pipe with a 129-character tag key and inspect Error.Message.
5. Cause 4: UpdatePipe on an existing pipe with DesiredState='PAUSED' and inspect Error.Message.
6. Re-replay fixture pipes-create-pipe-batch-depends-on-count-bound step task#6 plus every fixture#step in trace_ids.
