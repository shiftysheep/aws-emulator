Issue-Source: trace-sweep-divergence
Issue-Trace: connectcases-batch-related-item-custom-string-length
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectcases-batch-related-item-custom-string-length connectcases-batch-related-item-sla-target-minutes-range connectcases-case-batch-and-search-request-bounds connectcases-case-rule-field-options-parent-field-id-length-bound connectcases-field-option-filter-and-event-field-bounds
Issue-Shape-Id: com.amazonaws.connectcases#AmazonConnectCases
Issue-Key: connectcases|BatchCreateRelatedItem|4xx->4xx|$.message
Issue-Key: connectcases|BatchCreateRelatedItem|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connectcases|BatchCreateRelatedItem|2xx->2xx|$.failedItems[*].errorMessage
Issue-Key: connectcases|CreateCaseRule|4xx->4xx|$.message
Issue-Key: connectcases|ListFieldOptions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.connectcases#AmazonConnectCases
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases
Issue-Commit: a74c505fafff94081c81e6321dc364648947eb45

# connectcases: ValidationException and batch-entry messages diverge from AWS text

> _Note: this issue was identified against the code base at commit `a74c505fafff94081c81e6321dc364648947eb45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchCreateRelatedItem, CreateCaseRule, ListFieldOptions

## Description
Five net-new root causes in the Amazon Connect Cases emulator where the HTTP status (and, where there is one, the error code) is correct but the MESSAGE is emulator-authored prose rather than the text AWS returns for that error class. A client that classifies, matches or surfaces the message gets text no AWS region produces. Each cause is a different message template in a different handler and must be closed separately.

Note: the open issue `connectcases: batch/merge refusal and per-entry error messages use emulator wording instead of AWS's (4 causes)` reports the same KIND of defect for BatchCreateRelatedItem's duplicate-caseId refusal, BatchUpdateCase's duplicate-id refusal, BatchUpdateCase's failedCases CASE_NOT_FOUND message and StartMergeCases' self-merge refusal. It covers none of the five templates below and carries none of these replay keys.

Cause 1 of 5 - BatchCreateRelatedItem: refusing a Custom related item names the wrong reason.
AWS: Smithy: BatchCreateRelatedItem.content -> RelatedItemInputContent (union, required) with members contact/comment/file/sla/connectCase/custom; RelatedItemType enum = Contact, Comment, File, Sla, ConnectCase, Custom; modeled error ValidationException (client, httpError 400). BatchCreateRelatedItem does not support the Custom related-item type at all, and refuses the request with HTTP 400 ValidationException and the message `The related item type 'custom' is not supported by this API.` - fixed text `The related item type '` + the unsupported union member name as sent + `' is not supported by this API.`
Emulator: HTTP 400 (status correct) with the message `content carries Custom content; only Comment content can be associated with several cases in one request.` - emulator prose that states a different rule (a batch-cardinality restriction) than the one AWS enforces (an unsupported type).
Why: a client matching AWS's unsupported-type wording does not recognise the refusal, and an operator reading the emulator's text is told the content is merely unbatchable when in fact the API never accepts it, so the suggested remedy (send it one case at a time via BatchCreateRelatedItem) is wrong.
Fix: the BatchCreateRelatedItem handler's validation of the content union must emit the unsupported-related-item-type template, keyed on the union member it received.
Traces: connectcases-batch-related-item-custom-string-length#task#9 (representative); the same cause also fails connectcases-batch-related-item-sla-target-minutes-range#task#7.

