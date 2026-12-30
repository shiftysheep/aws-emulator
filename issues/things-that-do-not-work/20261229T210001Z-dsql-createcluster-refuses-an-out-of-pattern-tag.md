Issue-Source: trace-sweep-divergence
Issue-Trace: dsql-create-cluster-tag-key-character-pattern
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dsql-create-cluster-tag-key-character-pattern
Issue-Shape-Id: com.amazonaws.dsql#DSQL
Issue-Key: dsql|CreateCluster|4xx->4xx|$.message
Issue-Key: dsql|CreateCluster|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.dsql#DSQL
Issue-Trace-Services: com.amazonaws.dsql#DSQL
Issue-Commit: cc19d8fa9a2827690eaf3f2abea38cc5830949f6

# dsql CreateCluster refuses an out-of-pattern tag key with an unmodeled BadRequestException instead of ValidationException's constraint-violation message

> _Note: this issue was identified against the code base at commit `cc19d8fa9a2827690eaf3f2abea38cc5830949f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: CreateCluster — a `tags` map whose KEY carries a character outside the tag character set is refused with an error code the service does not model and a sentence Aurora DSQL does not emit for that class.

AWS: Smithy (services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json; smithy_query query="operation" operation="CreateCluster" and query="shape" shape="TagMap,TagKey,TagValue,ValidationException"): POST /cluster takes `tags` targeting `TagMap` (@length min 0 max 200) whose key targets `TagKey` (@length min 1 max 128, @pattern `^[a-zA-Z0-9_.:/=+\-@ ]*$`) and whose value targets `TagValue` (@length min 0 max 256, same @pattern). The operation's modelled client errors are ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ValidationException(400), AccessDeniedException(403), ThrottlingException(429) — there is no `BadRequestException` anywhere in the service's model, so no error code of that name is reachable on this operation. A key violating the key constraints is a boundary constraint violation, and the recorded response shows it answered as HTTP 400 with a modelled error shape (the recorded `x-amzn-errortype` is the modelled shape, i.e. ValidationException) carrying the standard constraint-violation report: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]". Fixed text of that message: the "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Map keys must satisfy constraint: [...]" frame and each bracketed clause's wording ("Member must have length less than or equal to <max>", "Member must have length greater than or equal to <min>", "Member must satisfy regular expression pattern: <pattern>"). Variable parts, all taken from the request and the MODEL and not from any one recording: the violation count, the member path (`tags`), and the bound/pattern values the key's shape declares (128, 1, `[a-zA-Z0-9_.:/=+\-@ ]*`).

Emulator: answers HTTP 400 (status agrees) but with `x-amzn-errortype: BadRequestException` — an error code this service does not model — and the body message "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @", an emulator-authored fixed sentence that names neither the failing member nor any of the modelled constraints. This is deliberate in the code: `crate::state::validate_tag_character_set` returns `crate::scaffolded::Scaffolded::bad_request(TAG_CHARACTER_SET_MESSAGE)`, built on the module-local `BAD_REQUEST_CODE = "BadRequestException"` / `BAD_REQUEST_STATUS = 400`, and CreateCluster applies that check with `?` ahead of the modelled `validate_tag_keys` refusal, so the character-set branch short-circuits before any ValidationException can be produced.

Why: an SDK client maps a response by its `x-amzn-errortype`. `BadRequestException` is not in the dsql model, so a client catching `ValidationException` (or `botocore`'s `Dsql.Client.exceptions.ValidationException`) does not catch this refusal at all — it surfaces as a generic/unmodelled client error, so retry classification, `except` blocks and error-code assertions written against the real service all take the wrong branch. On top of that, a caller shown the message learns neither which member failed nor what the allowed key length and pattern are, which is exactly what AWS's constraint report tells them.

Fix: the tag character-set check in the dsql state module must stop producing a frontend `BadRequestException` for a tag key or value that violates `TagKey`/`TagValue`'s modelled `@length`/`@pattern`. That class belongs to the boundary constraint walk: let the walk (or a renderer that words it identically) report it as the modelled ValidationException with the "N validation error(s) detected: Value at '<member>' failed to satisfy constraint: Map keys must satisfy constraint: [...]" message built from the member path and the key shape's declared bounds and pattern, and remove the short-circuit in CreateCluster's handler so the modelled error path is reachable. The HTTP status (400) is already correct.

Traces: fixture dsql-create-cluster-tag-key-character-pattern, step task#1 (verdict mismatch; diverging keys `$.message` and `$headers.x-amzn-errortype`). File citations: services/service-com-amazonaws-dsql-dsql/src/state.rs lines 3008-3064 (`TAG_CHARACTER_SET_MESSAGE`, `BAD_REQUEST_CODE`/`BAD_REQUEST_STATUS`, `is_within_the_tag_character_set`, `validate_tag_character_set`); services/service-com-amazonaws-dsql-dsql/src/ops/create_cluster.rs lines 339-360 (the `validate_tag_character_set(...)?` call that precedes the modelled `validate_tag_keys` refusal).

Related open issues, none of which cover this failure (it is not marked owned or stubbed in the replay report): 20261229T194040Z-dsql-2-net-new-causes-createcluster-s-witness.md and 20261029T185208Z-dsql-putclusterpolicy-s-lockout-safety-refusal-carries-the.md report emulator-authored messages on OTHER dsql refusals (witness Region, duplicate metricGroups, PutClusterPolicy lockout) and none of them touches the tag character-set path or the unmodelled error code.

## Evidence
Fixture dsql-create-cluster-tag-key-character-pattern, step task#1, operation CreateCluster, verdict mismatch.

Status: expected 400, actual 400 — agrees.

$.message: value_mismatch
  Expected (recorded AWS): "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]"
  Actual (emulator):      "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @"

$headers.x-amzn-errortype: shape_mismatch
  Expected: a MODELLED error shape (reported as '<shaped-not-asserted>' — the dsql model's 400 client error for this operation is ValidationException)
  Actual:   'BadRequestException' — a code that appears nowhere in com.amazonaws.dsql's model.

Model backing the expectation (smithy_query on services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json):
  CreateCluster errors: ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ValidationException(400), AccessDeniedException(403), InternalServerException(500), ThrottlingException(429)
  TagMap: @length min 0 max 200; key -> TagKey @length min 1 max 128 @pattern ^[a-zA-Z0-9_.:/=+\-@ ]*$; value -> TagValue @length min 0 max 256, same pattern

Emulator source confirming the behaviour is intentional rather than incidental: services/service-com-amazonaws-dsql-dsql/src/state.rs:3031-3033 defines `pub const BAD_REQUEST_CODE: &str = "BadRequestException"` / `BAD_REQUEST_STATUS: u16 = 400` as "not a modelled shape", and :3052-3064 `validate_tag_character_set` returns `Scaffolded::bad_request(TAG_CHARACTER_SET_MESSAGE)`.

## Steps to Reproduce
1. Point an AWS DSQL client at the emulator.
2. Call CreateCluster with a `tags` map whose KEY contains a character outside `^[a-zA-Z0-9_.:/=+\-@ ]*$` (for example a key containing '#' or '%'), e.g. tags={"bad#key": "v"}.
3. Observe the response: HTTP 400 (correct) but header x-amzn-errortype: BadRequestException and body message "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @".
   Expected: HTTP 400 with the modelled ValidationException error code and the message "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\-@ ]*]".
4. Note that a client-side `except client.exceptions.ValidationException` does NOT catch the emulator's refusal, because BadRequestException is not a modelled dsql error.
5. Re-replay wire fixture dsql-create-cluster-tag-key-character-pattern, step task#1, to confirm the fix.
