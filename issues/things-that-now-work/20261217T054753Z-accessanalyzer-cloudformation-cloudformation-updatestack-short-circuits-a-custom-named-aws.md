Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: accessanalyzer__cloudformation.deploy-accessanalyzer-named-analyzer-type-change-rejected
Issue-Key: accessanalyzer__cloudformation.deploy-accessanalyzer-named-analyzer-type-change-rejected|run#25|AssertionError|assert states == expected, f"the analyzer's update rows {pinned!r}"
Issue-Finder-Service: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer com.amazonaws.cloudformation#CloudFormation
Issue-Commit: bc8b625f1f3b1b063daeb9945a737bde908b5219

# cloudformation UpdateStack short-circuits a custom-named AWS::AccessAnalyzer::Analyzer replacement instead of attempting it and failing AlreadyExists

> _Note: this issue was identified against the code base at commit `bc8b625f1f3b1b063daeb9945a737bde908b5219`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: an UpdateStack whose only change requires replacing a resource carrying a custom (explicitly specified) physical name is refused by a pre-check, so the replacement is never attempted and the resource's event rows are wrong.
Operation: UpdateStack (and the resource event rows DescribeStackEvents then reports) for a stack holding one AWS::AccessAnalyzer::Analyzer with an explicit AnalyzerName and a Type change (ACCOUNT -> ACCOUNT_UNUSED_ACCESS).
AWS: recorded behavior only (the model carries no rule about replacement of custom-named resources). The recording shows CloudFormation ACTUALLY ATTEMPTING the replacement: the change set previews the Pinned resource as Action=Modify, Replacement=True, Details target (Properties, Type, Always) — which the emulator already reproduces — and the update then emits exactly four resource status rows for that logical id, in order: UPDATE_IN_PROGRESS, UPDATE_FAILED, UPDATE_COMPLETE, DELETE_COMPLETE. The UPDATE_FAILED row's ResourceStatusReason is a resource-handler error of the fixed form "Resource handler returned message: <handler message> (RequestToken: <uuid>, HandlerErrorCode: AlreadyExists)" — its fixed parts are the "Resource handler returned message: " prefix and the " (RequestToken: ..., HandlerErrorCode: ...)" suffix, its variable parts are the handler's own message, the per-run request token, and the handler error code, which here must be AlreadyExists because the replacement's create reuses the name the still-present analyzer holds. The stack ends UPDATE_ROLLBACK_COMPLETE with the original analyzer intact (same ARN, same createdAt, type still ACCOUNT).
Emulator: the update never reaches the resource handler. It emits only two rows for the resource — UPDATE_FAILED with the reason "CloudFormation cannot update a stack when a custom-named resource requires replacing. Rename <name> and update the stack again." followed by UPDATE_COMPLETE "Resource skipped during UpdateRollback". Both UPDATE_IN_PROGRESS and the rollback's DELETE_COMPLETE row are missing, and the failure reason is a stack-level pre-check refusal instead of a HandlerErrorCode: AlreadyExists resource-handler error.
Why: a client reading stack events to learn WHY an update rolled back is told the wrong cause — it sees a rename instruction rather than the name collision the provisioning handler reported — and cannot match the reason against the "Resource handler returned message: ... HandlerErrorCode: X" shape it parses for every other failure. Tooling that counts or waits on per-resource transitions (UPDATE_IN_PROGRESS before a failure, DELETE_COMPLETE for the replacement cleaned up by the rollback) sees a transition sequence that never occurs on AWS.
Fix: the CloudFormation update engine's replacement path — stop pre-refusing a replacement merely because the resource has a custom name; drive the normal replace sequence (emit UPDATE_IN_PROGRESS, invoke the resource handler's create, surface its failure as the "Resource handler returned message: ... (RequestToken: ..., HandlerErrorCode: AlreadyExists)" reason on UPDATE_FAILED, then emit the rollback's UPDATE_COMPLETE and DELETE_COMPLETE rows). The AccessAnalyzer Analyzer resource's create must answer AlreadyExists when the analyzer name is taken.
Traces: accessanalyzer__cloudformation.deploy-accessanalyzer-named-analyzer-type-change-rejected.

## Evidence
accessanalyzer__cloudformation.deploy-accessanalyzer-named-analyzer-type-change-rejected:
  expected resource status rows for logical id Pinned: ['UPDATE_IN_PROGRESS', 'UPDATE_FAILED', 'UPDATE_COMPLETE', 'DELETE_COMPLETE'], with the UPDATE_FAILED reason matching ^Resource handler returned message: .* \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)$ and code == 'AlreadyExists'
  actual rows: [('UPDATE_FAILED', 'CloudFormation cannot update a stack when a custom-named resource requires replacing. Rename sim2real-cfnaa-pin-an-b0accad85d43 and update the stack again.'), ('UPDATE_COMPLETE', 'Resource skipped during UpdateRollback')]
  harness: AssertionError: the analyzer's update rows [...]

Passing parts of the same check that pin the surrounding behavior: the stack reaches CREATE_COMPLETE, the change set previews ('Modify', 'True', {('Properties','Type','Always')}), and the update's final stack status is UPDATE_ROLLBACK_COMPLETE. The analyzer name quoted above is a per-run generated value, not part of the required message.

## Steps to Reproduce
1. Ensure no ACCOUNT analyzer holds the account/Region slot.
2. CreateStack with a template whose only resource is Pinned: AWS::AccessAnalyzer::Analyzer with Properties AnalyzerName=<N>, Type=ACCOUNT, Tags=[{Key: sim2real-note, Value: one}]; wait for CREATE_COMPLETE.
3. CreateChangeSet(ChangeSetType=UPDATE) with the same template but Type=ACCOUNT_UNUSED_ACCESS — the Pinned change previews Action=Modify, Replacement=True, Details target (Properties, Type, Always).
4. UpdateStack with that retyped template and wait for a terminal status (expect UPDATE_ROLLBACK_COMPLETE).
5. DescribeStackEvents and list (ResourceStatus, ResourceStatusReason) for LogicalResourceId=Pinned since the update started: expect the four rows above with a HandlerErrorCode: AlreadyExists reason on UPDATE_FAILED; the emulator reports only two rows with the custom-name pre-check reason.
6. GetAnalyzer(analyzerName=N) must still report type ACCOUNT with the original ARN and createdAt.
