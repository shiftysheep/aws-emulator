Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__mailmanager.create-ingress-point-of-a-type-outside-its-type-condition-denied iam__mailmanager.create-ingress-point-outside-rule-set-arn-condition-denied iam__mailmanager.create-ingress-point-outside-traffic-policy-arn-condition-denied iam__mailmanager.create-ingress-point-with-tags-without-tag-resource-permission-denied
Issue-Key: iam__mailmanager.create-ingress-point-of-a-type-outside-its-type-condition-denied|run#18|AssertionError|assert control == past_auth, f"an OPEN endpoint under the OPEN-only condition got {control!r}"
Issue-Key: iam__mailmanager.create-ingress-point-outside-rule-set-arn-condition-denied|run#18|AssertionError|assert control == past_auth, f"the listed rule set was answered {control!r}"
Issue-Key: iam__mailmanager.create-ingress-point-outside-traffic-policy-arn-condition-denied|run#20|AssertionError|assert control == past_auth, f"the granted traffic policy was answered {control!r}"
Issue-Key: iam__mailmanager.create-ingress-point-with-tags-without-tag-resource-permission-denied|run#17|AssertionError|assert control == past_auth, f"the untagged request was answered {control!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Mail Manager CreateIngressPoint cannot resolve a rule set that exists

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIngressPoint

## Description
Cause 1 of 1: CreateIngressPoint answers ValidationException 'Rule set does not exist: <rule-set-id>' for a rule set created in the same run and listed by the service, so every ingress-point trace fails before its authorization case is reached.

AWS: recorded behavior only. CreateIngressPoint resolves RuleSetId against the rule sets the account holds (ListRuleSets shows it) and proceeds; a rule set that does exist is never reported as missing. Only then is the request authorized — ses:CreateIngressPoint with the ingress-point type, the rule-set ARN and the traffic-policy ARN in the request context — so a request outside those conditions, or a tagged request from a caller without the tagging permission, is refused with AccessDeniedException naming the caller, the action and the failing condition.

Emulator: four different ingress-point requests — an OPEN endpoint under an OPEN-only condition, a listed rule set, a granted traffic policy, and an untagged control request — all answer ('ValidationException', 'Rule set does not exist: rs-<id>'), with the id being the rule set the run just created.

Why: ingress points cannot be created at all, and the IAM conditions the traces exercise (type, rule-set ARN, traffic-policy ARN, request tags) are unreachable.

Fix: the CreateIngressPoint handler's RuleSetId resolution against Mail Manager state (and, once requests reach it, the authorization step that follows).

Traces: iam__mailmanager.create-ingress-point-of-a-type-outside-its-type-condition-denied, iam__mailmanager.create-ingress-point-outside-rule-set-arn-condition-denied, iam__mailmanager.create-ingress-point-outside-traffic-policy-arn-condition-denied, iam__mailmanager.create-ingress-point-with-tags-without-tag-resource-permission-denied.

## Evidence
"an OPEN endpoint under the OPEN-only condition got ('ValidationException', 'Rule set does not exist: rs-81ac663823474e1a975481df')"; "the listed rule set was answered ('ValidationException', 'Rule set does not exist: rs-874c199ad2c244a2aca1e2ae')"; same for the granted traffic policy and the untagged request (the rule-set ids are per-run values).

## Steps to Reproduce
1. CreateRuleSet and confirm it appears in ListRuleSets.
2. CreateIngressPoint referencing that RuleSetId (with a traffic policy).
3. Observe ValidationException 'Rule set does not exist: <id>'.
