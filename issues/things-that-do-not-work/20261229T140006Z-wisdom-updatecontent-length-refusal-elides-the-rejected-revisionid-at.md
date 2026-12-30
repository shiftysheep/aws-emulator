Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wisdom.update-content-revision-id-over-4096-rejected
Issue-Shape-Id: com.amazonaws.wisdom#WisdomService
Issue-Key: wisdom.update-content-revision-id-over-4096-rejected|run#18|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.wisdom#WisdomService
Issue-Trace-Services: com.amazonaws.wisdom#WisdomService
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# UpdateContent @length refusal elides the rejected revisionId at 256 characters, so the ValidationException message is not AWS's

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContent

## Description
Cause 1 of 1: a constraint-violation message echoes a TRUNCATED form of the rejected value instead of the value the request sent, so the `ValidationException` message for an over-length `revisionId` does not match AWS's.

AWS: Smithy (services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json) declares `UpdateContent.revisionId` -> `NonEmptyString` with `@length(min 1, max 4096)`, and `UpdateContent` models `ValidationException` (HTTP 400) for input that fails a service constraint. AWS refuses a value over that bound with HTTP 400, error code `ValidationException`, and the standard validation envelope, whose fixed text is `1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must have length less than or equal to <max>`. Its fixed parts are `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have length less than or equal to `; its variable parts come from the request and the model — `<value>` is the member value EXACTLY as the caller sent it (no truncation, no elision marker, no byte count), `<memberPath>` is the lowerCamel member path (`revisionId` here) and `<max>` is the model's `@length` max (4096 for this member). For a `revisionId` of 4097 characters the value in the message is therefore all 4097 characters of what was sent.

Emulator: the status (400) and the error code (`ValidationException`) are right, and the envelope prefix and the trailing constraint clause are right, but the echoed value is replaced by a prefix plus an elision marker. The shared validating walk caps the echo at 256 characters and renders the remainder as a byte count, so the message reads `1 validation error detected: Value '<first 256 chars>... [<len> bytes]' at 'revisionId' failed to satisfy constraint: Member must have length less than or equal to 4096` — i.e. for a 4097-character value, 256 characters followed by the literal `... [4097 bytes]`. Neither `... [` nor a byte count nor the truncation is anything AWS emits; the two forms are different messages, and the check comparing the refusal's (code, message) pair fails on the message.

Why: a client that reads or asserts on the validation message — a test fixture, an SDK-level error matcher, or a user-facing form that re-displays the refused value — sees text AWS never produces. The echoed value is the part of the message a caller uses to identify WHICH value was refused (it is the only place the offending value appears), and the emulator mangles exactly that part: a caller comparing the echoed value with what it sent concludes it sent something else, and a caller re-displaying it shows a truncated value with emulator-authored markup appended. The divergence is deterministic and affects every over-length string member of every service on this framework, not only `revisionId`, because the cap lives in the shared walk.

Fix: the shared constraint-validation walk's value rendering — the echo cap and the elision it applies when interpolating a rejected value into a message clause — not the `UpdateContent` handler, which never sees the request (the handler's own header notes the modelled `revisionId` length is refused before `handle` runs). The envelope wording and the length clause are already correct; only the interpolated value is not. The amplification concern the cap was added for is a real one, but AWS does not bound this echo, so the emulated message must not either (or the bound must be AWS's own, which this service's recording shows is not 256).

Traces: wisdom.update-content-revision-id-over-4096-rejected — a 4097-character `revisionId` on `UpdateContent`; the same check's 4096-character probe passes validation and is correctly answered `PreconditionFailedException` with no message, so only the over-length arm diverges.

## Evidence
Failing check: wisdom.update-content-revision-id-over-4096-rejected (verdict: mismatch).

Expected (AWS), for a request whose `revisionId` is 4097 characters:
  HTTP 400, Error.Code = "ValidationException"
  Error.Message = "1 validation error detected: Value '<the full 4097-character value as sent>' at 'revisionId' failed to satisfy constraint: Member must have length less than or equal to 4096"

Actual (emulator):
  HTTP 400, Error.Code = "ValidationException"  <- correct
  Error.Message = "1 validation error detected: Value '<first 256 characters>... [4097 bytes]' at 'revisionId' failed to satisfy constraint: Member must have length less than or equal to 4096"

The suite's assertion reports the tail of the actual message as:
  "...rrrrrrrr... [4097 bytes]' at 'revisionId' failed to satisfy constraint: Member must have length less than or equal to 4096"
so the prefix, the member path, the constraint clause and the bound all agree; only the interpolated value diverges (truncated at 256 characters and followed by the literal elision marker `... [<len> bytes]`).

Source of the divergence in the checkout: vendor/smithy-schema-server/src/constraints.rs — `const MAX_ECHOED_VALUE: usize = 256;` (line ~406) and `fn echoed(value: &str)` (lines ~417-427), which returns `format!("{}... [{} bytes]", &value[..end], value.len())` for any value over the cap; `Violation.value` is documented there as "ALREADY elided to `MAX_ECHOED_VALUE`" and `Violation::message` interpolates it as-is, with the envelope built by `pub fn envelope(...)` (line ~1401). The crate's own tests pin the elided form (`a_huge_rejected_value_is_elided_in_the_message`, `a_long_duplicate_is_elided_in_the_clause`), so the behavior is intentional in the framework and diverges from AWS by design.

Note: the value in the message is a value from the request, not a requirement of its own — the requirement is that whatever the caller sent is echoed verbatim and in full.

## Steps to Reproduce
1. CreateKnowledgeBase(name=<unique>, knowledgeBaseType="CUSTOM") -> knowledgeBaseId.
2. StartContentUpload(knowledgeBaseId, contentType="text/plain") -> uploadId, url; PUT a few bytes to url.
3. CreateContent(knowledgeBaseId, name=<unique>, uploadId, title="Opening hours") -> contentId; poll GetContent until status ACTIVE.
4. Call UpdateContent(knowledgeBaseId, contentId, revisionId="r"*4097, title="Hours over").
5. Observe the refusal: HTTP 400 / ValidationException is correct, but Error.Message echoes only the first 256 characters of the revisionId followed by "... [4097 bytes]", where AWS echoes all 4097 characters verbatim between the quotes.
6. Replay check wisdom.update-content-revision-id-over-4096-rejected to confirm.
