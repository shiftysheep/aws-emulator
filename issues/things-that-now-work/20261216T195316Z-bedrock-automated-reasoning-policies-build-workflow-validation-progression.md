Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.build-workflow-without-source-content-rejected bedrock.fidelity-report-build-without-definition-rejected bedrock.import-policy-unknown-definition-format-version-rejected bedrock.iterative-refine-without-policy-definition-rejected bedrock.refine-policy-ingest-content-annotation-rejected bedrock.ingested-source-document-returned-with-fidelity-report bedrock.third-build-workflow-on-policy-rejected bedrock.build-annotations-workflow-id-past-length-bound-rejected bedrock.delete-build-workflow-id-past-length-bound-rejected bedrock.cancel-build-workflow-versioned-policy-arn-rejected bedrock.reasoning-policy-rule-naming-undeclared-variable-rejected bedrock.unforced-policy-delete-with-test-case-rejected bedrock.unforced-policy-delete-with-version-rejected bedrock.forced-reasoning-policy-delete-proceeds-while-guardrail-uses-version bedrock.forced-policy-delete-removes-versions-and-test-cases bedrock.automated-reasoning-policy-unfiltered-list-dates-draft-by-latest-version bedrock.iterative-refinement-without-documents-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.build-workflow-without-source-content-rejected|_rejection#5|AssertionError|raise AssertionError(f"the request should have been refused, but it returned {answer!r}")
Issue-Key: bedrock.fidelity-report-build-without-definition-rejected|run#7|AssertionError|raise AssertionError("a fidelity build with no definition on the policy or in the request was started")
Issue-Key: bedrock.import-policy-unknown-definition-format-version-rejected|_refusal#4|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded with {answer!r}")
Issue-Key: bedrock.iterative-refine-without-policy-definition-rejected|_refusal#6|AssertionError|raise AssertionError(f"the start was accepted where a refusal was expected: {answer!r}")
Issue-Key: bedrock.refine-policy-ingest-content-annotation-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected the start to be refused, but it was accepted: {result!r}")
Issue-Key: bedrock.ingested-source-document-returned-with-fidelity-report|_until_ended#8|AssertionError|raise AssertionError(f"build workflow still {seen['status']!r} when the check ran out of time")
Issue-Key: bedrock.third-build-workflow-on-policy-rejected|_await_build#11|Timeout|return seen
Issue-Key: bedrock.build-annotations-workflow-id-past-length-bound-rejected|run#17|AssertionError|assert long_arn == ("ValidationException", 400, "The provided ARN is invalid."), (
Issue-Key: bedrock.delete-build-workflow-id-past-length-bound-rejected|run#17|AssertionError|assert long_arn == ("ValidationException", 400, "The provided ARN is invalid."), (
Issue-Key: bedrock.cancel-build-workflow-versioned-policy-arn-rejected|run#10|AssertionError|assert code == "ValidationException", f"cancel through {versioned!r} answered {code!r}: {message!r}"
Issue-Key: bedrock.reasoning-policy-rule-naming-undeclared-variable-rejected|run#12|AssertionError|assert got == expected, f"a rule naming an undeclared variable: expected {expected!r}, got {got!r}"
Issue-Key: bedrock.unforced-policy-delete-with-test-case-rejected|run#7|AssertionError|assert refused == want, f"unforced delete with a live test case: expected {want!r}, got {refused!r}"
Issue-Key: bedrock.unforced-policy-delete-with-version-rejected|run#10|AssertionError|assert refused == want, f"unforced delete with a live version: expected {want!r}, got {refused!r}"
Issue-Key: bedrock|DeleteAutomatedReasoningPolicy|ResourceInUseException
Issue-Key: bedrock.forced-policy-delete-removes-versions-and-test-cases|run#20|AssertionError|assert case_gone == want_case, (
Issue-Key: bedrock.automated-reasoning-policy-unfiltered-list-dates-draft-by-latest-version|run#23|Timeout|time.sleep(2.0)
Issue-Key: bedrock.iterative-refinement-without-documents-rejected|run#9|AssertionError|assert got == expected, f"refinement without documents: expected {expected!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Bedrock automated-reasoning policies: build-workflow validation, progression, ARN handling and delete semantics diverge (10 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomatedReasoningPolicyBuildWorkflow

