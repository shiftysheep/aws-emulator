Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53-recovery-control-config.deploy-control-panel-routing-controls-and-assertion-rule-stack cloudformation__route53-recovery-control-config.deploy-routing-control-name-over-maximum-length-rejected
Issue-Key: cloudformation__route53-recovery-control-config|CreateStack|ValidationError
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__route53-recovery-control-config: CloudFormation registers no AWS::Route53RecoveryControl resource type

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: none of the AWS::Route53RecoveryControl::* resource types is registered, so CreateStack refuses every template that declares one.
AWS: AWS::Route53RecoveryControl::ControlPanel, AWS::Route53RecoveryControl::RoutingControl and AWS::Route53RecoveryControl::SafetyRule are registered CloudFormation resource types; a template declaring them is accepted and each resource is provisioned through Route 53 Application Recovery Controller (a routing control whose Name exceeds the modelled maximum is then refused by the service and the stack rolls back with the handler's reason, not by template validation).
Emulator: CreateStack answers 400 ValidationError "Template format error: Unrecognized resource types: [AWS::Route53RecoveryControl::ControlPanel, AWS::Route53RecoveryControl::RoutingControl, AWS::Route53RecoveryControl::SafetyRule]" — fixed text "Template format error: Unrecognized resource types: [<types>]" with the declared types listed. No stack is created at all, so neither the round trip nor the per-property refusal can be exercised.
Why: a client cannot provision any Route 53 Application Recovery Controller cluster configuration through CloudFormation, and the error it gets blames its template rather than a missing provider.
Fix: register the AWS::Route53RecoveryControl::ControlPanel / RoutingControl / SafetyRule resource types and implement their providers (create/read/delete plus the routing-control name-length refusal) in the CloudFormation resource registry.
Traces: both failing check ids below; they are blocked by the one missing registration.

## Evidence
cloudformation__route53-recovery-control-config.deploy-control-panel-routing-controls-and-assertion-rule-stack — botocore ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Route53RecoveryControl::ControlPanel, AWS::Route53RecoveryControl::RoutingControl, AWS::Route53RecoveryControl::SafetyRule].
cloudformation__route53-recovery-control-config.deploy-routing-control-name-over-maximum-length-rejected — botocore ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Route53RecoveryControl::RoutingControl].

## Steps to Reproduce
Replay the behavioral suite and re-run both check ids in trace_ids: CreateStack with a template declaring AWS::Route53RecoveryControl::ControlPanel, ::RoutingControl and ::SafetyRule; the call must be accepted and the stack must settle, and a RoutingControl Name over the maximum length must be refused by the resource handler (CREATE_FAILED + rollback), not by template validation.
