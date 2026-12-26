Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.create-open-id-connect-provider-duplicate-url-rejected iam.duplicate-create-returns-entityalreadyexists iam.op-contract-create-openid-connect-provider
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.create-open-id-connect-provider-duplicate-url-rejected|run#11|AssertionError|assert message == f"Provider with url {url} already exists.", (
Issue-Key: iam.duplicate-create-returns-entityalreadyexists|run#45|AssertionError|assert msg_oidc == f"Provider with url {oidc_url} already exists.", f"oidc: unexpected message {msg_oidc!r}"
Issue-Key: iam.op-contract-create-openid-connect-provider|run#14|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 94907178d8846cbda3430f2aea219eb31d4d14c0

# iam CreateOpenIDConnectProvider: the duplicate-URL EntityAlreadyExists message is emulator-authored prose instead of AWS's "Provider with url <url> already exists."

> _Note: this issue was identified against the code base at commit `94907178d8846cbda3430f2aea219eb31d4d14c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOpenIDConnectProvider

## Description
Cause 1 of 1: the EntityAlreadyExists refusal CreateOpenIDConnectProvider serves for a second provider on an issuer URL the account already holds carries a message the emulator wrote for itself, not the sentence IAM emits for that class. Failing checks: iam.create-open-id-connect-provider-duplicate-url-rejected, iam.duplicate-create-returns-entityalreadyexists, iam.op-contract-create-openid-connect-provider.

AWS: Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model) — CreateOpenIDConnectProvider declares EntityAlreadyExistsException, errorKind client, httpError 409, awsQueryError code EntityAlreadyExists/409; Url is OpenIDConnectProviderUrlType @length 1..255 and its doc states "You cannot register the same provider multiple times in a single Amazon Web Services account. If you try to submit a URL that has already been used for an OpenID Connect provider in the Amazon Web Services account, you will get an error." The model does not fix the message text; recorded behavior only for the wording: AWS answers HTTP 409, Error.Code EntityAlreadyExists, and Error.Message exactly "Provider with url <Url> already exists." — fixed text "Provider with url " + " already exists.", with the single variable part being the Url member exactly as the request carried it (scheme included, e.g. the https:// issuer URL), not the scheme-stripped stored form. Three independent recordings agree on that template: one for a caller-chosen https host, one for a Cognito user-pool issuer (https://cognito-idp.<region>.amazonaws.com/<poolId>).

Emulator: same code (EntityAlreadyExists) and status, but the message is "An OIDC provider with the URL <Url> already exists. Review the existing providers and resolve the duplicate before trying again." — a sentence AWS never emits, with an added remediation clause.

Why: the EntityAlreadyExists code is shared by every IAM entity, so the message is the only observable that identifies WHICH duplicate was hit. A client (or a CloudFormation/CDK/Terraform provider, or a test suite) that matches on IAM's sentence to distinguish "this OIDC issuer is already registered" from any other EntityAlreadyExists sees no match, and parity assertions on the refusal text fail even though the call was correctly refused.

Fix: the duplicate-URL branch of the CreateOpenIDConnectProvider handler, in the shared message builder it calls — services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/create_open_id_connect_provider.rs around the `store.open_id_connect_providers.contains_key(&arn)` check, which fills EntityAlreadyExistsException.message from `crate::state::open_id_connect_provider_already_exists(&input.url)`. The template belongs in that state helper so every path that reports this collision words it the same way.

Traces: see trace_ids; handler and message source cited above (create_open_id_connect_provider.rs, duplicate-ARN branch at the `contains_key` guard).

## Evidence
iam.create-open-id-connect-provider-duplicate-url-rejected — expected Error.Message "Provider with url https://<unique>.example.com already exists."; got "An OIDC provider with the URL https://<unique>.example.com already exists. Review the existing providers and resolve the duplicate before trying again." (AssertionError at check line 34: `assert message == f"Provider with url {url} already exists."`). Error.Code was EntityAlreadyExists as expected.

iam.duplicate-create-returns-entityalreadyexists — AssertionError at line 211: `oidc: unexpected message 'An OIDC provider with the URL https://sim2real-behav-oidc-<id>.example.com already exists. Review the existing providers and resolve the duplicate before trying again.'` where `f"Provider with url {oidc_url} already exists."` was expected.

iam.op-contract-create-openid-connect-provider — AssertionError at line 40: expected message 'Provider with url https://cognito-idp.<region>.amazonaws.com/<poolId> already exists.', got 'An OIDC provider with the URL https://cognito-idp.<region>.amazonaws.com/<poolId> already exists. Review the existing providers and resolve the duplicate before trying again.'

Fixed text vs variable parts: fixed — "Provider with url " and " already exists."; variable — the Url the request carried (the per-run host/pool id above is an example filling the template, not part of it). The emulator additionally appends a remediation sentence that is not part of AWS's message at all.

## Steps to Reproduce
1. iam.create_open_id_connect_provider(Url="https://<any-unused-issuer>", ThumbprintList=["1"*40], ClientIDList=["client-x"]) — succeeds, returns an ARN.
2. Call iam.create_open_id_connect_provider again with the SAME Url (any ThumbprintList/ClientIDList, present or absent).
3. Observe the ClientError: Error.Code is EntityAlreadyExists (HTTP 409, correct), but Error.Message is "An OIDC provider with the URL <url> already exists. Review the existing providers and resolve the duplicate before trying again." instead of AWS's "Provider with url <url> already exists.".
4. Re-replay the three checks in trace_ids to confirm a fix.