## Description
Ten net-new root causes in the Bedrock automated-reasoning control plane. All ten must be closed before submitting.

Cause 1 of 10: StartAutomatedReasoningPolicyBuildWorkflow accepts requests AWS refuses.
AWS: the start is validated against the buildWorkflowType before any work is scheduled - a request with no sourceContent at all, a FIDELITY_REPORT build with no policy definition on the policy or in the request, an IMPORT_POLICY build whose policyDefinition names an unknown definition format version, an iterative-refinement build with no policy definition (ValidationException "Invalid content for workflow type."), and a refinement build carrying ingest-content annotations are each refused with ValidationException and no workflow is created.
Emulator: every one of them returns HTTP 200 with a policyArn and a freshly minted buildWorkflowId.
Why: a client gets a workflow id for a build AWS would never start, then polls a workflow that can only be meaningless.
Fix: StartAutomatedReasoningPolicyBuildWorkflow request validation (source content vs workflow type).
Traces: bedrock.build-workflow-without-source-content-rejected, bedrock.fidelity-report-build-without-definition-rejected, bedrock.import-policy-unknown-definition-format-version-rejected, bedrock.iterative-refine-without-policy-definition-rejected, bedrock.refine-policy-ingest-content-annotation-rejected

Cause 2 of 10: build workflows never leave SCHEDULED.
AWS: a started build workflow progresses to a terminal status (COMPLETED, or FAILED/CANCELLED) and its assets/annotations then read back.
Emulator: GetAutomatedReasoningPolicyBuildWorkflow keeps reporting 'SCHEDULED'; both checks ran out of budget waiting for a terminal status.
Why: nothing downstream of a build - annotations, result assets, fidelity reports, the per-policy concurrent-build limit - can ever be exercised, and client waiters hang.
Fix: the automated-reasoning build-workflow state machine (SCHEDULED -> RUNNING -> COMPLETED).
Traces: bedrock.ingested-source-document-returned-with-fidelity-report, bedrock.third-build-workflow-on-policy-rejected

Cause 3 of 10: a malformed policyArn is reported as Smithy constraint violations.
AWS: a policyArn that is not an ARN (e.g. 2049 'a' characters) is refused with ValidationException, HTTP 400 and the message "The provided ARN is invalid." - fixed text, no variable parts.
Emulator: "2 validation errors detected: Value '<arn>' at 'policyArn' failed to satisfy constraint: ..." (length and pattern reported separately).
Why: clients cannot distinguish a bad ARN from a shape error, and the message leaks the whole 2049-character value.
Fix: policyArn parsing/validation shared by the automated-reasoning handlers.
Traces: bedrock.build-annotations-workflow-id-past-length-bound-rejected, bedrock.delete-build-workflow-id-past-length-bound-rejected

Cause 4 of 10: a version-suffixed policy ARN is not refused.
AWS: CancelAutomatedReasoningPolicyBuildWorkflow with policyArn carrying a ':<version>' suffix is refused with ValidationException "PolicyArn: +<policyArn> should not contain version." (fixed text; the ARN comes from the request) and the workflow keeps running.
Emulator: ResourceNotFoundException "Build WorkflowExecution not found".
Why: a client passing a versioned ARN is told its workflow does not exist and may recreate work that is still running.
Fix: policyArn parsing in the build-workflow handlers (reject a version suffix before the workflow lookup).
Traces: bedrock.cancel-build-workflow-versioned-policy-arn-rejected

