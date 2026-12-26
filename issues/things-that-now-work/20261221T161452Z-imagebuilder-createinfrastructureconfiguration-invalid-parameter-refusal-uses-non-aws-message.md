Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-ibp-traj-infra-config-before-instance-profile
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-ibp-traj-infra-config-before-instance-profile
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|CreateInfrastructureConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: c46e4924310dfaca0fa04d675ba31a700f712ed0

# CreateInfrastructureConfiguration invalid-parameter refusal uses non-AWS message prefix for instanceProfileName

> _Note: this issue was identified against the code base at commit `c46e4924310dfaca0fa04d675ba31a700f712ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInfrastructureConfiguration

## Description
Cause 1 of 1: Image Builder's InvalidParameterValueException message template is not reproduced when CreateInfrastructureConfiguration refuses an instanceProfileName that names no existing IAM instance profile.

AWS: CreateInfrastructureConfiguration (Smithy: services/service-com-amazonaws-imagebuilder-imagebuilder, PUT /CreateInfrastructureConfiguration; input member instanceProfileName -> InstanceProfileNameType, @required, @length min 1 max 256, @pattern ^[\w+=,.@-]+$; modeled client errors include InvalidParameterValueException/InvalidRequestException/ClientException, all httpError 400). The model constrains only the member's syntax, not the existence of the referenced instance profile, so the existence refusal is recorded behavior only. The recording shows AWS answering HTTP 400 with the invalid-parameter message wording "The value supplied for parameter '<memberName>' is not valid. <reason>". For this error class the fixed text is the leading sentence "The value supplied for parameter '" ... "' is not valid." followed by the reason sentence(s) for the specific failure — here "The provided instance profile does not exist. Please specify a different instance profile and try again." The only variable part is the member name taken from the request, which for this operation is instanceProfileName; the profile name the caller supplied is NOT interpolated into the message. The recorded expected message is therefore: "The value supplied for parameter 'instanceProfileName' is not valid. The provided instance profile does not exist. Please specify a different instance profile and try again."

Emulator: the status (400) and the reason sentences are right, but the emulator composes its own prefix instead of AWS's. It answers HTTP 400 with message "Invalid parameter value for instanceProfileName: The provided instance profile does not exist. Please specify a different instance profile and try again." — i.e. the generic "Invalid parameter value for <member>: " prefix, with the member name followed by a colon rather than AWS's "The value supplied for parameter '<member>' is not valid." sentence, and without quoting the member name. The reason clause is byte-identical, so the divergence is entirely in the fixed template text the emulator prepends.

Why: callers and the Image Builder console match on this message when the modeled error shape carries no machine-readable member identifier — the member name is only recoverable from the quoted '<member>' token in AWS's sentence. A client that parses the message to tell the operator which parameter was rejected, or that string-matches the documented invalid-parameter wording to classify a retriable misconfiguration (missing instance profile) versus a non-retriable one, mis-parses or fails to classify the emulator's response. Trajectories that provision an infrastructure configuration before the IAM instance profile exists see a 400 whose body does not match the refusal AWS produces, so the remediation step keyed off that wording never fires.

Fix: the CreateInfrastructureConfiguration handler's instance-profile existence validation — specifically the invalid-parameter error-message construction it shares with the operation's other parameter refusals. The generic "Invalid parameter value for <member>: " prefix must be replaced by Image Builder's "The value supplied for parameter '<member>' is not valid. " prefix, with the member name interpolated from the rejected input member and the reason sentences appended unchanged, so every parameter refusal on this operation serves the same template.

Traces: imagebuilder-ibp-traj-infra-config-before-instance-profile#task#1 (expected 400 + AWS wording, got 400 + emulator wording; $.message value_mismatch).

Not covered by any open issue: the open imagebuilder CreateInfrastructureConfiguration issues (20261216T203321Z-iam-imagebuilder-sns-sqs-createinfrastructureconfiguration-never-publishes-the.md and 20261216T203321Z-imagebuilder-sns-sqs-createinfrastructureconfiguration-publishes-no-publish-permission.md) are about the missing SNS topic publish-permission validation, not the instance-profile refusal wording, and the open distribution-configuration not-found wording issues concern a different operation and error class.

## Evidence
Fixture imagebuilder-ibp-traj-infra-config-before-instance-profile, step task#1, operation CreateInfrastructureConfiguration (service imagebuilder).

Expected (recorded AWS response): HTTP 400, $.message = "The value supplied for parameter 'instanceProfileName' is not valid. The provided instance profile does not exist. Please specify a different instance profile and try again."

Actual (emulator): HTTP 400, $.message = "Invalid parameter value for instanceProfileName: The provided instance profile does not exist. Please specify a different instance profile and try again."

Replay verdict: mismatch; detail "$.message: value_mismatch"; divergence_key service=imagebuilder|CreateInfrastructureConfiguration|status=400->400|keys=$.message. Status matches (400 -> 400); the divergence is the message's fixed template text only. Fixed text expected: "The value supplied for parameter '" / "' is not valid." plus the reason sentences "The provided instance profile does not exist. Please specify a different instance profile and try again.". Variable text: the member name (instanceProfileName), taken from the request.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from the checkout.
2. Replay wire fixture imagebuilder-ibp-traj-infra-config-before-instance-profile, step task#1.
3. The step calls PUT /CreateInfrastructureConfiguration with a required instanceProfileName that matches ^[\w+=,.@-]+$ but names an IAM instance profile that has not been created yet (the trajectory deliberately orders the infrastructure configuration before the instance profile).
4. Observe the emulator answers HTTP 400 with $.message "Invalid parameter value for instanceProfileName: The provided instance profile does not exist. Please specify a different instance profile and try again.".
5. AWS answers HTTP 400 with $.message "The value supplied for parameter 'instanceProfileName' is not valid. The provided instance profile does not exist. Please specify a different instance profile and try again." — the step fails on $.message value_mismatch while the status matches.
