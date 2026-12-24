Issue-Source: trace-sweep-divergence
Issue-Trace: bacc-gateway-targets-paging-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bacc-gateway-targets-paging-bounds acc-builtin-browser-and-code-interpreter-inventory
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListGatewayTargets|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListGatewayTargets|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|ListGatewayTargets|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|ListCodeInterpreters|2xx->2xx|$.codeInterpreterSummaries[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 396c96947aa3576486f255fcb90199ecd105118a

# bedrock-agentcore-control: ListGatewayTargets answers 404 for an invalid nextToken, and the ListCodeInterpreters built-in catalog entry diverges

> _Note: this issue was identified against the code base at commit `396c96947aa3576486f255fcb90199ecd105118a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayTargets, ListCodeInterpreters

## Description
Two net-new wire divergences in bedrock-agentcore-control's list/read surface. Both are in the paginated list operations: one misclassifies a malformed pagination token as a missing parent resource, the other serves the wrong representation for the AWS-managed built-in code interpreter. 2 causes, both must be closed.

Cause 1 of 2: ListGatewayTargets rejects an invalid/expired nextToken with 404 ResourceNotFoundException instead of 400 ValidationException.
AWS: Smithy: ListGatewayTargets is GET /gateways/{gatewayIdentifier}/targets/ with @paginated {inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: items}; input member nextToken targets TargetNextToken with @length(min 1, max 2048) and @pattern "^\\S*$"; modeled errors include ValidationException (httpError 400) and ResourceNotFoundException (httpError 404). The recorded response for a syntactically acceptable but semantically unusable continuation token is HTTP 400 with x-amzn-errortype ValidationException and message "The nextToken value that you provided is invalid or has expired. Get a new nextToken value and retry your request with it." That message is entirely fixed text for this error class — it interpolates nothing from the request or from state. ResourceNotFoundException is reserved for the case where the gatewayIdentifier on the path names no gateway; an existing gateway with a bad continuation token is a request-validation fault, not a missing resource.
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and message "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier." — i.e. it reports the gateway named on the path as absent even though that gateway exists and earlier steps of the same fixture paged its targets successfully. The status, the error code and the message are all wrong.
Why: a client walking pages cannot distinguish "your cursor is stale, start a fresh listing" from "the gateway is gone". AWS SDK retry/error handling treats ResourceNotFoundException as terminal for the resource, so a paginator that hits an expired cursor will report the gateway as deleted and abort the whole traversal (or delete its local record of it) instead of restarting the listing with a new token, which is the documented recovery the real message instructs.
Fix: the ListGatewayTargets handler's pagination-token decoding/validation — an undecodable or stale continuation token must be raised as ValidationException(400) by the operation's input validation before, and independently of, the gatewayIdentifier state lookup; the lookup must not be reached (or must not be blamed) for a token fault.
Traces: bacc-gateway-targets-paging-bounds#task#4.

Cause 2 of 2: the AWS-managed built-in code interpreter summary returned by ListCodeInterpreters has the wrong name and omits its description.
AWS: Smithy: ListCodeInterpreters output member codeInterpreterSummaries (required) is a list of CodeInterpreterSummary; CodeInterpreterSummary has required codeInterpreterId, codeInterpreterArn and status, plus optional name (SandboxName) and description (Description, @length 1..4096, @sensitive) and the timestamps createdAt (required)/lastUpdatedAt. The model does not state the content of the AWS-owned built-in entry, so: recorded behavior only. The recording shows the built-in sandbox served as codeInterpreterId "aws.codeinterpreter.v1" with an aws-owned ARN (account segment "aws"), a human-readable display name and a description describing the built-in sandbox, status READY, and no createdAt/lastUpdatedAt members at all — the AWS-managed built-in is presented as a catalog entry rather than a customer-created sandbox, so it carries prose metadata and no lifecycle timestamps.
Emulator: serves the same id/ARN/status, but sets name to the id with its separators rewritten (the machine-form "aws_codeinterpreter_v1") instead of the display name, emits no description member at all, and additionally emits createdAt and lastUpdatedAt timestamps that the built-in entry does not carry in the recording.
Why: the built-in sandbox is the one code interpreter every account has without creating anything, so it is what a console, catalog UI or "pick a sandbox" flow renders first. A client that shows name/description gets an internal identifier and a blank description instead of the catalog copy, and a client that keys the built-in apart from customer sandboxes by the absence of lifecycle timestamps mis-sorts it as a created resource.
Fix: the state/seed that materializes the AWS-managed built-in code interpreter and the ListCodeInterpreters serializer that projects it into CodeInterpreterSummary — the built-in's name and description must be its own catalog strings rather than derived from its id, and its summary projection must not synthesize lifecycle timestamps.
Traces: acc-builtin-browser-and-code-interpreter-inventory#task#2.

Neither cause is covered by an open issue: the open bedrock-agentcore (runtime) issues 20261221T142207Z-bedrock-agentcore-8-net-new-browser-code-interpreter.md and 20261027T162759Z-bedrock-agentcore-cloudwatch-agentcore-code-interpreter-sessions-publish-no-aws-bedrock.md concern code-interpreter session runtime and CloudWatch metrics on a different service, not the bedrock-agentcore-control catalog listing, and no open issue names ListGatewayTargets.

## Evidence
Cause 1 — fixture bacc-gateway-targets-paging-bounds, step task#4, operation ListGatewayTargets:
  expected status 400, actual status 404
  $.message: expected 'The nextToken value that you provided is invalid or has expired. Get a new nextToken value and retry your request with it.', got "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier."
  $headers.x-amzn-errortype: expected a ValidationException-shaped error ('<shaped-not-asserted>'), got 'ResourceNotFoundException'
  Fixed vs variable: the expected message is 100% fixed text for this error class; nothing in it comes from the request or from emulator state.

Cause 2 — fixture acc-builtin-browser-and-code-interpreter-inventory, step task#2, operation ListCodeInterpreters (status 200 both sides):
  $.codeInterpreterSummaries[0] expected:
    {'codeInterpreterArn': 'arn:aws:bedrock-agentcore:<region>:aws:code-interpreter/aws.codeinterpreter.v1',
     'codeInterpreterId': 'aws.codeinterpreter.v1',
     'name': 'AgentCore Code Interpreter',
     'description': 'AWS built-in code interpreter sandbox for secure code execution',
     'status': 'READY'}
  $.codeInterpreterSummaries[0] actual:
    {'codeInterpreterId': 'aws.codeinterpreter.v1',
     'codeInterpreterArn': 'arn:aws:bedrock-agentcore:<region>:aws:code-interpreter/aws.codeinterpreter.v1',
     'name': 'aws_codeinterpreter_v1',
     'status': 'READY',
     'createdAt': <timestamp>, 'lastUpdatedAt': <timestamp>}
  Diverging members: name (wrong value), description (absent), createdAt/lastUpdatedAt (present where the recording has none). The id, ARN and status agree. The timestamp values themselves are per-run and are not the requirement; their presence on the built-in entry is.

## Steps to Reproduce
Cause 1 (ListGatewayTargets, fixture bacc-gateway-targets-paging-bounds step task#4):
1. Create a gateway and several gateway targets under it so the listing is pageable.
2. GET /gateways/{gatewayIdentifier}/targets/?maxResults=<n>&nextToken=<a syntactically valid (non-empty, no whitespace, <=2048 chars) but unusable/expired continuation token> against the existing gateway.
3. Observe HTTP 404 with x-amzn-errortype: ResourceNotFoundException and the message "Failed to retrieve gateway because it doesn't exist...". AWS answers HTTP 400 with ValidationException and "The nextToken value that you provided is invalid or has expired. Get a new nextToken value and retry your request with it."
4. Confirm the gateway does exist by repeating the call without nextToken — it lists targets 200.

Cause 2 (ListCodeInterpreters, fixture acc-builtin-browser-and-code-interpreter-inventory step task#2):
1. With no customer code interpreters created, POST /code-interpreters (ListCodeInterpreters) to enumerate the built-in inventory.
2. Inspect codeInterpreterSummaries[0], the AWS-managed entry aws.codeinterpreter.v1.
3. Observe name 'aws_codeinterpreter_v1', no description member, and createdAt/lastUpdatedAt present. AWS returns the display name 'AgentCore Code Interpreter', the description 'AWS built-in code interpreter sandbox for secure code execution', and no lifecycle timestamps on the built-in entry.