Cause 2 of 5 - BatchCreateRelatedItem: a malformed request body is reported with the content-type message.
AWS: same operation and modeled ValidationException (client, httpError 400). When the request body itself is invalid, AWS refuses it at the body level with HTTP 400 and the message `Invalid request body` - the whole string is fixed text - and the error type is carried in the x-amzn-errortype header for that shaped error. Body-level validation runs BEFORE the handler's semantic checks, so this message, not a content-specific one, is what the caller sees.
Emulator: HTTP 400 with the Cause 1 message `content carries Custom content; only Comment content can be associated with several cases in one request.` and x-amzn-errortype `ValidationException` where the recording asserts a shaped error type.
Why: the caller is told its content type is the problem when the body is malformed, so it edits the wrong part of the request; the two distinct AWS failures (bad body vs unsupported type) are collapsed into one message and cannot be told apart.
Fix: the BatchCreateRelatedItem request deserialization/validation order - body-level validation must run first and emit the fixed `Invalid request body` message.
Traces: connectcases-batch-related-item-custom-string-length#task#10.

Cause 3 of 5 - BatchCreateRelatedItem: failedItems entry for a case that does not exist.
AWS: Smithy: BatchCreateRelatedItem output failedItems -> BatchCreateRelatedItemErrorEntryList, required; each BatchCreateRelatedItemErrorEntry carries caseIdentifier, errorCode and errorMessage (all required). A batch naming a case that does not exist returns HTTP 200 and reports that entry in failedItems with the errorMessage `The case could not be found` - the entire string is fixed text, interpolating no case id.
Emulator: HTTP 200 with the entry present but errorMessage `No case exists with the specified case ID.`
Why: a client that branches on, logs or surfaces the per-entry message of a partially-failed batch sees text AWS never returns. (The companion issue named above reports the identical wording defect on BatchUpdateCase's failedCases; this is the BatchCreateRelatedItem failedItems path, a separate entry constructor, and is not covered by it.)
Fix: the BatchCreateRelatedItem handler's failedItems entry construction (its per-entry error message table) must carry AWS's fixed case-not-found text.
Traces: connectcases-case-batch-and-search-request-bounds#task#5.

Cause 4 of 5 - CreateCaseRule: the field-options refusal drops its second clause.
AWS: Smithy: CreateCaseRule.rule -> CaseRuleDetails (union, required) with a `fieldOptions` member -> FieldOptionsCaseRule; modeled error ValidationException (client, httpError 400). When a fieldOptions rule names a parent field that does not exist, AWS refuses with HTTP 400 and a message of TWO semicolon-joined clauses: `The following field IDs provided in rule do not exist: <fieldId>; The following field options do not exist in field <fieldId>: <optionValue>` - fixed text `The following field IDs provided in rule do not exist: `, then `; The following field options do not exist in field `, then `: `, with the field id and the option value taken from the request's rule. Because the parent field does not exist, neither do the options the rule names on it, so BOTH clauses are reported in one message.
Emulator: HTTP 400 ValidationException with only the FIRST clause - the message stops after the field-ID list and never reports the unresolvable field options.
Why: the caller is told only half of what is wrong with its rule; after adding the missing field it hits a second refusal AWS would have reported up front, and a client matching the full two-clause message does not match at all.
Fix: the CreateCaseRule handler's validation of the fieldOptions rule must accumulate both the unknown-field-ID and the unknown-field-option findings into one message rather than returning after the first.
Traces: connectcases-case-rule-field-options-parent-field-id-length-bound#task#9.

Cause 5 of 5 - ListFieldOptions: the `values` constraint violation is reported against the wrong path and constraint form.
AWS: Smithy: ListFieldOptions.values -> ValuesList (httpQuery 'values') @length max 1, member -> Value @length max 100; modeled error ValidationException (client, httpError 400). A `values` entry longer than 100 characters is refused with HTTP 400 and the standard framework message `1 validation error detected: Value '[<theWholeList>]' at 'values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 0]` - AWS quotes the WHOLE list value in bracket form, names the containing member path `values`, and expresses the breach as a member-constraint set listing both the max and the min bound.
Emulator: HTTP 400 with `1 validation error detected: Value '<theSingleElement>' at 'values.1.member' failed to satisfy constraint: Member must have length less than or equal to 100` - it quotes only the offending element, uses an index path `values.1.member` AWS does not emit, and reports a single bound instead of the member-constraint set.
Why: the framework validation message is the one clients and operators parse most mechanically (path plus constraint text); an invented path and a reduced constraint form break any such parsing, and the index form additionally misreports WHICH element failed if the list ever holds more than one.
Fix: the shared request-constraint validator used by ListFieldOptions (its message formatter for list-member @length breaches) must render the containing member path and the member-constraint-set form, not a per-element indexed path.
Traces: connectcases-field-option-filter-and-event-field-bounds#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 323 steps, 26 mismatched). In every cause below the HTTP status matched and only the message text diverged.

Cause 1 - connectcases-batch-related-item-custom-string-length#task#9 (BatchCreateRelatedItem), status 400 both sides, cluster of 2 steps
  $.message expected: "The related item type 'custom' is not supported by this API."
  $.message actual:   'content carries Custom content; only Comment content can be associated with several cases in one request.'

Cause 2 - connectcases-batch-related-item-custom-string-length#task#10 (BatchCreateRelatedItem), status 400 both sides
  $.message expected: 'Invalid request body'
  $.message actual:   'content carries Custom content; only Comment content can be associated with several cases in one request.'
  $headers.x-amzn-errortype: shape_mismatch (expected a shaped error type, got 'ValidationException')

Cause 3 - connectcases-case-batch-and-search-request-bounds#task#5 (BatchCreateRelatedItem), status 200 both sides
  $.failedItems[0].errorMessage expected: 'The case could not be found'
  $.failedItems[0].errorMessage actual:   'No case exists with the specified case ID.'
  (AWS's message interpolates nothing; the errorCode itself matched)

Cause 4 - connectcases-case-rule-field-options-parent-field-id-length-bound#task#9 (CreateCaseRule), status 400 both sides
  $.message expected: 'The following field IDs provided in rule do not exist: <fieldId>; The following field options do not exist in field <fieldId>: hardware'
  $.message actual:   'The following field IDs provided in rule do not exist: <fieldId>'
  (<fieldId> is this run's 300-character 'ppp...' probe value and 'hardware' is the option value from the request; the two clauses and their fixed text are the requirement)

Cause 5 - connectcases-field-option-filter-and-event-field-bounds#task#6 (ListFieldOptions), status 400 both sides
  $.message expected: "1 validation error detected: Value '[Optvvv...w]' at 'values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 0]"
  $.message actual:   "1 validation error detected: Value 'Optvvv...w' at 'values.1.member' failed to satisfy constraint: Member must have length less than or equal to 100"
  (the 101-character 'Optvvv...w' string is this request's value; the bracketed list rendering, the path 'values' and the member-constraint set are the requirement)

## Steps to Reproduce
Common setup (as the fixtures do): CreateDomain, poll GetDomain until domainStatus is 'Active', CreateField/CreateTemplate(status='Active'), CreateCase for a case id.

Cause 1: call BatchCreateRelatedItem(domainId, cases=[{caseIdentifier:{caseId}}], content={custom:{fields:[{id:<fieldId>, value:{stringValue:'x'}}]}}). Observe the 400 ValidationException message.

Cause 2: same operation with a malformed request body (fixture connectcases-batch-related-item-custom-string-length, step task#10). Observe that the message is the Cause 1 content message rather than 'Invalid request body'.

Cause 3: call BatchCreateRelatedItem(domainId, cases=[{caseIdentifier:{caseId:<a random UUID that is not a case>}}], content={comment:{body:'...',contentType:'Text/Plain'}}). The call returns 200; inspect failedItems[0].errorMessage.

Cause 4: call CreateCaseRule(domainId, name, rule={fieldOptions:{defaultValue:..., conditions:[...]}}) whose rule names a parent field id that does not exist in the domain and option values on it. Observe that the 400 message carries only the first clause.

Cause 5: call ListFieldOptions(domainId, fieldId, values=['<a 101-character value>']). Observe the 400 validation message's quoted value, path and constraint text.
