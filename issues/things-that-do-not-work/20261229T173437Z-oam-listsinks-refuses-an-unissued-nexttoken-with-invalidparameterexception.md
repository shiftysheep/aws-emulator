Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: oam.list-sinks-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.oam#oamservice
Issue-Key: oam.list-sinks-unissued-next-token-rejected|run#9|AssertionError|assert got == ("ValidationException", "Invalid pagination token"), f"unissued NextToken answered {got!r}"
Issue-Finder-Service: com.amazonaws.oam#oamservice
Issue-Trace-Services: com.amazonaws.oam#oamservice
Issue-Commit: 996e06bdeeb5eff337d081d8de0a25baaf3742d8

# oam: ListSinks refuses an unissued NextToken with InvalidParameterException and a custom message instead of ValidationException "Invalid pagination token"

> _Note: this issue was identified against the code base at commit `996e06bdeeb5eff337d081d8de0a25baaf3742d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSinks

## Description
Cause 1 of 1: ListSinks rejects a NextToken it never issued with the wrong error code and the wrong message.

AWS: recorded behavior only — OAM's ListSinks error list in the Smithy model (services/service-com-amazonaws-oam-oamservice/smithy-model/com-amazonaws-oam-oamservice.json: ListSinks errors = InternalServiceFault 500, InvalidParameterException 400, ResourceNotFoundException 404; NextToken is modelled opaque with no length or pattern) does not name the pagination-token refusal at all, so the token check is a framework-level validation ahead of the modelled errors. The recording shows real OAM answering a syntactically plausible but never-issued NextToken with HTTP 400, error code `ValidationException` and message `Invalid pagination token`. That message is entirely FIXED text — it has no variable parts, and nothing of the submitted token, the Region or the account appears in it. The same refusal is returned whether or not MaxResults is supplied alongside the bad token.

Emulator: the call is refused, but with error code `InvalidParameterException` and message `NextToken is not a pagination token this ListSinks call can resume`. Both the code and the whole message text diverge; only the fact of a 400-class refusal matches. Check oam.list-sinks-unissued-next-token-rejected asserts the (code, message) pair and fails with: expected ('ValidationException', 'Invalid pagination token'), got ('InvalidParameterException', 'NextToken is not a pagination token this ListSinks call can resume').

Why: a client that distinguishes a bad/expired pagination token from a bad request parameter — for example by catching ValidationException around a paginator to restart the listing from the beginning, while letting InvalidParameterException escape as a programming error — takes the wrong branch against the emulator. botocore's modelled exception classes differ too (`oam.exceptions.InvalidParameterException` is raised where AWS raises a generic ValidationException), so except-clauses written against AWS do not match, and error-code-driven retry/alerting logic classifies an ordinary stale-token case as a parameter defect.

Fix: the page-token validation in the ListSinks handler's error channel — the `refused()` closure that builds the refusal, which currently constructs the modelled InvalidParameterException with a handler-authored message. It must instead emit the service-framework `ValidationException` (HTTP 400) carrying exactly `Invalid pagination token`, for every reject path of the decoder (over-length token, non-hex body, missing separator, wrong Region, malformed sink id) and regardless of whether MaxResults was supplied. If the sibling paginated operations of this service (ListLinks, ListAttachedLinks) reuse the same decoder shape, they need the same refusal so the whole service is consistent.

Traces: oam.list-sinks-unissued-next-token-rejected. Handler citation: services/service-com-amazonaws-oam-oamservice/src/ops/list_sinks.rs lines 145-175 (decode_page_token / refused) and line 234 (the call site in handle).

## Evidence
Check oam.list-sinks-unissued-next-token-rejected, assertion at check_oam_list_sinks_unissued_next_token_rejected.py:78.

Request: ListSinks(NextToken="c2ltMnJlYWwtdG9rZW4tbmV2ZXItaXNzdWVk") (and the same with MaxResults=1), issued after the caller's own sink was created and confirmed visible in an unpaginated ListSinks.

Expected (recorded AWS): HTTP 400, Error.Code = "ValidationException", Error.Message = "Invalid pagination token" (fixed text, no request-derived values).

Actual (emulator): HTTP 400, Error.Code = "InvalidParameterException", Error.Message = "NextToken is not a pagination token this ListSinks call can resume".

AssertionError: unissued NextToken answered ('InvalidParameterException', 'NextToken is not a pagination token this ListSinks call can resume')

Source: services/service-com-amazonaws-oam-oamservice/src/ops/list_sinks.rs:145-154 constructs ListSinksErrorModeled::InvalidParameterException with that literal message for every token-decode failure.

## Steps to Reproduce
1. Point an OAM client at the emulator in a Region with no sink.
2. CreateSink(Name="sim2real-oamtok-<unique>", Tags={"sim2real": "list-sinks-unissued-next-token-rejected"}) and poll ListSinks until the sink appears.
3. Call ListSinks(NextToken="c2ltMnJlYWwtdG9rZW4tbmV2ZXItaXNzdWVk") — any token ListSinks never issued.
4. Observe the ClientError: AWS gives Code=ValidationException, Message="Invalid pagination token"; the emulator gives Code=InvalidParameterException, Message="NextToken is not a pagination token this ListSinks call can resume".
5. Repeat with ListSinks(MaxResults=1, NextToken=<same token>) — the refusal must be identical to step 3's.
6. ListSinks with no token still lists the created sink (the control assertion passes today).