Cause 5 of 10: an invalid policy definition is refused with a generic message.
AWS: a rule whose expression names a variable that is not declared is refused with ValidationException and the message 'Rule "<ruleId>" uses a name that is not defined or does not evaluate to a boolean value.' - fixed text with the offending rule id from the request.
Emulator: ValidationException "Policy is not valid."
Why: the caller cannot tell which rule is wrong, so the message carries none of the diagnostic AWS provides.
Fix: automated-reasoning policy-definition semantic validation.
Traces: bedrock.reasoning-policy-rule-naming-undeclared-variable-rejected

Cause 6 of 10: unforced DeleteAutomatedReasoningPolicy refusal messages are wrong.
AWS: deleting a policy that still has test cases without force=true is refused with ValidationException "There are test cases that have not been deleted."; one that still has versions with "Cannot delete policy with existing versions." Both are fixed text with no variable parts.
Emulator: "There are test case that have not been deleted." and "There are policy version that have not been deleted."
Why: clients matching the refusal cannot recognise either case; the first also reads as ungrammatical non-AWS text.
Fix: DeleteAutomatedReasoningPolicy pre-delete checks' error text.
Traces: bedrock.unforced-policy-delete-with-test-case-rejected, bedrock.unforced-policy-delete-with-version-rejected

Cause 7 of 10: force=true delete is refused while a guardrail references the policy.
AWS: DeleteAutomatedReasoningPolicy with force=true removes the policy together with its versions and test cases even when a guardrail still references a version.
Emulator: ResourceInUseException "automated reasoning policy <policyArn> is referenced by guardrail <guardrailId>, so it cannot be deleted".
Why: force has no effect, so a client cannot tear down a policy without first editing every guardrail - teardown paths and test fixtures deadlock.
Fix: DeleteAutomatedReasoningPolicy handler (honour force over the in-use check).
Traces: bedrock.forced-reasoning-policy-delete-proceeds-while-guardrail-uses-version

Cause 8 of 10: reads of a deleted policy's children use the wrong not-found text.
AWS: GetAutomatedReasoningPolicyTestCase after the policy is force-deleted answers ResourceNotFoundException "Policy was not found".
Emulator: ResourceNotFoundException "Policy does not exist" (the text AWS uses for GetAutomatedReasoningPolicy itself).
Why: one not-found string is used for every automated-reasoning read, so clients cannot key on the per-operation wording.
Fix: the test-case read handler's not-found error text.
Traces: bedrock.forced-policy-delete-removes-versions-and-test-cases

Cause 9 of 10: ListAutomatedReasoningPolicies rows never agree with the read.
AWS: the unfiltered listing's row for a policy agrees with GetAutomatedReasoningPolicy on the compared fields (the DRAFT row is dated by its latest version) within seconds.
Emulator: the listed row never matched the read and the check exhausted its 60s budget.
Why: a client that lists to find a policy and then reads it sees contradictory metadata, so listing cannot be used as an index.
Fix: ListAutomatedReasoningPolicies summary projection / policy state (the fields the summary derives from the latest version).
Traces: bedrock.automated-reasoning-policy-unfiltered-list-dates-draft-by-latest-version

Cause 10 of 10: the union member is dropped from the validation path.
AWS: an iterative-refinement build with no documents is refused with "1 validation error detected: Value at 'sourceContent.workflowContent.iterativeRefinementContent.documents' failed to satisfy constraint: Member must not be null" - the path names the workflowContent union member that was supplied.
Emulator: "1 validation error detected: Value null at 'sourceContent.workflowContent.documents' failed to satisfy constraint: Member must not be null" - the union member is missing from the path (and it also carries the stray "null" reported separately).
Why: the path does not identify the member the client sent, so automated request-repair and message matching both fail.
Fix: the request-validation path builder for union members in StartAutomatedReasoningPolicyBuildWorkflow.
Traces: bedrock.iterative-refinement-without-documents-rejected

