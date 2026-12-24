Issue-Source: trace-sweep-divergence
Issue-Trace: datasync-list-task-executions-page-token-refusals
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datasync-list-task-executions-page-token-refusals
Issue-Shape-Id: com.amazonaws.datasync#FmrsService
Issue-Key: datasync|ListTaskExecutions|4xx->4xx|$.__type
Issue-Key: datasync|ListTaskExecutions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.datasync#FmrsService
Issue-Trace-Services: com.amazonaws.datasync#FmrsService
Issue-Commit: 8628b5353ec2d7614ee19799ddf4446edcda75b8

# DataSync ListTaskExecutions pagination-token refusals use the wrong error shape and leak regex anchors into the validation message (2 causes)

> _Note: this issue was identified against the code base at commit `8628b5353ec2d7614ee19799ddf4446edcda75b8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTaskExecutions

## Description
Both ways of handing ListTaskExecutions a bad NextToken produce the right HTTP status but the wrong error payload. This issue bundles 2 causes; both must be closed.

Cause 1 of 2 — a NextToken that is syntactically legal but was not issued by the service (fixture datasync-list-task-executions-page-token-refusals, step task#2).
AWS: Smithy: ListTaskExecutions.NextToken targets NextToken with @length min 0 max 65535 and @pattern ^[a-zA-Z0-9=_-]+$; the operation's modeled errors are InternalException (500) and InvalidRequestException (400). Recorded behavior shows AWS does NOT treat an unissued-but-well-formed token as an InvalidRequestException: it answers HTTP 400 with __type 'ValidationException' and the message "Pagination token exception in operation '<OperationName>': invalid payload wrapping schema <n>". Fixed text: "Pagination token exception in operation '" ... "': invalid payload wrapping schema " followed by the schema number the service decodes out of the supplied token; the variable parts are the operation name of the call and that decoded number. (The token decoding rule is recorded behavior only — the model says nothing about token internals.)
Emulator: HTTP 400 with __type 'InvalidRequestException' and the hand-written message "NextToken is not a token this service issued." — neither the recorded error type nor the recorded message text.
Why: a client that catches ValidationException around pagination (the usual way SDK paginators distinguish a stale/foreign continuation token from a transient service fault) never sees it; InvalidRequestException is instead interpreted as a bad request to the operation as a whole, and the emulator's prose message carries none of the operation/schema detail a caller logs when diagnosing a token mismatch across regions or accounts.
Fix: ListTaskExecutions' pagination-token handler and the error serializer it calls — the refusal must be emitted as ValidationException with AWS's pagination-token message template.
Traces: datasync-list-task-executions-page-token-refusals#task#2.

Cause 2 of 2 — a NextToken that violates the modeled pattern (fixture datasync-list-task-executions-page-token-refusals, step task#3).
AWS: Smithy: NextToken @pattern ^[a-zA-Z0-9=_-]+$. Recorded response is HTTP 400, __type 'ValidationException', message "1 validation error detected: Value '<value>' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9=_-]+". The fixed text is the standard constraint-violation template; the variable parts are the rejected value (from the request), the member name in lowerCamel wire form ('nextToken'), and the pattern — and AWS renders the pattern with the leading ^ and trailing $ STRIPPED from the model's trait.
Emulator: status and __type match, but the message renders the pattern verbatim from the model including the anchors: "... Member must satisfy regular expression pattern: ^[a-zA-Z0-9=_-]+$".
Why: the validation message is part of the contract; tests and support tooling that assert on, parse, or diff the rendered pattern see a string AWS never emits, and a caller copying the pattern out of the message to pre-validate its own tokens gets an anchored regex where AWS reports the bare character class.
Fix: the shared constraint-violation message formatter (pattern rendering) used by the request validator — strip the anchor characters when interpolating a @pattern trait into the message.
Traces: datasync-list-task-executions-page-token-refusals#task#3.

Not covered by any open issue: no open DataSync issue addresses ListTaskExecutions pagination tokens or the constraint-message formatter.

## Evidence
Fixture datasync-list-task-executions-page-token-refusals, step task#2 (ListTaskExecutions, expected 400 / actual 400):
  expected $.__type = 'ValidationException'; actual 'InvalidRequestException'
  expected $.message = "Pagination token exception in operation 'ListTaskExecutions': invalid payload wrapping schema 29545"; actual 'NextToken is not a token this service issued.'

Fixture datasync-list-task-executions-page-token-refusals, step task#3 (ListTaskExecutions, expected 400 / actual 400):
  expected $.message = "1 validation error detected: Value 'not/a+valid*token' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9=_-]+"
  actual   $.message = "1 validation error detected: Value 'not/a+valid*token' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9=_-]+$"
  (status 400 and __type ValidationException already agree; the sole divergence is the ^...$ anchors in the rendered pattern.)

Model grounding (services/service-com-amazonaws-datasync-fmrsservice/smithy-model/com-amazonaws-datasync-fmrsservice.json): ListTaskExecutions input NextToken @length 0..65535, @pattern ^[a-zA-Z0-9=_-]+$; paginated(inputToken=NextToken, outputToken=NextToken, items=TaskExecutions, pageSize=MaxResults); errors = [InternalException(500), InvalidRequestException(400)].

'29545' and 'not/a+valid*token' are this recording's variable fills (schema number decoded from the supplied token, and the rejected value from the request), not literal requirements.

## Steps to Reproduce
1. Boot the emulator and point a DataSync client at it; create a task so ListTaskExecutions has something to page.
2. Call ListTaskExecutions with a NextToken that matches ^[a-zA-Z0-9=_-]+$ but was not issued by this service. Expect HTTP 400 with __type 'ValidationException' and message "Pagination token exception in operation 'ListTaskExecutions': invalid payload wrapping schema <n>"; observe __type 'InvalidRequestException' and message 'NextToken is not a token this service issued.'
3. Call ListTaskExecutions with NextToken = 'not/a+valid*token'. Expect message "1 validation error detected: Value 'not/a+valid*token' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9=_-]+"; observe the same message with the pattern rendered as ^[a-zA-Z0-9=_-]+$.
4. Equivalent: replay fixture datasync-list-task-executions-page-token-refusals (steps task#2 and task#3).
