Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds eks__iam.ack-capability-keeps-disabled-services-as-supplied-and-grants-its-role-access eks__iam.update-capability-reconfigures-and-swaps-role-without-a-version-change eks__iam.addon-update-preserve-keeps-a-cluster-edit-and-the-irsa-role-annotation eks__iam.capability-role-trust-without-tag-session-rejected eks__iam.update-capability-naming-a-missing-iam-role-rejected
Issue-Key: eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds|run#22|AssertionError|assert own_arn in entries, f"no access entry for the capability role among {len(entries)}"
Issue-Key: eks__iam.ack-capability-keeps-disabled-services-as-supplied-and-grants-its-role-access|_wait#19|AssertionError|raise AssertionError(f"{what}: not settled after {budget_s:.0f}s, last read {value!r}")
Issue-Key: eks__iam.update-capability-reconfigures-and-swaps-role-without-a-version-change|_wait#27|AssertionError|raise AssertionError(f"{what}: not settled after {budget_s:.0f}s, last read {value!r}")
Issue-Key: eks__iam.addon-update-preserve-keeps-a-cluster-edit-and-the-irsa-role-annotation|run#30|AssertionError|assert env.get(_EDITED[0]) == _EDITED[1], f"the edit read back as {env.get(_EDITED[0])!r}"
Issue-Key: eks__iam.capability-role-trust-without-tag-session-rejected|_refusal#16|AssertionError|raise AssertionError("the call succeeded where a refusal was expected")
Issue-Key: eks__iam.update-capability-naming-a-missing-iam-role-rejected|run#20|AssertionError|assert refused == ("InvalidParameterException", _TRUST_REFUSAL), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# EKS capabilities: no access entry for the capability role, addon preserve-edit lost, and the capability-role trust refusal is wrong

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCapability, UpdateCapability, UpdateAddon

## Description
Cause 1 of 4: creating or updating a capability does not create the cluster access entry for the capability's role.
AWS: recorded behavior only. When a capability is created (or its roleArn swapped) EKS grants that role cluster access — ListAccessEntries for the cluster includes the capability role's ARN alongside the creator's, and the new role replaces the old one on an update.
Emulator: the listing only ever contains the creating principal ('no access entry for the capability role among 1'; 'not settled after 5s, last read {arn:aws:iam::<account>:user/emulator}').
Why: the role a capability runs as has no access to the cluster, so anything that reads access entries to verify a capability's wiring is wrong.
Fix: the CreateCapability/UpdateCapability handlers' access-entry side effect.
Traces: eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds, eks__iam.ack-capability-keeps-disabled-services-as-supplied-and-grants-its-role-access, eks__iam.update-capability-reconfigures-and-swaps-role-without-a-version-change.

Cause 2 of 4: an addon update with resolve-conflicts PRESERVE does not keep an out-of-band cluster edit (and the IRSA role annotation it carries).
AWS: PRESERVE leaves the edited field in place after the update; reading it back returns the edit.
Emulator: the edit reads back as None.
Why: the whole point of PRESERVE is lost — a client's customisations are silently dropped by an addon update.
Fix: the UpdateAddon handler's resolveConflicts handling over addon/cluster state.
Traces: eks__iam.addon-update-preserve-keeps-a-cluster-edit-and-the-irsa-role-annotation.

Cause 3 of 4: a capability role whose trust policy omits sts:TagSession is accepted.
AWS: the role must trust capabilities.eks.amazonaws.com for BOTH sts:AssumeRole and sts:TagSession; otherwise the call is refused with InvalidParameterException and the message 'The trust policy for the provided role is invalid. The policy must include sts:AssumeRole and sts:TagSession actions granting access to the AWS service capabilities.eks.amazonaws.com' (fixed text, no variable parts).
Emulator: the call succeeds where that refusal is required.
Why: a capability is created on a role EKS could never assume, and the misconfiguration is only discovered later (or never).
Fix: the capability handlers' trust-policy validation of roleArn.
Traces: eks__iam.capability-role-trust-without-tag-session-rejected.

Cause 4 of 4: UpdateCapability naming a role that does not exist answers a different message.
AWS: a role EKS cannot assume — a missing one included — draws the same InvalidParameterException with the trust-policy message quoted in Cause 3.
Emulator: InvalidParameterException with 'roleArn Nonexistent role or missing eks service principal in trust policy: <role-arn>' (the ARN is the request's value; the surrounding text is the divergence).
Why: clients matching the documented refusal text do not recognise it, and the refusal leaks an internal field-name prefix.
Fix: the UpdateCapability role-validation error message.
Traces: eks__iam.update-capability-naming-a-missing-iam-role-rejected.

## Evidence
Cause 1: 'no access entry for the capability role among 1'; "an access entry for the capability role: not settled after 5s, last read {'arn:aws:iam::000000000000:user/emulator'}".
Cause 2: 'the edit read back as None'.
Cause 3: 'the call succeeded where a refusal was expected'.
Cause 4: got ('InvalidParameterException', 'roleArn Nonexistent role or missing eks service principal in trust policy: arn:aws:iam::<account>:role/<name>'); expected ('InvalidParameterException', 'The trust policy for the provided role is invalid. The policy must include sts:AssumeRole and sts:TagSession actions granting access to the AWS service capabilities.eks.amazonaws.com').

## Steps to Reproduce
Cause 1: create a cluster capability with a role; ListAccessEntries for the cluster — the capability role is absent. Swap the role with UpdateCapability — still absent.
Cause 2: edit an addon-managed field out of band, UpdateAddon with resolveConflicts=PRESERVE, read the field back.
Cause 3: create a capability with a role whose trust policy grants only sts:AssumeRole to capabilities.eks.amazonaws.com.
Cause 4: UpdateCapability with a roleArn that does not exist and read the refusal message.