## Evidence
Cause 1: all five starts returned HTTP 200 with a buildWorkflowId (e.g. policyArn .../00000168u6ov buildWorkflowId 800dc9b9-c195-429a-8c16-1cb2e55f3dd8; .../0000015lrghx 39b43fe3-...; .../000001fcu9ea b4fa8993-...; .../000001g0vuby 1404f8ed-...); iterative-refine expected ('ValidationException', 'Invalid content for workflow type.').
Cause 2: ingested-source-document-returned-with-fidelity-report - "build workflow still 'SCHEDULED' when the check ran out of time"; third-build-workflow-on-policy-rejected - check timed out after 60s while awaiting COMPLETED.
Cause 3: got ('ValidationException', 400, "2 validation errors detected: Value 'aaaa...' at 'policyArn' failed to satisfy constraint: ..."), expected ('ValidationException', 400, 'The provided ARN is invalid.').
Cause 4: got ('ResourceNotFoundException', 'Build WorkflowExecution not found') for policyArn 'arn:aws:bedrock:us-west-2:<account>:automated-reasoning-policy/0000018yk822:1', expected ValidationException 'PolicyArn: +<arn> should not contain version.'
Cause 5: got ('ValidationException', 'Policy is not valid.'), expected ('ValidationException', 'Rule "GATE00000001" uses a name that is not defined or does not evaluate to a boolean value.').
Cause 6: got 'There are test case that have not been deleted.' (expected 'There are test cases that have not been deleted.') and 'There are policy version that have not been deleted.' (expected 'Cannot delete policy with existing versions.').
Cause 7: DeleteAutomatedReasoningPolicy(force=True) raised ResourceInUseException: automated reasoning policy arn:...:automated-reasoning-policy/0000017xo83v is referenced by guardrail 0000018sr9ee, so it cannot be deleted.
Cause 8: got ('ResourceNotFoundException', 'Policy does not exist'), expected ('ResourceNotFoundException', 'Policy was not found').
Cause 9: check timed out after 60.0s polling the listing row against GetAutomatedReasoningPolicy.
Cause 10: got "1 validation error detected: Value null at 'sourceContent.workflowContent.documents' failed to satisfy constraint: Member must not be null", expected "1 validation error detected: Value at 'sourceContent.workflowContent.iterativeRefinementContent.documents' failed to satisfy constraint: Member must not be null".

## Steps to Reproduce
Cause 1: CreateAutomatedReasoningPolicy, then StartAutomatedReasoningPolicyBuildWorkflow with (a) no sourceContent, (b) buildWorkflowType=FIDELITY_REPORT on a policy with no definition, (c) IMPORT_POLICY with an unknown definition format version, (d) iterative refinement with no policyDefinition, (e) a refinement build carrying ingest-content annotations.
Cause 2: start an INGEST_CONTENT build and poll GetAutomatedReasoningPolicyBuildWorkflow for a terminal status.
Cause 3: GetAutomatedReasoningPolicyAnnotations / DeleteAutomatedReasoningPolicyBuildWorkflow with policyArn='a'*2049.
Cause 4: start a build, then CancelAutomatedReasoningPolicyBuildWorkflow with policyArn=<policyArn>+':1'.
Cause 5: CreateAutomatedReasoningPolicy with a definition whose rule expression names an undeclared variable.
Cause 6: create a policy with a test case (resp. a version) and call DeleteAutomatedReasoningPolicy without force.
Cause 7: create a policy, publish a version, point a guardrail at it, then DeleteAutomatedReasoningPolicy(force=True).
Cause 8: force-delete a policy that had a test case, then GetAutomatedReasoningPolicyTestCase on it.
Cause 9: create a policy, publish a version, then compare the ListAutomatedReasoningPolicies row with GetAutomatedReasoningPolicy.
Cause 10: StartAutomatedReasoningPolicyBuildWorkflow with sourceContent.workflowContent.iterativeRefinementContent present but documents omitted.
