Issue-Source: trace-sweep-divergence
Issue-Trace: nova-act-list-acts-next-token-pattern
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: nova-act-list-acts-next-token-pattern
Issue-Shape-Id: com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Key: nova-act|ListActs|4xx->4xx|$.message
Issue-Key: nova-act|ListActs|4xx->4xx|$.resourceId
Issue-Key: nova-act|ListActs|4xx->4xx|$.resourceType
Issue-Key: nova-act|ListActs|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: nova-act|ListActs|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Trace-Services: com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Commit: 045551c497210c2ed01f2e8456755b1948582a8e

# nova-act ListActs validates nextToken provenance before resolving the workflow definition

> _Note: this issue was identified against the code base at commit `045551c497210c2ed01f2e8456755b1948582a8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActs

## Description
Cause 1 of 1: ListActs against a workflow definition that does not exist, carrying a nextToken the emulator does not recognise.
AWS: Smithy model services/service-com-amazonaws-novaact-amazonnovaagentsdataplane - ListActs is POST /workflow-definitions/{workflowDefinitionName}/acts, paginated (inputToken/outputToken nextToken, pageSize maxResults, items actSummaries); its nextToken member targets NextToken with only @length min 1 max 2048 and @pattern "^\\S*$" - i.e. the ONLY modeled validation on the token is that it is a non-empty string with no whitespace. There is no modeled notion of a token being "issued for" a particular sort order. AWS resolves the path-bound resource first: for a workflowDefinitionName that does not exist it returns the modeled ResourceNotFoundException (errorKind client, httpError 404), whose required members are message, resourceId and resourceType. The recorded AWS response is HTTP 404 with $.message "Workflow definition not found" (fixed text for this error class), $.resourceType "workflow-definition" (the fixed resource-type token for this resource) and $.resourceId the ARN of the requested definition, arn:aws:nova-act:<region>:<accountId>:workflow-definition/<workflowDefinitionName> - the region, account id and definition name are taken from the request and the emulator's own identity, not from the recording.
Emulator: returns HTTP 400 with x-amzn-errortype ValidationException and $.message "nextToken is not a token ListActs issued for a Ascending listing" - an error class and a message AWS does not emit for this request at all (and whose wording, with its ungrammatical "a Ascending", has no counterpart in the model or the recording). The required ResourceNotFoundException members resourceId and resourceType are absent from the body. So the emulator checks whether it minted the pagination token - and against which sortOrder - before it checks that the workflow definition in the URI exists, and reports a syntactically valid token as invalid input.
Why: a client paginating ListActs cannot distinguish a deleted/mistyped workflow definition from bad input. Error-class handling inverts: ResourceNotFoundException is a 404 a caller handles by recreating or re-resolving the resource, while ValidationException is a non-retryable 400 a caller handles by rejecting its own request. SDK retry/error classification, and any code reading resourceId/resourceType to report which resource vanished, break - resourceId and resourceType are required members and simply are not there. Hypothesis: the handler validates and decodes the pagination token at the top of the handler, before the workflowDefinitionName lookup, and treats any token it did not mint for the current sortOrder as a validation failure rather than ignoring provenance.
Fix: the ListActs handler - move the workflowDefinitionName existence check ahead of pagination-token handling so a missing definition raises ResourceNotFoundException (404) with message/resourceId/resourceType populated, and restrict nextToken input validation to the modeled @length and @pattern constraints instead of asserting which sort order the token was issued for.
Traces: nova-act-list-acts-next-token-pattern#task#2.

## Evidence
Fixture nova-act-list-acts-next-token-pattern, step task#2, operation ListActs. Expected status 404, actual status 400.
  status: expected 404, got 400
  $.message: expected "Workflow definition not found", got "nextToken is not a token ListActs issued for a Ascending listing"
  $.resourceId: missing - expected the requested definition's ARN (recorded as arn:aws:nova-act:us-east-1:000000000000:workflow-definition/sim2real-probe-nact-de960d69; region/account/name are request- and environment-derived), got None
  $.resourceType: missing - expected "workflow-definition", got None
  $headers.x-amzn-errortype: expected the ResourceNotFoundException shape, got "ValidationException"
  Divergence key: service=nova-act|ListActs|status=404->400|keys=$.message,$.resourceId,$.resourceType,$headers.x-amzn-errortype,status (affected_count 1)

Model grounding: ListActs.nextToken -> NextToken, @length min 1 max 2048, @pattern "^\\S*$"; ListActs errors include ResourceNotFoundException (httpError 404) and ValidationException (httpError 400); ResourceNotFoundException requires message, resourceId and resourceType.

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay trace set simparity-wire-aws-v1.
2. Replay fixture nova-act-list-acts-next-token-pattern step task#2 - POST /workflow-definitions/{workflowDefinitionName}/acts for a workflowDefinitionName that was never created, with a nextToken query parameter that satisfies the modeled constraints (non-empty, no whitespace, <= 2048 chars) but was not minted by this emulator for that listing.
3. Observe HTTP 400 with x-amzn-errortype ValidationException and $.message "nextToken is not a token ListActs issued for a Ascending listing".
4. The step passes only when the response is HTTP 404 with x-amzn-errortype ResourceNotFoundException, $.message "Workflow definition not found", $.resourceType "workflow-definition" and $.resourceId set to the ARN of the requested workflow definition.
