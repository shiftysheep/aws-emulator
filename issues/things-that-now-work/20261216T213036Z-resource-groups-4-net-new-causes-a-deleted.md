Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resource-groups.cloudformation-query-reports-deleted-stack resource-groups.create-group-application-fields-on-a-tag-query-group-rejected resource-groups.tag-beyond-fifty-per-group-rejected resource-groups.untag-reserved-aws-prefix-key-rejected
Issue-Shape-Id: com.amazonaws.resourcegroups#Ardi
Issue-Key: resource-groups.cloudformation-query-reports-deleted-stack|run#22|AssertionError|assert len(errors) == 1, f"expected one QueryErrors entry for the deleted stack, got {errors!r}"
Issue-Key: resource-groups.create-group-application-fields-on-a-tag-query-group-rejected|_refusal#4|AssertionError|raise AssertionError(f"expected a refusal, but the call answered {answer!r}")
Issue-Key: resource-groups.tag-beyond-fifty-per-group-rejected|run#18|AssertionError|assert message == f"Only {_LIMIT} tags allowed per group", f"a 51st tag key gave {message!r}"
Issue-Key: resource-groups.untag-reserved-aws-prefix-key-rejected|run#18|AssertionError|assert sorted(removed["Keys"]) == ["goner", "never-set"], f"Untag echoed {removed['Keys']!r}"
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.resourcegroups#Ardi
Issue-Commit: 0ce43f3add2f0bcbdf9a5ad490bf1193417232c4

# resource-groups: 4 net-new causes — a deleted stack produces no QueryErrors entry, CreateGroup accepts application-group fields on a tag-query group, and the tag-limit refusal and Untag echo diverge

