Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__imagebuilder.deploy-imagebuilder-component-invalid-action-rejected-and-rolled-back
Issue-Key: cloudformation__imagebuilder.deploy-imagebuilder-component-invalid-action-rejected-and-rolled-back|run#8|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: ce6cb2bb590b8c4ee6d1dd0be79b9ee4e72ec6a6

# cloudformation__imagebuilder: a stack-created AWS::ImageBuilder::Component whose Data names an unsupported step action reaches CREATE_COMPLETE instead of rolling back

> _Note: this issue was identified against the code base at commit `ce6cb2bb590b8c4ee6d1dd0be79b9ee4e72ec6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This issue carries ONE net-new root cause (Cause 1 of 1), observed on the behavioral corpus simparity-behavioral-aws-v1 under the suite heading `### cloudformation__imagebuilder`.

RELATED, named up front so the fixer does not mistake this for it: open issue 20261109T114319Z-cloudformation-imagebuilder-createstack-refuses-every-aws-imagebuilder-resource.md owns the four checks under this heading that still error with "Template format error: Unrecognized resource types: [AWS::ImageBuilder::...]" (the suite marks them OWNED). This check is NOT one of them and is not marked OWNED or ALREADY FILED: AWS::ImageBuilder::Component IS recognized here and the stack provisioned, so this is a distinct cause about MISSING create-time validation, not about an unrecognized type.

=== Cause 1 of 1: the component document's step action is never validated, so a stack whose component Data names an unsupported action is created successfully instead of failing the resource and rolling the stack back ===
Failing check: cloudformation__imagebuilder.deploy-imagebuilder-component-invalid-action-rejected-and-rolled-back (group deploy, axis:rejection, cap:c1, plane:control)

AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json) models CreateComponent as PUT /CreateComponent, success 200; `data` targets InlineComponentData (@length 1..16000, @pattern ^[^\x00]+$) and `platform` is a required Platform enum. The model constrains only the SHAPE of `data` — it says nothing about the YAML document's phases or step actions, and InvalidParameterValueException is not bound to the operation — so the refusal's status, code and wording here are recorded behavior only. The recording requires: a component document whose build-phase step names an action the platform does not support is REFUSED by Image Builder at create time, and through CloudFormation the AWS::ImageBuilder::Component resource therefore fails, the stack ends in status ROLLBACK_COMPLETE, and that resource's failure event carries ResourceStatusReason of the form `Resource handler returned message: "<api message>" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)` where <api message> is "The value supplied for parameter 'data' is not valid. Parsing step '<step name>' in phase '<phase name>' failed. Error: Unsupported action <action> for os platform <platform>. (Service: Imagebuilder, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)". Fixed text of that message: "The value supplied for parameter 'data' is not valid. Parsing step '", "' in phase '", "' failed. Error: Unsupported action ", " for os platform ", ". (Service: Imagebuilder, Status Code: 400, Request ID: ", ") (SDK Attempt Count: ", ")". Variable parts, all taken from the request and the service's own identity: the step name and phase name from the submitted document, the unsupported action token from the document, the lower-cased OS platform of the component, and the per-run request id and attempt count. No generated stack name, component name or timestamp is part of the template.

Emulator: the bad stack reaches CREATE_COMPLETE. The emulator accepts a component whose build phase declares `action: NotARealAction`, provisions AWS::ImageBuilder::Component, and the stack succeeds; no resource failure event and no ROLLBACK_COMPLETE is ever produced. Because the check aborts on the stack status, nothing downstream is graded: the handler reason comparison, the rollback-absence read (ListComponents filtered on the rejected name must return []) and the positive control (the same template with action ExecuteBash) are never reached, so this replay reports nothing about them.

Why: a client gets the opposite verdict for an invalid component. A deployment pipeline that submits a malformed component document is told the stack succeeded, so an Image Builder component that real AWS would never have accepted becomes part of the account's inventory and the error only surfaces much later (at image build time, or never). Infrastructure-as-code rollback testing, change-set gating and any automation that branches on ROLLBACK_COMPLETE vs CREATE_COMPLETE behaves inversely against the emulator, and the precise parameter-attributed reason AWS puts in the stack event (which names the offending step, phase and action) is absent entirely.

