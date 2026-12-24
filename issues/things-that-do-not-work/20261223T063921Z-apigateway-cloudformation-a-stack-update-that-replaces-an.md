Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.cfn-apigateway-stage-in-place-variables-retained-api-move-then-not-found
Issue-Key: apigateway__cloudformation.cfn-apigateway-stage-in-place-variables-retained-api-move-then-not-found|run#21|AssertionError|assert ("UPDATE_IN_PROGRESS", _REPLACING) in [(s, r) for s, r, _ in rows], (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 0ddd0e364cd08357cda316769a232dfc9264ca11

# apigateway__cloudformation: a stack update that replaces an AWS::ApiGateway::Stage (create-only RestApiId change) emits no replacement ResourceStatusReason, and the UpdateReplacePolicy Retain DELETE_SKIPPED event carries the retained physical id and is emitted before the new resource completes

> _Note: this issue was identified against the code base at commit `0ddd0e364cd08357cda316769a232dfc9264ca11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1 — CloudFormation's resource-event emission for a REPLACED resource does not mark the replacement.

When an UpdateStack changes a create-only property of a resource (here AWS::ApiGateway::Stage.RestApiId, so the stage must be re-created under another REST API) and the resource carries UpdateReplacePolicy: Retain, three things about the emulator's event stream for that logical id diverge from AWS. They share one root cause — the replacement branch of stack-resource event emission — so they are listed as facets of this single cause, and a fix must close all three.

AWS: Smithy (cloudformation) models StackEvent with members ResourceStatus, ResourceStatusReason ("Success/failure message associated with the resource") and PhysicalResourceId ("The name or unique identifier associated with the physical instance of the resource"), read back by DescribeStackEvents. Recorded behavior: for a resource whose update requires replacement, AWS emits the resource's UPDATE_IN_PROGRESS event with ResourceStatusReason exactly "Requested update requires the creation of a new physical resource; hence creating one." — that sentence is fixed text, with no variable parts. It then creates the new physical resource (CREATE_IN_PROGRESS with reason "Resource creation Initiated", then CREATE_COMPLETE) and completes the logical resource with UPDATE_COMPLETE whose PhysicalResourceId is the NEW physical id (here the stage name, the stage's physical id). Only AFTER that completion does it report the disposition of the OLD physical resource: with UpdateReplacePolicy: Retain it emits DELETE_SKIPPED for that logical id with an EMPTY PhysicalResourceId (the old resource is not named, it is simply kept), never the retained resource's own id.

Facet (a): the UPDATE_IN_PROGRESS event that begins the replacement carries ResourceStatusReason = null instead of "Requested update requires the creation of a new physical resource; hence creating one."
Facet (b): the DELETE_SKIPPED event carries PhysicalResourceId equal to the retained physical id (the stage name) instead of the empty string.
Facet (c): the DELETE_SKIPPED event is emitted BEFORE the new resource is created (it precedes CREATE_IN_PROGRESS/CREATE_COMPLETE/UPDATE_COMPLETE) instead of after the replacement completes.

Emulator: the full recorded event rows for logical id Stage on that update were [('UPDATE_IN_PROGRESS', None, <stage-name>), ('DELETE_SKIPPED', None, <stage-name>), ('CREATE_IN_PROGRESS', 'Resource creation Initiated', <stage-name>), ('CREATE_COMPLETE', None, <stage-name>), ('UPDATE_COMPLETE', None, <stage-name>)] (tuples are (ResourceStatus, ResourceStatusReason, PhysicalResourceId)). The replay aborted on facet (a) — the first assertion — so facets (b) and (c) are read off that same recorded event list rather than from their own assertions; they are asserted by the same check once (a) is fixed.

Why: a client cannot tell a replacement from an in-place update. Tooling that reads DescribeStackEvents to warn that a resource is about to be re-created (the console's replacement warning, CI gates that refuse replacements of stateful resources, drift/retention auditing) sees an ordinary in-place UPDATE_IN_PROGRESS with no reason and never warns. The DELETE_SKIPPED row naming the retained physical id and arriving before the new resource exists additionally reads as the NEW resource's delete being skipped, inverting which physical resource a retention policy preserved.

Fix: the CloudFormation stack-update engine's resource-event emission — specifically the replacement path that decides a create-only property change requires a new physical resource. It must stamp the replacement reason on the resource's UPDATE_IN_PROGRESS event, order the old resource's DELETE_SKIPPED/DELETE_COMPLETE disposition after the replacing resource's UPDATE_COMPLETE, and emit the retain-skipped delete with an empty PhysicalResourceId.

Related open issues describe replacement handling for other resource types and do NOT cover this one: 20261222T012117Z-cloudformation-route53-a-stack-update-that-changes-a.md (create-only AWS::Route53::HealthCheck change rolls back instead of replacing) and 20261221T234750Z-cloudformation-efs-a-refused-aws-efs-filesystem-replacement.md (trailing UPDATE_COMPLETE on a refused replacement). Here the replacement does execute and the stack reaches UPDATE_COMPLETE; only the event stream that describes it is wrong.

Traces: apigateway__cloudformation.cfn-apigateway-stage-in-place-variables-retained-api-move-then-not-found.

## Evidence
Check: apigateway__cloudformation.cfn-apigateway-stage-in-place-variables-retained-api-move-then-not-found

AssertionError: Stage must announce its replacement, its events were [('UPDATE_IN_PROGRESS', None, 'live'), ('DELETE_SKIPPED', None, 'live'), ('CREATE_IN_PROGRESS', 'Resource creation Initiated', 'live'), ('CREATE_COMPLETE', None, 'live'), ('UPDATE_COMPLETE', None, 'live')]

EXPECTED (AWS), as (ResourceStatus, ResourceStatusReason, PhysicalResourceId) for logical id Stage, oldest first:
  ('UPDATE_IN_PROGRESS', 'Requested update requires the creation of a new physical resource; hence creating one.', <stage name>)
  ('CREATE_IN_PROGRESS', 'Resource creation Initiated', <stage name>)
  ('CREATE_COMPLETE', None, <stage name>)
  ('UPDATE_COMPLETE', None, <stage name>)
  ('DELETE_SKIPPED', None, '')            <- last, empty physical id

ACTUAL (emulator):
  ('UPDATE_IN_PROGRESS', None, <stage name>)   <- replacement reason missing
  ('DELETE_SKIPPED', None, <stage name>)       <- wrong position AND non-empty physical id
  ('CREATE_IN_PROGRESS', 'Resource creation Initiated', <stage name>)
  ('CREATE_COMPLETE', None, <stage name>)
  ('UPDATE_COMPLETE', None, <stage name>)

Message parts: "Requested update requires the creation of a new physical resource; hence creating one." is entirely fixed text — no request- or state-derived values. <stage name> is the stage's physical id taken from the template's StageName and is shown as a placeholder, not a required literal.

Smithy (cloudformation): StackEvent members ResourceStatus (enum), ResourceStatusReason ("Success/failure message associated with the resource"), PhysicalResourceId; read via DescribeStackEvents. The exact reason sentence and the retain/ordering behavior are recorded behavior only — the model does not state them.

## Steps to Reproduce
1. CreateStack with a template holding two REGIONAL AWS::ApiGateway::RestApi resources (ApiA, ApiB), each with one MOCK method and an AWS::ApiGateway::Deployment, plus an AWS::ApiGateway::Stage with UpdateReplacePolicy: Retain whose RestApiId is {"Ref": "ApiA"} and DeploymentId {"Ref": "ApiADeployment"}, StageName 'live'. Wait for CREATE_COMPLETE.
2. UpdateStack with the same template except the Stage's RestApiId/DeploymentId now reference ApiB. RestApiId is create-only, so the stage must be replaced. Wait for UPDATE_COMPLETE.
3. Page DescribeStackEvents for the stack and keep the events whose LogicalResourceId is 'Stage' that the update added, oldest first; read (ResourceStatus, ResourceStatusReason, PhysicalResourceId) from each.
4. Observe: the UPDATE_IN_PROGRESS event has ResourceStatusReason null (AWS: "Requested update requires the creation of a new physical resource; hence creating one."); the DELETE_SKIPPED event appears before CREATE_IN_PROGRESS/UPDATE_COMPLETE (AWS: after UPDATE_COMPLETE) and carries the stage name as PhysicalResourceId (AWS: the empty string).
