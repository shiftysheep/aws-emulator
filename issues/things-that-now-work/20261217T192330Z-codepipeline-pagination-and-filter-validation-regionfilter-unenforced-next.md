Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-list-action-types-region-filter-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-list-action-types-region-filter-length-bound codepipeline-list-action-types-owner-filter-enum list-tags-page-size-and-token-length-edges list-action-executions-latest-execution-id-pattern
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListActionTypes|4xx->2xx|$.__type
Issue-Key: codepipeline|ListActionTypes|4xx->2xx|$.message
Issue-Key: codepipeline|ListActionTypes|4xx->2xx|status
Issue-Key: codepipeline|ListActionTypes|4xx->4xx|$.message
Issue-Key: codepipeline|ListTagsForResource|4xx->4xx|$.__type
Issue-Key: codepipeline|ListTagsForResource|4xx->4xx|$.message
Issue-Key: codepipeline|ListActionExecutions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 3fc16546bb1dfd03785222d4b13124fe8172652b

# codepipeline pagination and filter validation: regionFilter unenforced, next-token message reworded, token check ordered after the resource lookup

> _Note: this issue was identified against the code base at commit `3fc16546bb1dfd03785222d4b13124fe8172652b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActionTypes

## Description
Four divergences in how CodePipeline list operations validate their filter and pagination inputs: one filter is not validated at all (the call succeeds where AWS refuses it), one next-token refusal is reworded, one is ordered behind the resource lookup so it takes the wrong exception entirely, and one not-found message fills the id slot differently. 4 causes.

Cause 1 of 4 - ListActionTypes does not validate regionFilter.
AWS: Smithy: ListActionTypes.regionFilter targets AWSRegionName @length(min 4, max 30) and the operation models ValidationException (client error, HTTP 400). A value that satisfies the length bound but is not an AWS Region is refused HTTP 400 ValidationException with "The region filter <regionFilter> for the request is not a valid AWS region. Check the configured Region and try again." - fixed text "The region filter " / " for the request is not a valid AWS region. Check the configured Region and try again.", the single variable part being the regionFilter value copied unquoted from the request.
Emulator: HTTP 200 with the full action-type catalog and no $.__type or $.message at all - neither the Region lookup nor any refusal happens, so the filter is indistinguishable from sending none.
Why: a client that mistypes a Region silently receives the unfiltered catalog and treats it as the catalog for that Region, instead of being told the filter is bad.
Fix: the ListActionTypes handler's input validation - apply the AWSRegionName length bound and then the Region lookup before serving the catalog.
Traces: codepipeline-list-action-types-region-filter-length-bound#task#2 (cluster also covers task#4).

Cause 2 of 4 - ListActionTypes' InvalidNextTokenException message is emulator-authored.
AWS: Smithy: ListActionTypes models InvalidNextTokenException (client error, HTTP 400); nextToken targets NextToken @length(1..2048). For a token the service never issued, AWS returns HTTP 400 with the fixed, value-free sentence "The provided next token is invalid." - this operation's wording interpolates nothing from the request.
Emulator: HTTP 400 with "The nextToken value '<nextToken>' is not valid. Specify a valid nextToken value, and then try again." - different fixed text, the request's token interpolated where AWS interpolates nothing, plus a remediation sentence AWS does not emit.
Why: a client or test matching AWS's invalid-token sentence does not recognise the refusal, and user-facing surfaces show wording AWS never produces.
Fix: the ListActionTypes handler's next-token validation message. Related but NOT covering: 20261210T030139Z-codepipeline-client-error-messages-are-reworded-so-three and 20261216T210933Z-codepipeline-refusal-wording-rule-execution-results-and-update both correct the ListPipelines token message, whose AWS text is the DIFFERENT "The next token '<nextToken>' is not valid."; neither names ListActionTypes, and the two operations do not share AWS wording.
Traces: codepipeline-list-action-types-owner-filter-enum#task#1 (cluster also covers task#2, task#3, task#4).

Cause 3 of 4 - ListTagsForResource checks the resource before the next token.
AWS: Smithy: ListTagsForResource models InvalidNextTokenException and ResourceNotFoundException (both client, HTTP 400). Given BOTH an invalid nextToken and a resourceArn naming a pipeline that does not exist, AWS refuses on the token: HTTP 400 InvalidNextTokenException with "The provided next token is invalid." - the token check runs before the resource lookup.
Emulator: HTTP 400 ResourceNotFoundException with "Pipeline with name <pipelineName> does not exist in account <accountId>." - the right status but the wrong error code, because the resource lookup runs first.
Why: a client paging a tag list branches on InvalidNextTokenException to restart paging from the first page; receiving ResourceNotFoundException instead it concludes the resource was deleted mid-page and abandons a resource that exists.
Fix: the ListTagsForResource handler's validation order - validate nextToken before resolving resourceArn.
Traces: list-tags-page-size-and-token-length-edges#task#4.

Cause 4 of 4 - ListActionExecutions' PipelineExecutionNotFound message fills the id slot with the resolved id instead of the literal AWS emits.
AWS: Smithy: ListActionExecutions models PipelineExecutionNotFoundException (client, HTTP 400) and its filter carries ActionExecutionFilter.pipelineExecutionId. Filtering on an execution id that is well formed but not an execution of the named pipeline is refused with "Pipeline Execution with id '<id>' does not exist in pipeline with name '<pipelineName>'"; in the recording the id slot is the literal 'null' while the pipeline name is taken from the request. Recorded behavior only for the slot's content - Hypothesis: AWS resolves the filter to an unset internal execution id before formatting, so this path never echoes the requested value.
Emulator: the same status, code and fixed text, but the id slot filled with the execution id from the request's filter.
Why: a client comparing the id in the message with the id it filtered on draws the opposite conclusion about whether the service saw its filter at all; the message is part of the contract.
Fix: the ListActionExecutions handler's execution-filter lookup error path (which value it formats into the id slot).
Traces: list-action-executions-latest-execution-id-pattern#task#9.

## Evidence
Cause 1 - codepipeline-list-action-types-region-filter-length-bound#task#2 (and task#4), ListActionTypes: status expected 400, got 200; $.__type expected 'ValidationException', got None; $.message expected "The region filter aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa for the request is not a valid AWS region. Check the configured Region and try again.", got None. The 30-character filler is this recording's value in the template's single variable slot.
Cause 2 - codepipeline-list-action-types-owner-filter-enum#task#1 (cluster: task#1-task#4), ListActionTypes, status 400 vs 400: $.message expected 'The provided next token is invalid.', got "The nextToken value 'not-a-token-this-service-issued' is not valid. Specify a valid nextToken value, and then try again.".
Cause 3 - list-tags-page-size-and-token-length-edges#task#4, ListTagsForResource, status 400 vs 400: $.__type expected 'InvalidNextTokenException', got 'ResourceNotFoundException'; $.message expected 'The provided next token is invalid.', got 'Pipeline with name sim2real-probe-codepipeline-absent-33f326b4 does not exist in account 000000000000.' (the pipeline name and account id are this run's values).
Cause 4 - list-action-executions-latest-execution-id-pattern#task#9, ListActionExecutions, status 400 vs 400: $.message expected "Pipeline Execution with id 'null' does not exist in pipeline with name 'sim2real-probe-cpla-ffe675b0'", got "Pipeline Execution with id '6f9619ff-8b86-4011-b42d-00c04fc964ff' does not exist in pipeline with name 'sim2real-probe-cpla-ffe675b0'". The pipeline name is from the request; the divergence is the id slot's content, not a per-run value.

## Steps to Reproduce
1. ListActionTypes with regionFilter set to a 30-character string that is not an AWS Region (fixture codepipeline-list-action-types-region-filter-length-bound, step task#2); expect HTTP 400 ValidationException with the "region filter ... is not a valid AWS region" message, observe HTTP 200 and the whole catalog.
2. ListActionTypes with a nextToken the service never issued (fixture codepipeline-list-action-types-owner-filter-enum, step task#1); compare $.message with 'The provided next token is invalid.'.
3. ListTagsForResource with a resourceArn naming a non-existent pipeline AND an invalid nextToken (fixture list-tags-page-size-and-token-length-edges, step task#4); expect InvalidNextTokenException, observe ResourceNotFoundException.
4. ListActionExecutions on an existing pipeline filtering on a well-formed execution id that is not one of its executions (fixture list-action-executions-latest-execution-id-pattern, step task#9); compare the id slot in $.message.