> _Note: this issue was identified against the code base at commit `0ce43f3add2f0bcbdf9a5ad490bf1193417232c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGroupResources

## Description
Four net-new root causes in the resource-groups emulator. All four must be closed before submitting. Cause 3 is adjacent to the already-fixed 20261128T154631Z-resource-groups-tag-sync-and-tagging-error-responses.md (which corrected the Tag reserved-prefix message) but concerns a different Tag refusal — the per-group tag cap — which that issue never covered; cause 4 is a response-shape defect in Untag, not a refusal, so neither is a reopening.

Cause 1 of 4 — ListGroupResources on a CLOUDFORMATION_STACK_1_0 group whose stack has been deleted reports an empty result with no QueryErrors entry.
AWS: Smithy — ListGroupResourcesOutput.QueryErrors is a list of QueryError{ErrorCode, Message}, and QueryErrorCode is an enum whose values include CLOUDFORMATION_STACK_INACTIVE. When the group's query names a stack that is no longer active, the call still answers HTTP 200 but with Resources == [] and exactly ONE QueryErrors entry: ErrorCode "CLOUDFORMATION_STACK_INACTIVE" and the fixed message "The specified CloudFormation stack cannot have the following statuses: DELETE_COMPLETE, ROLLBACK_COMPLETE, CREATE_FAILED." (no variable parts). The group itself survives — GetGroupQuery still reports the StackIdentifier of the deleted stack.
Emulator: after the stack is deleted, ListGroupResources answers 200 with Resources == [] and QueryErrors == [] — the unresolvable query is reported as an empty group rather than as a query error.
Why: a client cannot distinguish "this group legitimately has no members" from "this group's stack is gone and membership could not be resolved"; monitoring and drift tooling that keys on QueryErrors/CLOUDFORMATION_STACK_INACTIVE never fires.
Fix: the ListGroupResources handler's CLOUDFORMATION_STACK_1_0 resolution — when the referenced stack is absent or in a non-active status it must append the CLOUDFORMATION_STACK_INACTIVE QueryError (with AWS's message) instead of yielding no members silently.
Traces: resource-groups.cloudformation-query-reports-deleted-stack.

Cause 2 of 4 — CreateGroup accepts the application-group fields Criticality, Owner and DisplayName on a tag-query group, creates the group, and echoes them back.
AWS: Smithy — CreateGroupInput declares Criticality (integer, range 1..10, documented as "The critical rank of the application group"), Owner (length 0..300) and DisplayName (length 0..300) alongside ResourceQuery, and BadRequestException (httpError 400) is modeled. These three members belong to application groups only: supplied together with a ResourceQuery of Type TAG_FILTERS_1_0 the request is refused with code BadRequestException and the fixed message "Unsupported parameter for this operation" (no variable parts), and NOTHING is created — a following GetGroup on the name answers NotFoundException "The specified group does not exist". The same request without those members succeeds, and the resulting group reports none of them.
Emulator: CreateGroup answers HTTP 200 and creates the group, returning Group {GroupArn, Name, Description, Criticality: 2} — the unsupported member is not only accepted but persisted and echoed on the Group.
Why: a caller mixing application-group fields into a tag-query group gets a group AWS would have refused, and then reads a Criticality/Owner/DisplayName from a group type that cannot carry them, so client code branches on application-group semantics that do not exist.
Fix: CreateGroup's input validation in the resource-groups handler — reject Criticality/Owner/DisplayName whenever the request carries a ResourceQuery (non-application group) with BadRequestException "Unsupported parameter for this operation", before any state is written; and keep those members off the Group response for such groups.
Traces: resource-groups.create-group-application-fields-on-a-tag-query-group-rejected.

Cause 3 of 4 — the per-group 50-tag cap is refused with the emulator's own prose instead of AWS's message.
AWS: recorded behavior only for the text; the Resource Groups quota is 50 tags per group (https://docs.aws.amazon.com/general/latest/gr/arg.html) and Tag (PUT /resources/{Arn}/tags) models BadRequestException (httpError 400). A Tag request that would push the group past 50 distinct keys is refused whole with code BadRequestException and the message "Only 50 tags allowed per group" — fixed text whose only variable part is the limit itself; the request changes nothing (keys it would also have overwritten are left untouched), while a Tag that only overwrites existing keys at the limit succeeds and the extra key lands once a key is removed with Untag.
Emulator: the correct code BadRequestException and 400, but the message is "this emulator holds at most 50 tags per resource group; remove a tag before adding another" — the emulator's own sentence, which also announces itself as an emulator.
Why: clients and test suites that match or surface the AWS service message do not match, and emulator-specific prose leaks into client logs and user-facing errors.
Fix: the Tag handler's tag-count validation error construction in resource-groups.
Traces: resource-groups.tag-beyond-fifty-per-group-rejected.

Cause 4 of 4 — Untag echoes only the keys that were actually present, dropping requested keys that were not set.
AWS: Smithy — UntagOutput carries Arn and Keys (TagKeyList). Untag is idempotent over absent keys: the response's Keys echoes EVERY key named in the request, including one the group never carried, and Arn echoes the request's Arn. Only the removals are applied; naming an unknown key is not an error.
Emulator: Untag(Keys=[<present key>, <absent key>]) answers with Keys == [<present key>] only — the absent key is filtered out of the echo.
Why: a client that reconciles the returned Keys against the keys it asked to remove concludes the request was partially applied and retries or reports a failure, when in fact the end state is correct.
Fix: the Untag handler's response construction — echo the request's Keys verbatim rather than the subset that existed in state.
Traces: resource-groups.untag-reserved-aws-prefix-key-rejected (the aws:-prefix refusal asserted earlier in the same check passed; the failure is on the following successful Untag).

## Evidence
All four checks are mismatches from suite simparity-behavioral-aws-v1 (service heading: resource-groups, 25/29 passed).

Cause 1 — cloudformation-query-reports-deleted-stack: AssertionError: expected one QueryErrors entry for the deleted stack, got []. Expected QueryErrors == [{'ErrorCode': 'CLOUDFORMATION_STACK_INACTIVE', 'Message': 'The specified CloudFormation stack cannot have the following statuses: DELETE_COMPLETE, ROLLBACK_COMPLETE, CREATE_FAILED.'}] with Resources == []. The live-stack half of the check passed (the group resolved to exactly its one AWS::SQS::Queue with no QueryErrors).

Cause 2 — create-group-application-fields-on-a-tag-query-group-rejected: AssertionError: expected a refusal, but the call answered {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'Group': {'GroupArn': 'arn:aws:resource-groups:<region>:<account>:group/<name>', 'Name': '<name>', 'Description': 'intake services', 'Criticality': 2}, 'ResourceQuery': {'Type': 'TAG_FILTERS_1_0', ...}, 'Tags': {...}}. Expected ('BadRequestException', 'Unsupported parameter for this operation') for each of Criticality=2, Owner='intake-team', DisplayName='Intake Übersicht', followed by GetGroup answering ('NotFoundException', 'The specified group does not exist').

Cause 3 — tag-beyond-fifty-per-group-rejected: AssertionError: a 51st tag key gave 'this emulator holds at most 50 tags per resource group; remove a tag before adding another'; expected 'Only 50 tags allowed per group'. The code (BadRequestException) matched and the fill-to-50 and overwrite-at-the-limit steps passed.

Cause 4 — untag-reserved-aws-prefix-key-rejected: AssertionError: Untag echoed ['goner']; expected sorted(Keys) == ['goner', 'never-set'] for Untag(Keys=['goner','never-set']) where only 'goner' was set.

## Steps to Reproduce
1. Boot the emulator and replay suite simparity-behavioral-aws-v1.
2. Cause 1: CreateStack a template containing one SQS queue; CreateGroup with ResourceQuery Type CLOUDFORMATION_STACK_1_0 and Query {"ResourceTypeFilters": ["AWS::AllSupported"], "StackIdentifier": <StackId>}; confirm ListGroupResources lists the queue with QueryErrors []; DeleteStack and wait for DELETE_COMPLETE; call ListGroupResources again. The emulator answers Resources [] / QueryErrors []; AWS answers Resources [] plus one CLOUDFORMATION_STACK_INACTIVE QueryError. GetGroupQuery must still report the deleted stack's identifier.
3. Cause 2: CreateGroup(Name=..., Description='intake services', ResourceQuery={'Type':'TAG_FILTERS_1_0', 'Query': ...}, Criticality=2) — and likewise with Owner or DisplayName. The emulator returns 200 and a Group carrying Criticality; AWS returns BadRequestException "Unsupported parameter for this operation" and creates nothing. The same request without those members must succeed and report none of them.
4. Cause 3: create a tag-query group, Tag it up to 50 distinct keys, then Tag with one new key plus an overwrite of an existing key. The emulator refuses with BadRequestException but the message "this emulator holds at most 50 tags per resource group; remove a tag before adding another"; AWS's message is "Only 50 tags allowed per group". Neither key may be applied; after Untag of one key the same Tag must succeed.
5. Cause 4: create a group tagged {sim2real:..., keeper:'stays', goner:'leaves'} and call Untag(Arn=<group ARN>, Keys=['goner','never-set']). The emulator echoes Keys ['goner']; AWS echoes both requested keys (and GetTags afterwards shows only sim2real and keeper in both cases).
