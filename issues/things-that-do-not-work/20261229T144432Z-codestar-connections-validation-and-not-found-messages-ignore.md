Issue-Source: trace-sweep-divergence
Issue-Trace: codestar-connections-delete-connection-arn-account-field-pattern
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codestar-connections-delete-connection-arn-account-field-pattern codestar-connections-delete-connection-arn-length codestar-connections-list-connections-next-token-length codestar-connections-list-connections-next-token-pattern codestar-connections-repository-sync-status-branch-pattern
Issue-Shape-Id: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Key: codestar-connections|DeleteConnection|4xx->4xx|$.message
Issue-Key: codestar-connections|DeleteConnection|4xx->4xx|$.Message
Issue-Key: codestar-connections|GetConnection|4xx->4xx|$.Message
Issue-Key: codestar-connections|ListConnections|4xx->4xx|$.message
Issue-Key: codestar-connections|GetRepositorySyncStatus|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Trace-Services: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# codestar-connections validation and not-found messages ignore AWS templates on connection, token and enum paths

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnection

## Description
Five codestar-connections refusal paths answer with the right HTTP status and the right error code but an error MESSAGE the emulator authored itself instead of the message AWS words for that error class. Only the message member ($.message for the Coral ValidationException envelope, $.Message for the modeled service exceptions) diverges in each case. This bundle has FIVE causes; all five must be fixed.

