Issue-Source: trace-sweep-divergence
Issue-Trace: ce-get-cost-categories-search-string-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ce-get-cost-categories-search-string-length-bound untag-resource-tag-key-list-bounds
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetCostCategories|4xx->2xx|$.__type
Issue-Key: ce|GetCostCategories|4xx->2xx|$.message
Issue-Key: ce|GetCostCategories|4xx->2xx|status
Issue-Key: ce|UntagResource|4xx->2xx|$
Issue-Key: ce|UntagResource|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# Cost Explorer accepts two requests AWS refuses, answering 200 instead of a 400 ValidationException

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCostCategories

## Description
Two net-new causes, one fault: on two request shapes Cost Explorer refuses, the emulator runs no check at all and answers a 200 success body, so the refusal never reaches the client.

Cause 1 of 2: GetCostCategories accepts an out-of-bound SearchString.
AWS: Smithy: GetCostCategories.SearchString targets SearchString (@length 0..1024, @pattern ^[\\S\\s]*$). A SearchString past that bound is refused, but not with the generic constraint sentence - the recording shows Cost Explorer answering HTTP 400 with __type "ValidationException" and the fixed message "The query is invalid. Please refer to the documentation and revise the query." (whole sentence fixed text, no variable parts; GetCostCategories declares no ValidationException in the model, so the error code and wording are recorded behavior only).
Emulator: answers HTTP 200 with a normal GetCostCategories body; $.__type and $.message are both absent.
Why: a client that submits an over-long search string gets a successful, silently unfiltered page instead of an error, so a request the service would never have served looks like a valid, complete answer - callers cannot tell their filter was ignored.
Fix: GetCostCategories' request validation - the SearchString bound must be enforced before the query runs and must be reported as the invalid-query ValidationException.
Traces: ce-get-cost-categories-search-string-length-bound#task#2.

Cause 2 of 2: UntagResource accepts an empty ResourceTagKeys list.
AWS: Smithy: UntagResource.ResourceTagKeys is @required and targets ResourceTagKeyList with @length min 0 max 200, so the empty list satisfies the model - the lower bound is a service rule, not a modeled one. The recording shows AWS refusing it with HTTP 400, body {"__type": "ValidationException", "message": "List of tag keys can't be empty"} (fixed sentence, no variable parts).
Emulator: answers HTTP 200 with an empty body {} - the untag is reported as having succeeded.
Why: a caller that computes its key list dynamically and ends up with none gets a success for a call that did nothing and that AWS would have rejected, hiding the bug in the caller and diverging on the status class (2xx vs 4xx) that retry/error handling branches on.
Fix: UntagResource's handler validation - refuse an empty ResourceTagKeys with ValidationException and AWS's sentence before touching the resource's tag state.
Traces: untag-resource-tag-key-list-bounds#task#2.

## Evidence
Cause 1 - fixture ce-get-cost-categories-search-string-length-bound step task#2, GetCostCategories:
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected 'The query is invalid. Please refer to the documentation and revise the query.', got None)
  cluster service=ce|GetCostCategories|status=400->200|keys=$.__type,$.message,status (1 step)

Cause 2 - fixture untag-resource-tag-key-list-bounds step task#2, UntagResource:
  status: expected 400, got 200
  $: empty_body (expected {'__type': 'ValidationException', 'message': "List of tag keys can't be empty"}, got {})
  cluster service=ce|UntagResource|status=400->200|keys=$,status (1 step)

Model evidence: smithy_query query=operation/shape on com-amazonaws-costexplorer-awsinsightsindexservice - GetCostCategories.SearchString @length 0..1024 @pattern ^[\\S\\s]*$; UntagResource.ResourceTagKeys @required, ResourceTagKeyList @length 0..200; neither operation models a ValidationException shape, so both refusal bodies are recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture ce-get-cost-categories-search-string-length-bound step task#2: GetCostCategories with a SearchString longer than 1024 characters. The emulator answers 200 with a result body; AWS answers 400 ValidationException "The query is invalid. Please refer to the documentation and revise the query.".
3. Replay fixture untag-resource-tag-key-list-bounds step task#2: UntagResource with ResourceTagKeys = []. The emulator answers 200 {}; AWS answers 400 {"__type":"ValidationException","message":"List of tag keys can't be empty"}.
