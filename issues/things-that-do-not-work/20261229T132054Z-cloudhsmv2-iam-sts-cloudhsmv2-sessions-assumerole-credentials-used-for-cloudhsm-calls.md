Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudhsmv2__iam__sts.assumed-role-session-credentials-sign-cloudhsm-calls-and-need-their-token cloudhsmv2__iam__sts.explicit-deny-overrides-cloudhsm-wildcard-allow-for-role-session-denied cloudhsmv2__iam__sts.session-policy-narrows-role-cloudhsm-permissions-denied
Issue-Key: cloudhsmv2__iam__sts.assumed-role-session-credentials-sign-cloudhsm-calls-and-need-their-token|run#14|AssertionError|assert keys["AccessKeyId"].startswith("ASIA"), (
Issue-Key: cloudhsmv2__iam__sts.explicit-deny-overrides-cloudhsm-wildcard-allow-for-role-session-denied|run#14|AssertionError|assert keys["AccessKeyId"].startswith("ASIA"), (
Issue-Key: cloudhsmv2__iam__sts.session-policy-narrows-role-cloudhsm-permissions-denied|run#15|AssertionError|assert keys["AccessKeyId"].startswith("ASIA"), (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cloudhsmv2#BaldrApiService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# cloudhsmv2 sessions: AssumeRole credentials used for CloudHSM calls carry an EMUL-class AccessKeyId instead of ASIA

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
1 cause.

Cause 1 of 1: Every session minted for these CloudHSM checks carries an access key id in an 'EMUL'/'EMULATOR...' class, so the credential-shape assertion fails before the CloudHSM authorization legs are reached.

AWS: temporary credentials from sts:AssumeRole carry an AccessKeyId of exactly 20 characters in the ASIA class (ASIA + 16 uppercase alphanumerics); long-term keys use AKIA. The class is how clients and tooling tell a temporary credential from a long-term one. Recorded behavior only for the exact character set; the ASIA/AKIA split is AWS-documented (https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_identifiers.html#identifiers-unique-ids).

Emulator: AssumeRole returns an AccessKeyId whose first four characters are 'EMUL' (e.g. an 'EMULATORAS...' id), so the session key is not of the ASIA class.

Why: a client that classifies credentials by key prefix (SDK credential-provider diagnostics, key-class policy checks, anything that asserts a session key is temporary) misclassifies every emulator session; and because the shape assertion fails first, the CloudHSM authorization behaviour these checks cover (explicit deny over a wildcard allow, session-policy narrowing, token-required signing) is never exercised at all.

Note: open issues already describe this key class for other suites (20261027T130805Z-sts-5-net-new-behavioral-root-causes-temporary.md, 20261102T105139Z-sts-assumerole-mints-temporary-credentials-with-an-emulator.md, 20261115T051545Z-sts-assumerole-inside-a-function-still-vends-an-emul-class-accesskeyid.md). None carries these cloudhsmv2 checks' replay keys, so they are filed here.

Fix: the AssumeRole handler's credential minting in the STS service (the access-key-id generator).

Traces: cloudhsmv2__iam__sts.assumed-role-session-credentials-sign-cloudhsm-calls-and-need-their-token, cloudhsmv2__iam__sts.explicit-deny-overrides-cloudhsm-wildcard-allow-for-role-session-denied, cloudhsmv2__iam__sts.session-policy-narrows-role-cloudhsm-permissions-denied

## Evidence
All three checks: "AssertionError: session key id has prefix 'EMUL', expected 'ASIA'". Expected AccessKeyId matching ^ASIA[A-Z0-9]{16}$ (20 chars); actual an EMULATOR-prefixed id.

## Steps to Reproduce
1. Create a role trusted by the account root with a CloudHSM grant and AssumeRole it.
2. Read Credentials.AccessKeyId from the response.
3. Expect a 20-character id beginning 'ASIA'; observe an id beginning 'EMUL'.
