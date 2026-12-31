Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-list-aliases-and-versions-unissued-markers
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-list-aliases-and-versions-unissued-markers lambda-list-versions-and-aliases-max-items-and-markers lambda-list-layer-versions-filters-page-sizes-and-markers lambda-list-layers-filters-page-sizes-and-markers
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|ListAliases|2xx->4xx|$.Aliases
Issue-Key: lambda|ListAliases|2xx->4xx|status
Issue-Key: lambda|ListVersionsByFunction|4xx->4xx|$.Type
Issue-Key: lambda|ListVersionsByFunction|4xx->4xx|$.message
Issue-Key: lambda|ListVersionsByFunction|4xx->2xx|$.Type
Issue-Key: lambda|ListVersionsByFunction|4xx->2xx|$.message
Issue-Key: lambda|ListVersionsByFunction|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|ListVersionsByFunction|4xx->2xx|status
Issue-Key: lambda|ListLayerVersions|4xx->2xx|$.Type
Issue-Key: lambda|ListLayerVersions|4xx->2xx|$.message
Issue-Key: lambda|ListLayerVersions|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|ListLayerVersions|4xx->2xx|status
Issue-Key: lambda|ListLayers|2xx->2xx|$.NextMarker
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: list pagination markers are neither validated nor echoed as NextMarker

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVersionsByFunction

## Description
5 causes. The paginated list operations do not treat Marker the way AWS does: a marker the service never issued is sometimes accepted (200) and sometimes refused with the wrong text, a valid request is refused outright, and a truncated page is returned without the NextMarker that lets the caller continue.

Cause 1 of 5: ListAliases refuses a request AWS answers.
AWS: Smithy: ListAliases is @paginated (Marker/NextMarker/MaxItems) with errors InvalidParameterValueException @400, ResourceNotFoundException @404; recorded behavior: HTTP 200 with `Aliases` listing the function's aliases sorted by Name.
Emulator: 400 with no `Aliases` member at all.
Why: the caller cannot enumerate a function's aliases; a 400 is also not retryable, so the whole listing path dead-ends.
Fix: the ListAliases handler's marker handling.
Traces: lambda-list-aliases-and-versions-unissued-markers#task#13 (cluster of 2: also task#19).

Cause 2 of 5: ListVersionsByFunction's invalid-marker refusal is reworded and loses `Type`.
AWS: Smithy: ListVersionsByFunction.Marker (httpQuery), error InvalidParameterValueException @400. Recorded refusal body: `Type` = 'User' and `message` = 'Unable to list function versions for: <function ARN>. Invalid marker value: <marker>.' - the fixed text is 'Unable to list function versions for: ', '. Invalid marker value: ' and the trailing '.', with the function ARN and the rejected marker value taken from the request.
Emulator: 400 with `message` = 'Invalid marker value from user.' and no `Type` member.
Why: the message names neither the function nor the offending marker, so a client paging several functions cannot tell which cursor it must discard.
Fix: the ListVersionsByFunction handler's marker validation and its error serializer.
Traces: lambda-list-aliases-and-versions-unissued-markers#task#15 (cluster of 3: also task#18, lambda-list-versions-and-aliases-max-items-and-markers#task#14).

Cause 3 of 5: ListVersionsByFunction accepts a marker the service never issued.
AWS: the same refusal as cause 2 - 400 with 'Unable to list function versions for: <function ARN>. Invalid marker value: <marker>.' - for a marker such as a bare version number that was not handed out by a previous page.
Emulator: 200, as if the marker were a valid cursor.
Why: the caller believes it is resuming a page when it is not; the resulting listing silently skips or repeats versions instead of failing loudly.
Fix: the ListVersionsByFunction handler - validate the marker against the cursors it issued.
Traces: lambda-list-aliases-and-versions-unissued-markers#task#16 (cluster of 2: also task#17).

Cause 4 of 5: ListLayerVersions accepts an invalid pagination key.
AWS: 400 InvalidParameterValueException with `Type` = 'User' and `message` = 'Invalid pagination key.' (fixed text, no request-derived part).
Emulator: 200 with a page of results.
Why: as cause 3, on the layer-version listing.
Fix: the ListLayerVersions handler's marker validation.
Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#36 (cluster of 2: also task#37).

Cause 5 of 5: ListLayers truncates without returning NextMarker.
AWS: Smithy: ListLayers is @paginated with outputToken NextMarker; a truncated page carries an opaque NextMarker token (its exact bytes are per-run, but its PRESENCE is the requirement).
Emulator: omits `NextMarker` entirely on a truncated page.
Why: the client has no cursor to continue with and treats the first page as the complete set of layers.
Fix: the ListLayers handler - emit NextMarker whenever more layers remain.
Traces: lambda-list-layers-filters-page-sizes-and-markers#task#8 (cluster of 4: also task#9, task#10, task#16).

## Evidence
Cause 1: expected 200 with `$.Aliases` = three alias entries; actual 400 with `$.Aliases` absent.
Cause 2: expected `$.Type` 'User' and `$.message` 'Unable to list function versions for: arn:aws:lambda:us-west-2:000000000000:function:<name>. Invalid marker value: zzz.'; actual no `Type` and 'Invalid marker value from user.'.
Cause 3: expected 400 with 'Unable to list function versions for: <arn>. Invalid marker value: 1.'; actual 200.
Cause 4: expected 400 with `Type` 'User' and 'Invalid pagination key.'; actual 200.
Cause 5: expected `$.NextMarker` present (opaque token); actual absent.

## Steps to Reproduce
Replay lambda-list-aliases-and-versions-unissued-markers steps task#13, task#15 and task#16; lambda-list-layer-versions-filters-page-sizes-and-markers step task#36; lambda-list-layers-filters-page-sizes-and-markers step task#8.