Fix: the CreateComponent handler's validation in the imagebuilder service crate — the component-document parser must reject a step whose `action` is not a supported action for the component's platform and raise the 400 refusal with the message template above — and the CloudFormation AWS::ImageBuilder::Component resource handler, which must surface that refusal as the resource's failure (HandlerErrorCode InvalidRequest) so the stack rolls back and the reason is wrapped in the `Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)` envelope.

Traces: cloudformation__imagebuilder.deploy-imagebuilder-component-invalid-action-rejected-and-rolled-back (assertion at check line 235, `assert status == "ROLLBACK_COMPLETE"`; the reason comparison at line 237 and the absence read at line 260 are unreached).

## Evidence
One replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 111/138 passed (80.4%), 11 mismatched, 16 errored, 0 skipped, 0 unloadable, bootstrap_signal false — the emulator is serving, so this is a fidelity divergence and not a bootstrap gap. The heading `### cloudformation__imagebuilder` reports 2/7 (29%) passing with 5 failures; 4 of those 5 are marked OWNED by 20261109T114319Z-cloudformation-imagebuilder-createstack-refuses-every-aws-imagebuilder-resource.md and are excluded. This is the one surviving failure under that heading.

[mismatch] cloudformation__imagebuilder.deploy-imagebuilder-component-invalid-action-rejected-and-rolled-back
  File "check_cloudformation__imagebuilder_deploy_imagebuilder_component_invalid_action_rejected_and_rolled_back.py", line 235, in run
    assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
  AssertionError: rejected stack ended 'CREATE_COMPLETE'

Sequence the check performs: CreateStack with a single AWS::ImageBuilder::Component whose Properties are Name=<generated>, Platform=Linux, Version=1.0.0 and Data = a YAML document with schemaVersion 1.0 and one build phase step named BadStep with `action: NotARealAction` and inputs.commands [echo hello]; then DescribeStacks polled to a terminal status.
  Expected (this recording): StackStatus ROLLBACK_COMPLETE, and the 'Component' resource's failure event ResourceStatusReason = Resource handler returned message: "The value supplied for parameter 'data' is not valid. Parsing step 'BadStep' in phase 'build' failed. Error: Unsupported action NotARealAction for os platform linux. (Service: Imagebuilder, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)
  Observed: StackStatus CREATE_COMPLETE — the component was accepted and the stack provisioned.

In the expected reason, 'BadStep', 'build', 'NotARealAction' and 'linux' are the variable parts filled from the submitted document and the component's platform; the request id and SDK attempt count are per-run values the check masks to <id>/<n> and are not part of the requirement. The HandlerErrorCode InvalidRequest and the `Resource handler returned message: "..."` envelope are fixed.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it; confirm it answers.
2. cloudformation CreateStack with this template body (names generated per run):
   {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Component":{"Type":"AWS::ImageBuilder::Component","Properties":{"Name":"<generated>","Platform":"Linux","Version":"1.0.0","Data":"schemaVersion: 1.0\nphases:\n  - name: build\n    steps:\n      - name: BadStep\n        action: NotARealAction\n        inputs:\n          commands:\n            - echo hello\n","Tags":{"sim2real-ib":"<generated>"}}}},"Outputs":{"ComponentArn":{"Value":{"Ref":"Component"}}}}
3. Poll DescribeStacks(StackName=<the returned StackId>) to a terminal status.
   Expected: ROLLBACK_COMPLETE, with the 'Component' resource failure event carrying the reason quoted in Evidence (HandlerErrorCode InvalidRequest).
   Observed: CREATE_COMPLETE.
4. Equivalently at the API level: imagebuilder CreateComponent(name=<generated>, semanticVersion="1.0.0", platform="Linux", clientToken=<uuid>, data=<the same YAML>). Expected HTTP 400 with the message template above; observed: accepted.
5. Confirm the opposite direction still holds: the same template with action ExecuteBash must reach CREATE_COMPLETE and GetComponent must read back the submitted data (the check's positive control, currently unreached).
6. Re-replay cloudformation__imagebuilder.deploy-imagebuilder-component-invalid-action-rejected-and-rolled-back; after the stack status matches, the check continues to grade the handler reason text and the rollback absence (ListComponents filtered on the rejected name == []), neither of which this replay reached, so they may surface further divergences.
