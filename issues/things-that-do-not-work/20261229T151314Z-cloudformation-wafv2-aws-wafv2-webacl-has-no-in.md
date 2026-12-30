Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__wafv2.deploy-webacl-rename-denied-by-replace-stack-policy cloudformation__wafv2.deploy-webacl-scope-change-set-previews-replacement
Issue-Key: cloudformation__wafv2.deploy-webacl-rename-denied-by-replace-stack-policy|run#15|AssertionError|assert status == "UPDATE_COMPLETE", f"in-place edit under the policy ended {status!r}"
Issue-Key: cloudformation__wafv2.deploy-webacl-scope-change-set-previews-replacement|run#24|AssertionError|assert status == "UPDATE_COMPLETE", f"executed edit ended {status!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__wafv2: AWS::WAFv2::WebACL has no in-place update, so every in-place WebACL stack update rolls back

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: the AWS::WAFv2::WebACL resource provider refuses to change an existing web ACL's properties in place, so any UpdateStack that modifies one (rather than replacing it) ends UPDATE_ROLLBACK_COMPLETE.
AWS: an AWS::WAFv2::WebACL property change that is not a replacement (for example editing the ACL while a stack policy denies Update:Replace, or the in-place edit that accompanies a Scope change previewed as a replacement in the change set) is applied through WAFv2's UpdateWebACL on the same ACL id, and the stack ends UPDATE_COMPLETE with the resource UPDATE_COMPLETE.
Emulator: the resource ends UPDATE_FAILED and the stack ends UPDATE_ROLLBACK_COMPLETE. The reason the provider reports on sibling WAFv2 checks is explicit about the cause — "NotImplemented: this emulator does not change the properties of an existing AWS::WAFv2::WebACL in place; the resource was left as it is." — which is not a resource-handler failure reason AWS can produce (AWS's form is `Resource handler returned message: "<service message> (Service: Wafv2, Status Code: <code>, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: <code>)`, fixed text around values from the service response).
Why: no client can edit a WAFv2 web ACL through CloudFormation — a routine rule or description change reports a failed stack update and reverts, and a stack policy that forbids replacement makes the resource permanently unmodifiable. The reason text also leaks the emulator's own wording where AWS's handler message belongs.
Fix: the AWS::WAFv2::WebACL resource provider's update handler (wire it to WAFv2 UpdateWebACL with the ACL's LockToken) and the failure reason it reports.
Related open issues: 20261226T225300Z-cloudformation-wafv2-4-net-new-causes-aws-wafv2.md and 20261217T043256Z-cloudformation-wafv2-3-net-new-causes-aws-wafv2-6b7609.md report the same NotImplemented reason for other WAFv2 resources/checks; neither carries these two replay keys.
Traces: both failing check ids below.

## Evidence
cloudformation__wafv2.deploy-webacl-rename-denied-by-replace-stack-policy — AssertionError: in-place edit under the policy ended 'UPDATE_ROLLBACK_COMPLETE'.
cloudformation__wafv2.deploy-webacl-scope-change-set-previews-replacement — AssertionError: executed edit ended 'UPDATE_ROLLBACK_COMPLETE'.
The provider's reason on sibling WAFv2 checks: UPDATE_FAILED reasons ['NotImplemented: this emulator does not change the properties of an existing AWS::WAFv2::WebACL in place; the resource was left as it is.'].

## Steps to Reproduce
Replay the behavioral suite and re-run both check ids in trace_ids: deploy a stack with an AWS::WAFv2::WebACL, set a stack policy denying Update:Replace on it, then UpdateStack with an in-place property change and poll DescribeStackEvents/DescribeStacks — the resource must reach UPDATE_COMPLETE, not UPDATE_FAILED; repeat the in-place edit that accompanies a Scope change previewed as a replacement.
