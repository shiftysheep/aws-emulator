Issue-Source: trace-sweep-divergence
Issue-Trace: lexv2-runtime-put-session-active-contexts-count-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lexv2-runtime-put-session-active-contexts-count-bound
Issue-Shape-Id: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Key: lexv2-runtime|PutSession|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: 59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52

# lexv2-runtime PutSession: the activeContexts length-constraint message renders the value as "<N> items" instead of AWS's bracketed ActiveContext list

> _Note: this issue was identified against the code base at commit `59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSession

## Description
Cause 1 of 1: a PutSession whose sessionState.activeContexts holds more than the modeled maximum number of ActiveContext entries is refused with the right status and the right error class, but the ValidationException message renders the rejected collection as a summarised element COUNT instead of the collection itself.

AWS: Smithy (com.amazonaws.lexruntimev2) — PutSession input member sessionState (SessionState, @required) carries activeContexts, targeting ActiveContextsList with @length {min: 0, max: 20}, member ActiveContext {name @required (ActiveContextName, len 1..100, pattern ^([A-Za-z0-9]_?)+$), timeToLive @required (ActiveContextTimeToLive {timeToLiveInSeconds @range 5..86400, turnsToLive @range 1..20}), contextAttributes @required (ActiveContextParametersMap, len 0..10)}; modeled error ValidationException, httpError 400, with a single @required `message` member. A list longer than the bound is refused HTTP 400 with the error class ValidationException and a message in AWS's constraint-violation envelope that ECHOES THE REJECTED COLLECTION, rendered as its bracketed element list:

  1 validation error detected: Value '[ActiveContext(name=<name>, timeToLive=ActiveContextTimeToLive(timeToLiveInSeconds=<seconds>, turnsToLive=<turns>), contextAttributes=*** REDACTED ***), ActiveContext(...), ...]' at 'sessionState.activeContexts' failed to satisfy constraint: Member must have length less than or equal to 20

Fixed text of that message, which is the requirement: the leading "1 validation error detected: Value '", the closing "' at 'sessionState.activeContexts' failed to satisfy constraint: Member must have length less than or equal to 20", the per-element shape "ActiveContext(name=, timeToLive=ActiveContextTimeToLive(timeToLiveInSeconds=, turnsToLive=), contextAttributes=)" joined with ", " inside a single pair of square brackets, and the literal "*** REDACTED ***" standing in for the @sensitive contextAttributes map. Variable parts, taken from the request and the model: every element's own name / timeToLiveInSeconds / turnsToLive values, how MANY elements are rendered (every element the request sent, in request order), and the bound 20, which is ActiveContextsList's @length max. The recorded response for this step is HTTP 400 with exactly that envelope (the recording's ctx00..ctxNN names, 300-second/3-turn TTLs and element count are that run's values filling the template, not part of it).

Emulator: answers HTTP 400 ValidationException — status and error class are correct — but the message substitutes a COUNT SUMMARY for the echoed collection, i.e. "1 validation error detected: Value '<N> items' at 'sessionState.activeContexts' failed to satisfy constraint: Member must have length less than or equal to 20". The replay reports the step as a mismatch on $.message alone (expected vs actual status both 400, divergence key `service=lexv2-runtime|PutSession|status=400->400|keys=$.message`), with the expected message being the bracketed ActiveContext list above. The rendering is the framework's generic validating walk, not anything PutSession does: the list walk checks the collection-level @length with a value rendered as `format!("{index} items")`, so no list member of any operation can ever echo its own contents (the map walk does the same with `"{entries} entries"`). A second, downstream defect sits behind the same clause: even once the collection is rendered, the walk stores only an ELIDED echo capped at 256 characters with a trailing "... [N bytes]" marker AWS never emits, so a 20+ element ActiveContext list would still be truncated; that elision is the already-open framework gap "vendor/smithy-schema-server stores only the ELIDED rejected value on a constraint Violation" (20261022T133000Z-gap-smithy-schema-server-constraint-violation-stores-only-the-elided-rejected-value.md), which does NOT cover this count-summary rendering and does not carry this step's replay key. Open issues reporting the same "<n> items" rendering for OTHER services — cloudformation CreateStack NotificationARNs (20261117T145304Z), servicecatalog ProvisionProduct NotificationArns (20261229T120216Z), mwaa (20261229T121359Z / 20261229T134454Z) — are different services and do not cover lexv2-runtime.

Why: a client that over-fills activeContexts gets a message that names neither which contexts it sent nor anything it can diff against its request — only a count it already knew. Callers and SDK test suites that parse or assert on the ValidationException message (and any caller that logs it to show the operator the refused contexts) see a sentence AWS never produces, so a request that AWS explains precisely becomes undiagnosable against the emulator, and message-asserting tests that pass against AWS fail here.

Fix: the constraint-violation message rendering in the framework's validating walk — the collection-level @length check must interpolate the rejected COLLECTION as AWS renders it (bracketed, comma-separated, one entry per submitted element, each element rendered as its Smithy structure name with member=value pairs and each @sensitive member rendered as *** REDACTED ***) rather than an element-count summary, and must not elide a value AWS prints in full. PutSession's own handler and serializer are not at fault: it never reaches the handler, since the walk refuses the request first.

Traces: fixture lexv2-runtime-put-session-active-contexts-count-bound, step task#3 (the only member of the cluster). Code citations for the fix: vendor/smithy-schema-server/src/constraints.rs:1309 (`check_collection_length(schema, index, &format!("{index} items"))` in `walk_list`), :1353 (the map equivalent), :134-187 (`Violation::requirement` / `Violation::message`, which build the clause), :401-427 (MAX_ECHOED_VALUE = 256 and `echoed`), :1401-1416 (`envelope`, the "N validation error(s) detected" wrapper).

## Evidence
Replay step: fixture `lexv2-runtime-put-session-active-contexts-count-bound`, step `task#3`, operation PutSession, service lexv2-runtime, verdict `mismatch`, expected_status 400, actual_status 400, divergence_key `service=lexv2-runtime|PutSession|status=400->400|keys=$.message`, detail `$.message: value_mismatch`.

