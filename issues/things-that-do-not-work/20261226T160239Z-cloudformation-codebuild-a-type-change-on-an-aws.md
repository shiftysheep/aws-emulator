Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group
Issue-Key: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group|run#19|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 8bae2821b7e6098ddb3ca3c2f040ced8c4ab49d9

# cloudformation__codebuild: a Type change on an AWS::CodeBuild::ReportGroup rolls the stack back with an emulator-authored NotImplemented reason instead of replacing the group

> _Note: this issue was identified against the code base at commit `8bae2821b7e6098ddb3ca3c2f040ced8c4ab49d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
1 cause.

Cause 1 of 1: changing an auto-named AWS::CodeBuild::ReportGroup's Type is not treated as a replacement — the resource goes UPDATE_FAILED with an emulator-authored reason and the stack ends UPDATE_ROLLBACK_COMPLETE.
AWS: recorded behavior — AWS::CodeBuild::ReportGroup's Type is a create-only property, so an update that changes it (TEST -> CODE_COVERAGE) forces a replacement: CloudFormation creates a NEW report group of the new type under a newly generated physical name, swaps Ref and Fn::GetAtt Arn to the new group's ARN, then issues DELETE_IN_PROGRESS/DELETE_COMPLETE events for the OLD physical id, and the stack ends UPDATE_COMPLETE. Afterwards BatchGetReportGroups reads the new ARN with type CODE_COVERAGE, and the old ARN reads back under reportGroupsNotFound; ListReportGroups lists the new ARN exactly once and no longer lists the old one. Smithy (CodeBuild) ReportGroup.type is a create-time property of the group — CodeBuild has no API that mutates it in place, which is why CloudFormation must replace.
Emulator: the update does not replace. The Group resource is reported UPDATE_FAILED with ResourceStatusReason "NotImplemented: this emulator does not change the properties of an existing AWS::CodeBuild::ReportGroup in place; the resource was left as it is." — emulator-authored text that announces the emulator itself — and the stack ends UPDATE_ROLLBACK_COMPLETE (observed decisive rows: Group CREATE_COMPLETE, stack CREATE_COMPLETE, Group UPDATE_FAILED, stack UPDATE_ROLLBACK_COMPLETE), leaving the original TEST group in place and the stack's outputs unchanged.
Why: a deployer that changes a report group's Type gets a rolled-back stack instead of the new group, and the failure reason tells it nothing actionable (no HandlerErrorCode, no service-side cause), so an automated pipeline cannot distinguish an unsupported change from a transient failure and simply stalls on an update AWS completes. The sibling fixed issue 20261111T111216Z-cloudformation-codebuild-in-place-update-of-aws-codebuild-project-is.md removed exactly this reason for AWS::CodeBuild::Project; the ReportGroup handler still emits it.
Related open issue: 20261217T015810Z-cloudformation-codebuild-an-aws-codebuild-reportgroup-s-ref.md describes the Ref/ARN projection of a replaced report group and the AlreadyExists reason for a CUSTOM-NAMED group's Type change; it does not carry this check's replay key (the check now fails earlier, on the stack's terminal status being UPDATE_ROLLBACK_COMPLETE rather than on a downstream ARN assertion), so this replacement-path cause is filed net-new and must be closed on the check below.
Fix: the AWS::CodeBuild::ReportGroup resource handler's update path in the CloudFormation resource registry — classify Type (and Name) as create-only, drive the create-new/swap-refs/delete-old replacement sequence, and emit the DELETE_* events for the replaced physical id.
Traces: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service cloudformation__codebuild — 1 surviving mismatch of 2 failures (deploy-cfn-codebuild-reportgroup-custom-named-type-change-rejected is marked OWNED by 20261217T015810Z-cloudformation-codebuild-an-aws-codebuild-reportgroup-s-ref.md and skipped).
- deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group: "AssertionError: Type-changing update ended 'UPDATE_ROLLBACK_COMPLETE': [('Group', 'CREATE_COMPLETE'), ('sim2real-xsvc-rgtype-<id>', 'CREATE_COMPLETE'), ('Group', 'UPDATE_FAILED'), ('sim2real-xsvc-rgtype-<id>', 'UPDATE_ROLLBACK_COMPLETE')]" — the check asserts UPDATE_COMPLETE after UpdateStack with Type CODE_COVERAGE.
- The sibling check in this same service records the resource's reason verbatim: ['NotImplemented: this emulator does not change the properties of an existing AWS::CodeBuild::ReportGroup in place; the resource was left as it is.'], which is the reason this stack rolls back.
Expected after the update (per the check): Ref == GetAtt Arn == a NEW report-group ARN != the first one, DescribeStackResource PhysicalResourceId equal to it, a final DELETE_COMPLETE event for the old physical id, BatchGetReportGroups(new) type CODE_COVERAGE, and the old ARN under reportGroupsNotFound.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with a single AWS::CodeBuild::ReportGroup (Type TEST, no Name, ExportConfig NO_EXPORT) and outputs Ref and Fn::GetAtt Arn; wait for CREATE_COMPLETE.
3. UpdateStack with the same template but Type CODE_COVERAGE and wait for a terminal status — the stack ends UPDATE_ROLLBACK_COMPLETE and DescribeStackEvents shows the Group UPDATE_FAILED with the 'NotImplemented: this emulator does not change the properties of an existing AWS::CodeBuild::ReportGroup in place' reason, instead of UPDATE_COMPLETE with a replacement group.
4. Re-replay cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group.
