Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-asgssh-traj-template-public-ip-flag-shape-and-version-override
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-asgssh-traj-template-public-ip-flag-shape-and-version-override
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateLaunchTemplate|4xx->2xx|$.Response
Issue-Key: ec2|CreateLaunchTemplate|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: a4dc70682e28f87e600a8cb25f814b179b09e892

# ec2 CreateLaunchTemplate accepts an unrecognized LaunchTemplateData parameter instead of refusing it

> _Note: this issue was identified against the code base at commit `a4dc70682e28f87e600a8cb25f814b179b09e892`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLaunchTemplate

## Description
Cause 1 of 1: CreateLaunchTemplate silently accepts a parameter that is not a member of the launch-template data shape, instead of refusing the request.

AWS: the EC2 Query protocol rejects a request parameter that is not a member of the target shape. AssociatePublicIpAddress is modeled ONLY on the per-network-interface shape (Smithy: LaunchTemplateInstanceNetworkInterfaceSpecificationRequest member AssociatePublicIpAddress -> Boolean, reached through LaunchTemplateData.NetworkInterfaces); there is no AssociatePublicIpAddress member directly on the launch-template data structure. A request that sets it at the LaunchTemplateData level is therefore refused with HTTP 400 and the EC2 error envelope <Response><Errors><Error><Code>UnknownParameter</Code><Message>The parameter AssociatePublicIpAddress is not recognized</Message></Error></Errors><RequestID>...</RequestID></Response>. Message template: the fixed text is 'The parameter ' ... ' is not recognized'; the single variable part is the offending parameter name exactly as the client sent it (here AssociatePublicIpAddress). Status 400 and code UnknownParameter are taken from the recorded response for this step.

Emulator: answers HTTP 200 with a CreateLaunchTemplate success body and no error envelope at all. Replay reports 'status: expected 400, got 200' and '$.Response: missing (expected {Errors: {Error: {Code: UnknownParameter, Message: The parameter AssociatePublicIpAddress is not recognized}}, RequestID: ...}, got None)'. The unknown parameter is dropped and a launch template version is created.

Why: a client that places AssociatePublicIpAddress (or any other misplaced/misspelled member) at the wrong nesting level gets a 200 and a template version it believes carries that setting. Against AWS the call fails loudly and the caller corrects the request; against the emulator the setting is silently lost, so instances launched from the template come up without a public IPv4 address and no error ever surfaces. Config-generating tooling that round-trips launch templates therefore validates clean against the emulator and breaks against AWS.

Fix: request parsing/validation for CreateLaunchTemplate in the ec2 crate (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_launch_template.rs and the shared EC2 Query parameter binder): members of LaunchTemplateData that the model does not declare must raise UnknownParameter (400) rather than being ignored.

Traces: ec2-asgssh-traj-template-public-ip-flag-shape-and-version-override#task#8.

## Evidence
Fixture ec2-asgssh-traj-template-public-ip-flag-shape-and-version-override, step task#8 (operation CreateLaunchTemplate).
Expected (recorded AWS): HTTP 400, body $.Response.Errors.Error.Code = 'UnknownParameter', $.Response.Errors.Error.Message = 'The parameter AssociatePublicIpAddress is not recognized'.
Actual (emulator): HTTP 200, no $.Response envelope present (replay detail: 'status: expected 400, got 200' / '$.Response: missing').
Model evidence: Smithy com.amazonaws.ec2 — AssociatePublicIpAddress is a member of LaunchTemplateInstanceNetworkInterfaceSpecificationRequest only; it is not a member of the launch-template data request structure.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture ec2-asgssh-traj-template-public-ip-flag-shape-and-version-override.
2. At step task#8 a CreateLaunchTemplate call is issued with AssociatePublicIpAddress supplied directly under LaunchTemplateData (not under LaunchTemplateData.NetworkInterfaces).
3. Observe the emulator returns HTTP 200 with a success body; AWS returns HTTP 400 with Code=UnknownParameter and Message='The parameter AssociatePublicIpAddress is not recognized'.