Expected (recorded AWS response body, $.message):
  "1 validation error detected: Value '[ActiveContext(name=ctx00, timeToLive=ActiveContextTimeToLive(timeToLiveInSeconds=300, turnsToLive=3), contextAttributes=*** REDACTED ***), ActiveContext(name=ctx01, timeToLive=ActiveContextTimeToLive(timeToLiveInSeconds=300, turnsToLive=3), contextAttributes=*** REDACTED ***), ... ]' at 'sessionState.activeContexts' failed to satisfy constraint: Member must have length less than or equal to 20"
  — i.e. every submitted ActiveContext rendered inside one pair of brackets, the @sensitive contextAttributes map replaced by the literal *** REDACTED ***, the path 'sessionState.activeContexts', and the bound 20 from ActiveContextsList's @length.

Actual (emulator): HTTP 400 ValidationException whose $.message carries the same envelope, path and requirement clause but summarises the collection as its element count instead of echoing it:
  "1 validation error detected: Value '<N> items' at 'sessionState.activeContexts' failed to satisfy constraint: Member must have length less than or equal to 20"

Source of the actual rendering (vendor/smithy-schema-server/src/constraints.rs, `ValidatingSerializer::walk_list`, line 1309):
  `this.check_collection_length(schema, index, &format!("{index} items"));`
and the clause built from it in `Violation::message` (line 167-186):
  `format!("Value '{shown}' at '{}' failed to satisfy constraint: {requirement}", self.path)` with `requirement` = "Member must have length less than or equal to 20" (line 142-144).
The same walk caps any echoed value at MAX_ECHOED_VALUE = 256 with a "... [N bytes]" suffix (lines 401-427), which would truncate the AWS rendering of a 20+ element list even after the count summary is fixed.

Model evidence (smithy_query on services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0/smithy-model/com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0.json):
  ActiveContextsList: list of ActiveContext, @length {min 0, max 20}
  ActiveContext: name @required, timeToLive @required (ActiveContextTimeToLive{timeToLiveInSeconds @range 5..86400, turnsToLive @range 1..20}), contextAttributes @required (map, len 0..10)
  PutSession errors include ValidationException (httpError 400, @required message)

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture `lexv2-runtime-put-session-active-contexts-count-bound`, step `task#3`: POST /bots/{botId}/botAliases/{botAliasId}/botLocales/{localeId}/sessions/{sessionId} against the Lex Runtime V2 service with a `sessionState.activeContexts` list holding MORE than 20 ActiveContext entries (each with a valid name, a timeToLive of timeToLiveInSeconds/turnsToLive inside their @range bounds, and a contextAttributes map).
3. Observe the response: HTTP 400 with error class ValidationException (both correct).
4. Read $.message. The emulator serves "1 validation error detected: Value '<N> items' at 'sessionState.activeContexts' failed to satisfy constraint: Member must have length less than or equal to 20".
5. AWS (and the recorded fixture) instead serve the same sentence with the rejected collection echoed in full: "... Value '[ActiveContext(name=<name>, timeToLive=ActiveContextTimeToLive(timeToLiveInSeconds=<seconds>, turnsToLive=<turns>), contextAttributes=*** REDACTED ***), ...]' at 'sessionState.activeContexts' ...".
6. The same substitution reproduces for any over-bound list member of any operation (and as "<N> entries" for an over-bound map member), since it is the framework walk's collection-length rendering, not PutSession's handler.
