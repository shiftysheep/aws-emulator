Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__scheduler.deploy-schedule-group-templated-deleting-state-ignored-and-group-accepts-schedules
Issue-Key: cloudformation__scheduler.deploy-schedule-group-templated-deleting-state-ignored-and-group-accepts-schedules|run#23|AssertionError|assert group_tags == want_tags, f"group tags {sorted(group_tags)!r}, expected {sorted(want_tags)!r}"
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 848bc84cb02f2fafda735aa170f31756d9b32d7d

# cloudformation__scheduler: a stack-created AWS::Scheduler::ScheduleGroup carries none of the three aws:cloudformation:* reserved tags, so its tag set is short by stack-name/stack-id/logical-id

> _Note: this issue was identified against the code base at commit `848bc84cb02f2fafda735aa170f31756d9b32d7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new cause, grounded in a failing behavioral check whose replay key is not carried by any open issue.

Related open issue: 20261127T123834Z-cloudformation-scheduler-fn-getatt-on-aws-scheduler-schedulegroup.md describes the same missing-reserved-tags behavior as its Cause 3, but it does not own this check's replay key (its Issue-Trace-Ids list is cloudformation__scheduler.deploy-schedule-group-creation-date-set-by-service-not-template, ...-ignores-a-templated-last-modification-date-and-getatt-resolves-it, ...-deploy-schedule-tags-property-rejected, ...-deploy-stack-tags-reach-group-not-schedule). The suite therefore still reports this check as an unowned failure, and it is filed here so the fixer re-replays it. If that issue's Cause 3 is fixed, this check should be re-replayed to confirm it closes too.

Cause 1 of 1: the reserved CloudFormation tags are never injected into the tag set of a resource a stack provisions.

AWS: recorded behavior only (neither the Scheduler nor the CloudFormation Smithy model declares the reserved tag set; it is CloudFormation stack behavior, documented under "Resource tags" / aws-resource-scheduler-schedulegroup in the CloudFormation template reference). Every resource CloudFormation creates for a stack carries, in addition to the stack-level `Tags` supplied to CreateStack and the resource's own `Properties.Tags`, three reserved tags:
  - `aws:cloudformation:stack-name` = the stack's name (the StackName of the CreateStack request),
  - `aws:cloudformation:stack-id`  = the stack's ARN (the StackId CreateStack returned, `arn:<partition>:cloudformation:<region>:<account>:stack/<stack-name>/<uuid>`),
  - `aws:cloudformation:logical-id` = the resource's logical id in the template (here the key under `Resources`).
So for a template holding one `AWS::Scheduler::ScheduleGroup` with `Properties.Tags`, deployed by a CreateStack that also passes stack-level `Tags`, the group's tag set read back through Scheduler `ListTagsForResource(ResourceArn=arn:<partition>:scheduler:<region>:<account>:schedule-group/<name>)` is exactly: the stack-level tags, plus the resource's own tags, plus those three reserved keys. The key names are fixed text; every value is taken from the request and the stack's own state.

Emulator: the group's tag set contains only the stack-level tag and the resource's own tag — all three `aws:cloudformation:*` keys are absent. The replay reports `group tags ['sim2real', 'sim2real-group'], expected ['aws:cloudformation:logical-id', 'aws:cloudformation:stack-id', 'aws:cloudformation:stack-name', 'sim2real', 'sim2real-group']`. Everything the check asserts before this point agrees with AWS: the stack reaches CREATE_COMPLETE, the templated read-only `State: DELETING` is correctly ignored (ListScheduleGroups, GetScheduleGroup and Fn::GetAtt all read ACTIVE), so the divergence is isolated to the tag set.

Why: tag-driven cost allocation, stack-scoped automation ("delete every resource tagged with this stack-id"), drift detection and resource-group queries all key on these three tags. A client that enumerates a stack's footprint by tag, or attributes spend to a stack or a logical id, sees a stack-created schedule group as untracked and unattributable — and a tag-conditioned IAM policy keyed on `aws:cloudformation:stack-name` denies calls AWS would allow.

Fix: the cloudformation crate's resource-creation path — the place that assembles the tag set handed to a resource provider on create (and update) must merge the stack-level Tags, the resource's Properties.Tags and the three reserved aws:cloudformation:* tags before the AWS::Scheduler::ScheduleGroup provider writes them into Scheduler's tag store. It belongs in the shared provisioning path, not in the ScheduleGroup provider alone, since it applies to every taggable resource type.

Traces: cloudformation__scheduler.deploy-schedule-group-templated-deleting-state-ignored-and-group-accepts-schedules

## Evidence
Check: cloudformation__scheduler.deploy-schedule-group-templated-deleting-state-ignored-and-group-accepts-schedules [mismatch]

Assertion that failed (check line 304):
  assert group_tags == want_tags, f"group tags {sorted(group_tags)!r}, expected {sorted(want_tags)!r}"
  AssertionError: group tags ['sim2real', 'sim2real-group'], expected ['aws:cloudformation:logical-id', 'aws:cloudformation:stack-id', 'aws:cloudformation:stack-name', 'sim2real', 'sim2real-group']

Expected (AWS), as a template — names/ids come from the request and the stack:
  scheduler.ListTagsForResource(ResourceArn="arn:<partition>:scheduler:<region>:<account>:schedule-group/<group>").Tags ==
    { "sim2real": "<stack-name>",                       # stack-level Tags from CreateStack
      "sim2real-group": "<group>",                       # the resource's own Properties.Tags
      "aws:cloudformation:stack-name": "<stack-name>",
      "aws:cloudformation:stack-id": "<StackId returned by CreateStack>",
      "aws:cloudformation:logical-id": "Pool" }           # the template's Resources key

Actual (emulator):
  { "sim2real": "<stack-name>", "sim2real-group": "<group>" }
  — the three reserved aws:cloudformation:* keys are missing entirely.

Not a divergence in this check (these all matched AWS and are recorded only to scope the defect):
  - stack status CREATE_COMPLETE
  - ListScheduleGroups / GetScheduleGroup / Fn::GetAtt "State" all read "ACTIVE" despite the template's read-only State: DELETING
  - Fn::GetAtt "Arn" and Ref resolve to the group's ARN and name

## Steps to Reproduce
1. Boot the emulator.
2. CreateStack with StackName=<stack> and Tags=[{"Key":"sim2real","Value":"<stack>"}], TemplateBody holding a single resource with logical id "Pool":
     {"Resources": {"Pool": {"Type": "AWS::Scheduler::ScheduleGroup", "Properties": {
        "Name": "<group>",
        "State": "DELETING",
        "Tags": [{"Key": "sim2real-group", "Value": "<group>"}]}}}}
   Record the returned StackId.
3. Poll DescribeStacks(StackName=<StackId>) until CREATE_COMPLETE.
4. Call scheduler ListTagsForResource(ResourceArn="arn:aws:scheduler:<region>:<account>:schedule-group/<group>").
5. Expect five tags: sim2real, sim2real-group, aws:cloudformation:stack-name=<stack>, aws:cloudformation:stack-id=<StackId>, aws:cloudformation:logical-id=Pool.
   Observe only two: sim2real and sim2real-group.
6. Control: the same assertion holds for any taggable resource type a stack provisions, so repeat with a stack-level-tagged template of another type to confirm the injection is missing in the shared provisioning path rather than in the ScheduleGroup provider.
