Issue-Source: trace-sweep-divergence
Issue-Trace: rbin-create-rule-resource-type-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rbin-create-rule-resource-type-enum
Issue-Shape-Id: com.amazonaws.rbin#AmazonRecycleBin
Issue-Key: rbin|CreateRule|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.rbin#AmazonRecycleBin
Issue-Trace-Services: com.amazonaws.rbin#AmazonRecycleBin
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# CreateRule ValidationException renders the resourceType enum value set in model order, not the service's order

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRule

## Description
Cause 1 of 1: the enum-value-set list inside CreateRule's `resourceType` validation message is emitted in a different order than Recycle Bin emits it, so the error message text diverges even though the status and error shape are right.

AWS: recorded behavior only for the ORDER of the value list — the Smithy model (services/service-com-amazonaws-rbin-amazonrecyclebin/smithy-model/com-amazonaws-rbin-amazonrecyclebin.json, shape com.amazonaws.rbin#ResourceType) declares the members EBS_SNAPSHOT, EC2_IMAGE, EBS_VOLUME and CreateRule models ValidationException at HTTP 400 (CreateRule input member `ResourceType` is @required, target ResourceType), but it says nothing about how the refusal message enumerates the set. The recording shows the real service answering HTTP 400 with the message `1 validation error detected: Value at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [EBS_VOLUME, EBS_SNAPSHOT, EC2_IMAGE]`. Fixed text of that message class: `1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<value set>]`. Variable parts: `<member>` is the request's offending member name (here the lowerCamel wire name `resourceType`) and `<value set>` is the accepted set for that member's enum — for rbin's ResourceType the service renders it as `EBS_VOLUME, EBS_SNAPSHOT, EC2_IMAGE`, comma-and-space separated inside square brackets. The count prefix (`1 validation error detected`) varies with how many members failed.

Emulator: answers the same HTTP 400 and the same fixed text, but renders the set in the model's declaration order: `1 validation error detected: Value at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [EBS_SNAPSHOT, EC2_IMAGE, EBS_VOLUME]`. Only `$.Message` diverges; expected and actual status are both 400.

Why: the enum value set in this message is the only machine-readable statement of what the member accepts in an otherwise unmodelled refusal. Clients, SDK test suites and fixtures that assert on, snapshot, or parse the accepted-value list out of the message text (a very common pattern for `1 validation error detected` constraint messages, which carry no structured member/constraint fields) see a list that does not match the service, so an exact-match assertion fails and a parser that trusts list position reports the wrong first/preferred value.

Fix: the input-validation stage of the centralized request walk for this service — the enum-constraint refusal renderer that builds the `Member must satisfy enum value set: [...]` message for CreateRule's `ResourceType`. It currently iterates the generated enum's declaration order; it must emit the service's own fixed order for this enum instead of deriving the order from the model. The handler body (ops/create_rule.rs) is not involved: the refusal is produced before `handle` runs, so the ordering must be fixed where the value set is rendered, not in the operation.

No open issue covers this: the open rbin issues (20261229T005613Z-rbin-createrule-wrong-behavior--r2.md, 20261228T200251Z-rbin-deleterule-wrong-behavior.md, 20261229T075243Z-rbin-lockrule-wrong-behavior--r2.md, 20261028T050716Z-rbin-getrule-maintainability.md) are about suite-census prose, DeleteRule lock-state settling, `Rule::begin_pending` docs and a duplicated pattern renderer respectively, and the divergence reports no `owned_by`.

Traces: fixture rbin-create-rule-resource-type-enum, steps task#1 and task#2 (one cluster, both the same renderer).

## Evidence
Divergence key `service=rbin|CreateRule|status=400->400|keys=$.Message`, verdict mismatch, affected_count 2 (rbin-create-rule-resource-type-enum#task#1, rbin-create-rule-resource-type-enum#task#2).

Expected (recorded AWS), HTTP 400:
  $.Message = "1 validation error detected: Value at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [EBS_VOLUME, EBS_SNAPSHOT, EC2_IMAGE]"

Actual (emulator), HTTP 400:
  $.Message = "1 validation error detected: Value at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [EBS_SNAPSHOT, EC2_IMAGE, EBS_VOLUME]"

Status and error shape agree (400 ValidationException); only the bracketed value set's order differs, and it matches com.amazonaws.rbin#ResourceType's declaration order (EBS_SNAPSHOT, EC2_IMAGE, EBS_VOLUME) rather than the service's rendering order.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `rbin-create-rule-resource-type-enum`, step `task#1` (step `task#2` exercises the same renderer).
2. Equivalently, call rbin CreateRule with a `ResourceType` value that is not a member of the enum (and an otherwise valid `RetentionPeriod`).
3. Observe HTTP 400 with a ValidationException whose Message ends `Member must satisfy enum value set: [EBS_SNAPSHOT, EC2_IMAGE, EBS_VOLUME]`; AWS ends it `[EBS_VOLUME, EBS_SNAPSHOT, EC2_IMAGE]`.
