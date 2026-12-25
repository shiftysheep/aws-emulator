Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.lookup-events-next-token-replayed-into-the-insight-category-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.lookup-events-next-token-replayed-into-the-insight-category-rejected|run#21|AssertionError|assert got == ("InvalidNextTokenException", _TOKEN_MISMATCH), (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 7784c47a258ecd7a6f758ec3f3a4c4d55f0dc842

# LookupEvents: a NextToken replayed with EventCategory=insight added is refused with the token/request-mismatch sentence instead of AWS's invalid-pagination-token sentence

> _Note: this issue was identified against the code base at commit `7784c47a258ecd7a6f758ec3f3a4c4d55f0dc842`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
One net-new root cause in the CloudTrail LookupEvents pagination-token refusal path.

Cause 1 of 1 — a management-event NextToken replayed into the insight event category is refused with the WRONG one of CloudTrail's two InvalidNextTokenException sentences.

AWS: Smithy: LookupEvents errors include InvalidNextTokenException (HTTP 400, awsQueryError code InvalidNextToken), documented as "A token that is not valid, or a token that was previously used in a request with different parameters. This exception is thrown if the token is not valid."; LookupEventsRequest$NextToken is documented as "This token must be passed in with the same parameters that were specified in the original call", and LookupEventsRequest$EventCategory (enum, only value `insight`) selects the Insights records rather than the management records. The model does not state the refusal wording, so the texts below are recorded behavior only. Recorded behavior: a NextToken minted by a MANAGEMENT lookup (no EventCategory) and then replayed with the same StartTime/LookupAttributes plus EventCategory='insight' is refused 400 InvalidNextTokenException with the message 'The pagination token included in this request is invalid. This can occur if you are reusing a pagination token (also known as a NextToken) from a different request. Try running the request again to get a new pagination token.' — that is the whole message, fixed text in full: it carries no part of the request (no token value, no member name, no category, no attribute value) and no value from the account or the clock. The sibling case AWS words differently is a token replayed with a different LookupAttribute inside the SAME category, which is refused 'Your pagination token does not match your request' (recorded behavior, and the text the emulator's own MISMATCHED_NEXT_TOKEN_MESSAGE was set to by issue 20261218T065309Z-cloudtrail-2-net-new-causes-a-createtrail-audit.md). Hypothesis: adding EventCategory switches the lookup to the Insights record source, which never minted the marker at all, so the refusal falls in the generic invalid-pagination-token class rather than the same-source parameter-mismatch class.

Emulator: the category-switched replay is refused with the right status (400) and the right code (InvalidNextTokenException) but the message 'Your pagination token does not match your request' — the parameter-mismatch sentence. The handler folds the event category into the token fingerprint alongside the lookup attributes, region and time window, so ANY change to the selection (including a category change) decodes as NextTokenRejection::OtherRequest and gets MISMATCHED_NEXT_TOKEN_MESSAGE; there is no third class for a marker replayed into a record source that could not have minted it.

Why: the status and code are right, so paging still fails safely, but CloudTrail deliberately emits two distinct sentences for two distinct recovery actions — restart the scan under the new parameters (mismatch) versus get a fresh pagination token for this category (invalid token). A client or test that classifies the refusal by message, as the emulator's own doc comment says clients do, is told the token belongs to another request when AWS says the token is simply not valid for this request, and wording AWS never emits for this case is served.

Fix: the LookupEvents handler's NextToken rejection classification and wording — services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs (the NextTokenRejection enum and its message() mapping around lines 774-790, the MISMATCHED_NEXT_TOKEN_MESSAGE constant at line 392, read_token at line 796 and the filter_fingerprint at line 738 that mixes `category` into the fingerprint at line 241). A category change must be distinguished from a same-category parameter change and refused with AWS's invalid-pagination-token sentence, while the existing parameter-mismatch and unreadable-marker sentences stay as they are.

Traces: cloudtrail.lookup-events-next-token-replayed-into-the-insight-category-rejected — the check first confirms the token pages on correctly with its own parameters, then asserts the category-switched replay's (code, message).

## Evidence
Check cloudtrail.lookup-events-next-token-replayed-into-the-insight-category-rejected, assertion at check line 99:
  AssertionError: the token replayed into the insight category was answered ('InvalidNextTokenException', 'Your pagination token does not match your request'), expected InvalidNextTokenException / 'The pagination token included in this request is invalid. This can occur if you are reusing a pagination token (also known as a NextToken) from a different request. Try running the request again to get a new pagination token.'

Expected: HTTP 400, Error.Code 'InvalidNextTokenException', Error.Message exactly 'The pagination token included in this request is invalid. This can occur if you are reusing a pagination token (also known as a NextToken) from a different request. Try running the request again to get a new pagination token.' (entirely fixed text — no request- or state-derived parts).
Actual: HTTP 400, Error.Code 'InvalidNextTokenException', Error.Message 'Your pagination token does not match your request' (CloudTrail's wording for a readable marker of a different request within the same category, not for a token replayed into another event category).
Status and error code match; only the message text diverges. Note the emulator currently serves the correct 'Your pagination token does not match your request' text for the different-LookupAttribute case covered by the now-fixed issue 20261218T065309Z-cloudtrail-2-net-new-causes-a-createtrail-audit.md; this cause is the second, distinct sentence that case does not cover.

## Steps to Reproduce
1. Produce two management events under one resource name in the current region (e.g. call StopLogging twice on a trail name that does not exist; each call is refused TrailNotFoundException and both are recorded).
2. Poll LookupEvents(StartTime=<just before those calls>, LookupAttributes=[{AttributeKey:'ResourceName', AttributeValue:<that trail name>}]) until both calls appear in event history.
3. Call LookupEvents(MaxResults=1, StartTime=..., LookupAttributes=[{AttributeKey:'ResourceName', AttributeValue:<that name>}]) and keep the returned NextToken.
4. Replay it unchanged with the insight category: LookupEvents(MaxResults=1, NextToken=<token>, EventCategory='insight', StartTime=..., LookupAttributes=[same]).
   AWS: 400 InvalidNextTokenException 'The pagination token included in this request is invalid. This can occur if you are reusing a pagination token (also known as a NextToken) from a different request. Try running the request again to get a new pagination token.'
   Emulator: 400 InvalidNextTokenException 'Your pagination token does not match your request'.
5. Confirm the token itself is sound: replay it with the ORIGINAL parameters (no EventCategory) and the second event pages in — the emulator already does this correctly.
