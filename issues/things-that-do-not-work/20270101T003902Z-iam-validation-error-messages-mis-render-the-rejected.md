Issue-Source: trace-sweep-divergence
Issue-Trace: simulate-custom-policy-context-key-type-outside-enum-refused
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: simulate-custom-policy-context-key-type-outside-enum-refused simulate-principal-policy-resource-policy-length-bounds
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|SimulateCustomPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|SimulatePrincipalPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# iam: validation-error messages mis-render the rejected value on Simulate* refusals

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SimulateCustomPolicy

## Description
Both policy-simulation refusals land on the right status (400) and the right error code (InvalidInput, from InvalidInputException), but the Message text diverges from AWS's validation-error rendering: the emulator echoes the rejected value where AWS does not, and renders the echoed value differently where AWS does. The open issue 20261230T051212Z-iam-query-protocol-validation-refusals-use-prose-text.md covers refusals that use prose instead of the validation-error form; these two steps reach the correct form and still diverge inside it, so they are not covered there.

Cause 1 of 2: SimulateCustomPolicy's enum refusal inserts a 'Value <v>' clause AWS omits.
AWS: Smithy: SimulateCustomPolicy.ContextEntries -> ContextEntryListType, whose entries carry ContextKeyType constrained to the enum set; the refusal is InvalidInputException (httpError 400, awsQueryError code InvalidInput). AWS's message for this member is, fixed text verbatim, "1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [binary, ipList, booleanList, ip, boolean, numericList, dateList, numeric, date, stringList, string, binaryList]" — the only variable part is the member path, taken from the request's position in the list ('contextEntries.1.member.contextKeyType' for the first entry); the rejected value itself is NOT quoted for this member.
Emulator: same status 400 and code, but the message reads "1 validation error detected: Value 'text' at 'contextEntries.1.member.contextKeyType' failed to satisfy constraint: Member must satisfy enum value set: [...]" — it splices the submitted value (here 'text', whatever the caller sent) into the template after 'Value'.
Why: clients and test suites match IAM validation messages by their exact text to decide whether a refusal is the expected constraint failure; the extra quoted value breaks that match, and the value echo also reflects caller input back into the error string where AWS deliberately does not.
Fix: the SimulateCustomPolicy input validation's message formatter — use the no-value variant of the validation-error template for this enum member.

Cause 2 of 2: SimulatePrincipalPolicy's ResourcePolicy length refusal renders the echoed document differently from AWS.
AWS: Smithy: SimulatePrincipalPolicy/SimulateCustomPolicy ResourcePolicy -> policyDocumentType, @length 1..131072, pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$; an out-of-bound document is refused InvalidInputException (400 / InvalidInput). Here AWS's message DOES echo the member's value: the recorded message is the validation-error template with the submitted resource policy reproduced verbatim after "1 validation error detected: Value '", including the document's trailing whitespace padding exactly as submitted, followed by the "' at '<member path>' failed to satisfy constraint: ..." clause. Fixed text: the "1 validation error detected: Value '" prefix and the "' at '...' failed to satisfy constraint: ..." suffix; variable: the member path and the document exactly as the request sent it.
Emulator: status 400 and code match, but $.ErrorResponse.Error.Message diverges at this member. The replay detail truncates the recorded expectation mid-document, so the fixer should diff the emulator's message against the fixture's recorded Message rather than against the truncated excerpt quoted below.
Why: the same exact-text matching as Cause 1; a caller cannot tell which member was rejected or recover the offending document from a message that does not reproduce it as AWS does.
Fix: the SimulatePrincipalPolicy input validation's message formatter — emit the value-echoing validation-error template with the submitted document reproduced byte-for-byte.

Traces: simulate-custom-policy-context-key-type-outside-enum-refused#task#1 (Cause 1); simulate-principal-policy-resource-policy-length-bounds#task#4 (Cause 2).

## Evidence
Cause 1 — fixture simulate-custom-policy-context-key-type-outside-enum-refused step task#1, SimulateCustomPolicy, expected 400 / actual 400:
  $.ErrorResponse.Error.Message:
    expected "1 validation error detected: Value at 'contextEntries.1.member.contextKeyType' failed to satisfy constraint: Member must satisfy enum value set: [binary, ipList, booleanList, ip, boolean, numericList, dateList, numeric, date, stringList, string, binaryList]"
    got      "1 validation error detected: Value 'text' at 'contextEntries.1.member.contextKeyType' failed to satisfy constraint: Member must satisfy enum value set: [binary, ipList, booleanList, ip, boolean, numericList, dateList, numeric, date, stringList, string, binaryList]"
  (difference: the emulator adds the "'text' " value clause; 'text' is the request's value, the member path is the request's list position.)

Cause 2 — fixture simulate-principal-policy-resource-policy-length-bounds step task#4, SimulatePrincipalPolicy, expected 400 / actual 400:
  $.ErrorResponse.Error.Message: value_mismatch. Recorded expectation begins: 1 validation error detected: Value '{"Version":"2012-10-17","Statement":[{"Sid":"RefuseSourceUser","Effect":"Deny","Principal":{"AWS":"arn:aws:iam::<account>:user/<user>"},"Action":"sqs:SendMessage","Resource":"*"}]}' followed by the submitted document's newline padding — i.e. the resource policy echoed verbatim inside the validation-error template. The replay detail truncates both the expected text and the emulator's text at this member.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture simulate-custom-policy-context-key-type-outside-enum-refused step task#1 — SimulateCustomPolicy with a ContextEntries[0].ContextKeyType outside the enum; compare Error.Message with the recorded one (status 400 / InvalidInput match).
3. Cause 2: replay fixture simulate-principal-policy-resource-policy-length-bounds step task#4 — SimulatePrincipalPolicy with a ResourcePolicy padded past the 131072 length bound; diff Error.Message against the fixture's recorded Message.