Cause 1 of 5 - DeleteConnection validation message quotes the wrong ConnectionArn regex (fixture codestar-connections-delete-connection-arn-account-field-pattern, step task#2; same cluster also covers codestar-connections-delete-connection-arn-length#task#5).
AWS: a ConnectionArn whose account field is not 12 digits is refused with HTTP 400 and the Coral envelope __type com.amazon.coral.validate#ValidationException. Smithy: DeleteConnection.ConnectionArn is required, target ConnectionArn @length 0..256, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$. The regex the LIVE service reports in the message is stricter than the public model's and is recorded behavior only: the recorded response reads "1 validation error detected: Value '<connectionArn>' at 'connectionArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[\w]+)*:(codestar-connections|codeconnections):[a-z0-9\-]+:[0-9]{12}:connection\/[\w\-]+". Fixed text: the whole template plus that pattern literal, rendered unanchored (no leading ^ / trailing $). Variable parts: the rejected value, taken verbatim from the request, and the member name 'connectionArn' in lowerCamel.
Emulator: HTTP 400 and the same envelope and member name (status, code and member all match), but it substitutes the public model's generic ARN pattern into the message: "... Member must satisfy regular expression pattern: ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$".
Why: a client that reads the reported pattern to learn WHY its ARN was rejected is told any ARN of any service with a 12-digit account is acceptable, when the service in fact only accepts a codestar-connections/codeconnections connection ARN; tests that assert the documented pattern text never match.
Fix: the ConnectionArn validation in the codestar-connections crate (the shared ARN validator that feeds the ValidationException message) - carry a service-specific connection-ARN pattern literal for the message instead of echoing the generic modeled pattern.
Traces: codestar-connections-delete-connection-arn-account-field-pattern#task#2, codestar-connections-delete-connection-arn-length#task#5.

Cause 2 of 5 - DeleteConnection not-found message drops AWS's template and the ARN (fixture codestar-connections-delete-connection-arn-account-field-pattern, step task#3; same cluster also covers codestar-connections-delete-connection-arn-length#task#4).
AWS: DeleteConnection on a well-formed ConnectionArn that names no connection is refused with ResourceNotFoundException (Smithy: DeleteConnection errors = ResourceNotFoundException, httpError 404, doc 'Resource not found. Verify the connection resource ARN and try again.', single Message member of ErrorMessage @length max 600). The recorded response's Message is 'Connection with ARN <connectionArn> was not found'. Fixed text: 'Connection with ARN ' and ' was not found'. Variable part: <connectionArn> only, copied verbatim from the request.
Emulator: same status and same error code, but Message 'No connection exists with the ARN' - emulator-authored prose that also OMITS the ARN entirely, so the message does not say which connection was missing.
Why: a client that logs or surfaces the not-found message loses the identifying ARN, and anything matching AWS's template cannot match.
Fix: the DeleteConnection handler's lookup-miss path in the codestar-connections crate (the place constructing the ResourceNotFoundException Message) - emit AWS's template with the request's ARN interpolated.
Traces: codestar-connections-delete-connection-arn-account-field-pattern#task#3, codestar-connections-delete-connection-arn-length#task#4.

Cause 3 of 5 - GetConnection not-found message has the same defect (fixture codestar-connections-delete-connection-arn-account-field-pattern, step task#5; same cluster also covers codestar-connections-delete-connection-arn-length#task#3).
AWS: GetConnection on an ARN naming no connection answers ResourceNotFoundException (Smithy: GetConnection errors = ResourceNotFoundException httpError 404, ResourceUnavailableException httpError 400). The recorded Message uses the same template as DeleteConnection: 'Connection with ARN <connectionArn> was not found', with the ARN as the only variable part.
Emulator: same status and code, Message 'No connection exists with the ARN' - again emulator prose with no ARN.
Why: identical to cause 2, on the read path; a client cannot distinguish which connection the lookup missed.
Fix: the GetConnection handler's lookup-miss path in the codestar-connections crate. Causes 2 and 3 most likely share one formatter; both steps must pass.
Traces: codestar-connections-delete-connection-arn-account-field-pattern#task#5, codestar-connections-delete-connection-arn-length#task#3.

Cause 4 of 5 - ListConnections reports an unusable NextToken as a Coral length/pattern violation and echoes the token, instead of AWS's invalid-token message (fixture codestar-connections-list-connections-next-token-length, step task#6; same cluster also covers codestar-connections-list-connections-next-token-length#task#7 and codestar-connections-list-connections-next-token-pattern#task#6).
AWS: a NextToken the service cannot interpret - whether it is over-long or malformed - is refused with HTTP 400 and the message 'The provided token is not valid. Make sure the value is a valid token.' That whole string is fixed text: there are NO variable parts and the submitted token is NOT echoed. Smithy: ListConnections.NextToken targets NextToken @length 1..1024, pattern ^.*$, and ListConnections's only modeled error is ResourceNotFoundException - the invalid-token refusal is recorded behavior only.
Emulator: HTTP 400 (status matches) but with the generic constraint message "1 validation error detected: Value '<token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024", i.e. it applies the modeled @length bound as a request-validation error and interpolates the entire submitted token (2048 bytes in the recording) into the message. The pattern fixture in the same cluster shows the same substitution for a token that fails the pattern.
Why: a client paging a listing gets a validation error naming a member it did not author (the token comes from the service's own previous page), cannot match the documented invalid-token text to decide to restart pagination, and has an arbitrarily large opaque token reflected back in its logs.
Fix: the ListConnections handler's pagination-token decode path in the codestar-connections crate - treat any token that does not decode as an invalid-token refusal with AWS's fixed message, ahead of (and instead of) generic NextToken length/pattern validation.
Traces: codestar-connections-list-connections-next-token-length#task#6, codestar-connections-list-connections-next-token-length#task#7, codestar-connections-list-connections-next-token-pattern#task#6.

Cause 5 of 5 - the enum-constraint clause of the validation message is worded differently from AWS (fixture codestar-connections-repository-sync-status-branch-pattern, step task#1).
AWS: an unmodeled SyncType value is refused with HTTP 400 ValidationException reading "1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<enum values, comma separated>]". Smithy: GetRepositorySyncStatus.SyncType is required and targets SyncConfigurationType, an enum whose only value is CFN_STACK_SYNC; GetRepositorySyncStatus errors include InvalidInputException httpError 400. Fixed text: 'failed to satisfy constraint: Member must satisfy enum value set: ['. Variable parts: the rejected value and member name from the request and the enum's value list from the model.
Emulator: same status, same code, same member, same value list, but renders the clause as 'Member must satisfy constraint: ... Member must be one of: [CFN_STACK_SYNC]' - 'Member must be one of' is not AWS's wording for an enum constraint.
Why: this clause is generated for EVERY enum member of the service, so any client asserting on, or parsing, AWS's constraint vocabulary mismatches on every enum rejection, not just this operation.
Fix: the shared Coral validation-message renderer in the codestar-connections crate - the enum-constraint clause must read 'Member must satisfy enum value set: [...]'.
Traces: codestar-connections-repository-sync-status-branch-pattern#task#1.

Related open issue that does NOT cover these: '20261029T175651Z-codestar-connections-error-messages-diverge-from-aws-wording.md' bundles the DeleteHost dependency, GetRepositoryLink uuid-casing and CreateRepositoryLink invalid-connection messages - a different set of operations and steps; none of the five causes above is among its replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 144 steps, 131 passed, 13 mismatched, score 91.0%.

Cause 1 - codestar-connections-delete-connection-arn-account-field-pattern#task#2 (cluster also: codestar-connections-delete-connection-arn-length#task#5), DeleteConnection, expected 400 / actual 400, $.message value_mismatch:
  expected: "1 validation error detected: Value 'arn:aws:codestar-connections:us-west-2:12345678901:connection/00000000-0000-0000-0000-000000000000' at 'connectionArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[\w]+)*:(codestar-connections|codeconnections):[a-z0-9\-]+:[0-9]{12}:connection\/[\w\-]+"
  actual:   "1 validation error detected: Value 'arn:aws:codestar-connections:us-west-2:12345678901:connection/00000000-0000-0000-0000-000000000000' at 'connectionArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$"
  Diverging part: the pattern literal only. The ARN shown is the recording's value filling the template.

Cause 2 - codestar-connections-delete-connection-arn-account-field-pattern#task#3 (cluster also: codestar-connections-delete-connection-arn-length#task#4), DeleteConnection, expected 400 / actual 400, $.Message value_mismatch:
  expected: 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/00000000-0000-0000-0000-000000000000 was not found'
  actual:   'No connection exists with the ARN'

Cause 3 - codestar-connections-delete-connection-arn-account-field-pattern#task#5 (cluster also: codestar-connections-delete-connection-arn-length#task#3), GetConnection, expected 400 / actual 400, $.Message value_mismatch:
  expected: 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/fb81c832-b330-4ee6-8e42-000000000000 was not found'
  actual:   'No connection exists with the ARN'

Cause 4 - codestar-connections-list-connections-next-token-length#task#6 (cluster also: ...#task#7 and codestar-connections-list-connections-next-token-pattern#task#6), ListConnections, expected 400 / actual 400, $.message value_mismatch:
  expected: 'The provided token is not valid. Make sure the value is a valid token.'
  actual:   "1 validation error detected: Value 'AAAA... [2048 bytes]' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024"

Cause 5 - codestar-connections-repository-sync-status-branch-pattern#task#1, GetRepositorySyncStatus, expected 400 / actual 400, $.message value_mismatch:
  expected: "1 validation error detected: Value 'NOT_A_SYNC_TYPE' at 'syncType' failed to satisfy constraint: Member must satisfy enum value set: [CFN_STACK_SYNC]"
  actual:   "1 validation error detected: Value 'NOT_A_SYNC_TYPE' at 'syncType' failed to satisfy constraint: Member must be one of: [CFN_STACK_SYNC]"

Model references used (smithy_query on services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/smithy-model/com-amazonaws-codestarconnections-codestar-connections-20191201.json): DeleteConnection (ConnectionArn required, errors ResourceNotFoundException 404); GetConnection (errors ResourceNotFoundException 404, ResourceUnavailableException 400); ListConnections (NextToken @length 1..1024 pattern ^.*$, paginated inputToken/outputToken NextToken); GetRepositorySyncStatus (SyncType required -> SyncConfigurationType enum values [CFN_STACK_SYNC], errors incl. InvalidInputException 400); shapes ConnectionArn (@length 0..256, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$), ResourceNotFoundException/InvalidInputException (single Message member, ErrorMessage @length max 600).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay codestar-connections-delete-connection-arn-account-field-pattern to task#2 - call DeleteConnection with a ConnectionArn whose account field is not 12 digits. Assert the 400 ValidationException message reports the service's connection-ARN pattern, not the generic modeled ARN pattern.
3. Cause 2: continue that fixture to task#3 - call DeleteConnection with a well-formed ConnectionArn naming no connection. Assert Message == 'Connection with ARN <connectionArn> was not found' with the request's ARN interpolated.
4. Cause 3: continue to task#5 - call GetConnection with a well-formed ConnectionArn naming no connection. Assert the same template.
5. Cause 4: replay codestar-connections-list-connections-next-token-length to task#6 and task#7, and codestar-connections-list-connections-next-token-pattern to task#6 - call ListConnections with an over-long and with a malformed NextToken. Assert HTTP 400 with the exact message 'The provided token is not valid. Make sure the value is a valid token.' and that the token is not echoed.
6. Cause 5: replay codestar-connections-repository-sync-status-branch-pattern to task#1 - call GetRepositorySyncStatus with SyncType='NOT_A_SYNC_TYPE'. Assert the constraint clause reads 'Member must satisfy enum value set: [CFN_STACK_SYNC]'.
7. All five steps must pass with only ARNs, ids, values and member names filled from the request and the emulator's state.
