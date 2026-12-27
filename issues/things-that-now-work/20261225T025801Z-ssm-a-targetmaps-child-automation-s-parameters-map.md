Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters|run#22|AssertionError|assert sorted(seen, key=json.dumps) == sorted(maps, key=json.dumps), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 97574e064f45676bcebdba23214ebaf81581537d

# ssm: a TargetMaps child automation's Parameters map is serialized in an order that does not follow the TargetMap entry it was derived from

> _Note: this issue was identified against the code base at commit `97574e064f45676bcebdba23214ebaf81581537d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomationExecution

## Description
Cause 1 of 1: GetAutomationExecution on a child run that StartAutomationExecution fanned out from a TargetMaps entry serves that child's `Parameters` map with its members in an order that is not the order of the TargetMap entry the child was derived from, and that is not stable across the siblings of one parent run.

Failing check ids: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters

AWS: recorded behavior only. Smithy: StartAutomationExecution.TargetMaps -> TargetMaps (list, @length 0..300) of TargetMap (map, @length 1..20, key TargetMapKey @length 1..50, value TargetMapValueList @length 0..25); AutomationExecution.Parameters -> AutomationParameterMap (map, @length 1..200, key AutomationParameterKey @length 1..50, value AutomationParameterValueList @length 0..50). Neither shape carries any ordering trait — the model says nothing about member order for either map, so the requirement here is the recording's, not the model's. What the recording shows is that each child run started from a TargetMaps entry reports a `Parameters` map whose members appear in the SAME order as the keys of the TargetMap entry that produced it, so a client that walks the parsed object in document order sees each map's keys in the order it submitted them, and sibling children of one parent are mutually consistent.

Emulator: the two children of a two-entry TargetMaps fan-out came back with their `Parameters` members in DIFFERENT relative orders from each other. For the entry submitted as {"Hold": [...], "Label": [...]} the emulator served Parameters with `Label` before `Hold`; for the sibling entry submitted in the same key order it served `Hold` before `Label`. The VALUES are correct and complete in both children — one child per map, each holding exactly that map's values — and every other assertion in the check passed (parent status Success, TargetMaps echoed, TargetsSummary 2/2/0, parent steps Target_1/Target_2 as aws:executeAutomation, each child's ParentAutomationExecutionId and Success status). Only the serialized member order of `Parameters` diverges, and its inconsistency between two siblings built the same way points at an unordered map being iterated at serialization time rather than a deliberate ordering.

Why: a client that reads the child's `Parameters` in document order — to render the per-target parameter set in submission order, to build a stable key for deduplicating or diffing runs, or to compare two runs' parameter maps by their serialized form — gets a different answer per child and per run from the emulator while AWS gives it the submitted order. Because the order is not even consistent between two siblings of one parent, the response is not reproducible run to run, so any snapshot or golden-file comparison over an automation run's parameters is unstable against the emulator even though the data is semantically identical.

Fix: the serializer for AutomationExecution.Parameters (and the state that holds a child run's parameters as it is derived from its TargetMap entry) in the SSM automation handler — the derived parameter map must preserve the key order of the TargetMap entry it was built from instead of being stored or emitted through an unordered map.

Traces: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters — the check asserts `sorted(seen, key=json.dumps) == sorted(maps, key=json.dumps)` over the children's Parameters, which is sensitive to serialized key order; it failed with "the children ran with parameters [{'Label': ['first'], 'Hold': ['PT1S']}, {'Hold': ['PT2S'], 'Label': ['second']}]; expected one child per map [{'Hold': ['PT1S'], 'Label': ['first']}, {'Hold': ['PT2S'], 'Label': ['second']}]". Note the labels/durations in that text are this run's submitted values filling the template, not part of the requirement; the requirement is that each child's Parameters keys come back in its TargetMap entry's order. No open issue covers this: the nearest SSM-automation issues (20261213T034626Z-ssm-automation-a-started-execution-never-leaves-pending.md and 20261218T090000Z-ssm-automation-five-behavioural-checks-still-report-a-started-execution-pending.md) are about runs never leaving Pending, and here the parent and both children reached Success.

## Evidence
Expected (AWS, recorded): each child run's AutomationExecution.Parameters is serialized with its members in the key order of the TargetMap entry that produced the child, consistently across all siblings of the parent run — so walking the parsed object in document order yields the submitted key order, e.g. for a TargetMaps entry submitted as {"Hold": [...], "Label": [...]} the child reports Hold before Label.

Actual (emulator): sibling children of one parent serve their Parameters members in mutually inconsistent orders. Replay recorded children with Parameters [{'Label': ['first'], 'Hold': ['PT1S']}, {'Hold': ['PT2S'], 'Label': ['second']}] where both TargetMaps entries were submitted with Hold first — the first child inverted Hold/Label, the second did not. HTTP status and error code: none — the call succeeds (200) and no error is involved; the divergence is purely in the serialized member order of a successful GetAutomationExecution response. Parameter VALUES, child count, parent/child linkage, TargetsSummary (2 total / 2 successful / 0 failed) and parent step names (Target_1, Target_2 as aws:executeAutomation) all matched.

## Steps to Reproduce
1. CreateDocument an Automation (schemaVersion 0.3) runbook with two String parameters, declared in the order Hold (default PT1S, allowedPattern ^PT[0-9]S$) then Label (default unset), and one aws:sleep mainStep whose Duration is {{ Hold }}; poll DescribeDocument until Status is Active.
2. StartAutomationExecution with that DocumentName and TargetMaps=[{"Hold": ["PT1S"], "Label": ["first"]}, {"Hold": ["PT2S"], "Label": ["second"]}], MaxConcurrency="2", MaxErrors="0" — note both entries declare Hold before Label.
3. Poll GetAutomationExecution on the returned AutomationExecutionId until it settles; it reaches Success with two Target_1/Target_2 aws:executeAutomation steps.
4. For each parent step, call GetAutomationExecution with the step's StepExecutionId and read AutomationExecution.Parameters, preserving the response's member order (e.g. inspect the raw JSON body, or compare json.dumps of the parsed dicts).
5. Observe the two children disagree on member order: one serves Label before Hold and the other serves Hold before Label, where AWS serves both in the submitted Hold-then-Label order. Comparing the children's Parameters to the submitted maps by their serialized form therefore fails even though the values are identical.
