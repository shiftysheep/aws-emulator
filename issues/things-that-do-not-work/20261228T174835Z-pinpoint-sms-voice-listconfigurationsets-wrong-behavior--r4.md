Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 0fdc0f5e1e5f9e894858a73298a583e7a9758228

# The refusal-detail-member suite's census says its sentence-bearing rows span four operations, while the table under it spans six

_Filed: 2026-12-28T17:48:35Z_
_Operation: ListConfigurationSets | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0fdc0f5e1e5f9e894858a73298a583e7a9758228`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/refusal_detail_member.rs` is the suite that pins WHERE this service puts an error's detail text on the wire (`WIRE_DETAIL_MEMBER`, `src/service.rs:66`) and whether that member is present-but-null for the one class that carries no sentence. The comment directly above its `ENTITLED_CASES` table is the only statement of what the table covers, and it disagrees with the table it sits on: it says the sentence-bearing rows span "four operations", while those rows address SIX distinct operations.

The census's other two counts check out — the six `PageSize` rows that carry no sentence, the three modelled error classes (`BadRequestException`, `AlreadyExistsException`, `NotFoundException`) and the three HTTP methods (GET, POST, DELETE) — which is exactly what makes the operation count misleading rather than obviously stale: a reader extending the suite (for example, adding the one sentence-bearing operation the table still omits, `UpdateConfigurationSetEventDestination` / `DeleteConfigurationSetEventDestination`) cannot tell from the census which operations are already exercised and which were deliberately left out. Nothing on the wire changes — every row passes — because no assertion in the file pins any of these counts, so the census can drift from the table without a test failing.

This is the same class of census drift as the open issue `20261228T030503Z-pinpoint-sms-voice-getconfigurationseteventdestinations-wrong-behavior.md`, but in a different file, with a different census and a different (and still wrong) count; fixing that one does not touch this one.

## Evidence

The census, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/refusal_detail_member.rs:141-143:

    /// Every row is one refusal of an ENTITLED account, so each reaches its own error class
    /// rather than the authorization refusal. Six `PageSize` forms carry no sentence; the rest
    /// carry one, across three modelled classes, four operations and three HTTP methods.

The `ENTITLED_CASES` table under it (refusal_detail_member.rs:144-266) carries thirteen rows. The six `Detail::NoSentence` rows are all `ListConfigurationSets` (:146-201). The remaining seven `Detail::Sentence` rows address SIX distinct operations, one quoted per operation:

* :204 `name: "ListConfigurationSets with a NextToken this service never minted"` (GET, 400 BadRequestException)
* :213 `name: "CreateConfigurationSet with a name that is not word characters"` (POST, 400 BadRequestException)
* :231 `name: "GetConfigurationSetEventDestinations for a set that never existed"` (GET, 404 NotFoundException)
* :240 `name: "DeleteConfigurationSet for a set that never existed"` (DELETE, 404 NotFoundException)
* :249 `name: "CreateConfigurationSetEventDestination for a set that never existed"` (POST, 404 NotFoundException)
* :258 `name: "SendVoiceMessage with no DestinationPhoneNumber"` (POST, 400 BadRequestException)

(plus :222 `name: "CreateConfigurationSet naming a set that already exists"`, 409 AlreadyExistsException, the third modelled class). Six distinct operations, not four — under either reading of "the rest", since `ListConfigurationSets` is itself one of the sentence-bearing rows at :204.

Test coverage: the rows are driven by `assert_case` (refusal_detail_member.rs:321-348), which asserts the status, the `__type` and the detail member for every row; it asserts no count, which is why the drift is invisible at `cargo test` time. The counted classes and methods themselves are correct, so only the operation count is wrong.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/refusal_detail_member.rs and read the census at lines 141-143: "the rest carry one, across three modelled classes, four operations and three HTTP methods".
2. Walk the `ENTITLED_CASES` table (lines 144-266) and collect the operation each `Detail::Sentence` row addresses from its method+path: ListConfigurationSets (:204), CreateConfigurationSet (:213, :222), GetConfigurationSetEventDestinations (:231), DeleteConfigurationSet (:240), CreateConfigurationSetEventDestination (:249), SendVoiceMessage (:258) — six distinct operations, not four.
3. Confirm the census's other counts do hold: six `Detail::NoSentence` rows (:146-201), three modelled classes (BadRequestException, AlreadyExistsException, NotFoundException) and three HTTP methods (GET, POST, DELETE).
4. Run `cargo test -p service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice`: every row passes, because `assert_case` (:321-348) pins the status, code and detail member but no count, so the census can state any number without a test failing.
