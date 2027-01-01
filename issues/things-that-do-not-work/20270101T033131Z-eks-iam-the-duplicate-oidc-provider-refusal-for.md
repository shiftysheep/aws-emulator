Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected|run#36|AssertionError|assert dup == ("EntityAlreadyExists", 409,
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 94b0e073713f678d9d20123f0ea60606a3dd57eb

# eks/iam: the duplicate-OIDC-provider refusal for a cluster issuer carries the wrong message text — 'Provider with url <url> already exists.' instead of AWS's 'An OIDC provider with the URL <url> already exists. Review the existing providers and resolve the duplicate before trying again.'

> _Note: this issue was identified against the code base at commit `94b0e073713f678d9d20123f0ea60606a3dd57eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOpenIDConnectProvider

## Description
ONE net-new root cause in the EKS-issuer → IAM OIDC-provider registration flow, grounded in the behavioral check the suite report lists under '### eks' and marks neither ALREADY FILED nor OWNED by any open issue's replay key. Number of causes to close before submitting: 1.

Related prior art, named here because it does NOT cover this check: open issue 20261228T050623Z-eks-4-net-new-causes-the-published-oidc.md (cause 1) and 20261225T033434Z-eks-cluster-responses-publish-an-oidc-issuer-whose.md describe the SHAPE of the published issuer authority ('oidc.' glued onto an IP literal); this check gets past that — the issuer shape, the minted provider ARN, GetOpenIDConnectProvider, the listing, the delete/NoSuchEntity read-back and the re-registration are all exercised, and the only divergence is the MESSAGE of the duplicate refusal. This is not a REOPENS: no fixed issue claimed to fix this call, and the call is refused with the right code and status.

Cause 1 of 1: CreateOpenIDConnectProvider, called a second time with the Url of a cluster's identity.oidc.issuer that is already registered, is refused with the correct error code and HTTP status but with a message whose text is not AWS's. Failing check id: eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected.
AWS:      Smithy com.amazonaws.iam#CreateOpenIDConnectProvider (awsQuery) takes a required Url (OpenIDConnectProviderUrlType, @length 1..255) and models EntityAlreadyExistsException with awsQueryError code 'EntityAlreadyExists' and httpResponseCode 409. The message text is recorded behavior only (the model carries no message template): registering a second provider for an already-registered Url is refused 409 EntityAlreadyExists with the message 'An OIDC provider with the URL <url> already exists. Review the existing providers and resolve the duplicate before trying again.' Fixed text: everything except <url>; the one variable part is <url>, the Url value taken from the request (here the cluster issuer the emulator itself published). The sentence is the requirement; the particular issuer host/path in any one run is not.
Emulator: the code and status are right — the refusal is ('EntityAlreadyExists', 409, ...) — but the message reads 'Provider with url https://oidc.127.0.0.1/id/9C0EDA12DBC7B300F27CFBB553172C01 already exists.' That is a different sentence: it opens 'Provider with url' instead of 'An OIDC provider with the URL', spells the member lower-case, and omits the whole second sentence 'Review the existing providers and resolve the duplicate before trying again.' (The host/hex id in that string are this environment's values and are not part of the defect.) Because the refusal assertion fails there, the rest of the flow the check would grade after it (the listing still holding exactly the one provider ARN, the NoSuchEntity read-back after delete, the re-registration minting the same ARN, and the issuer being unchanged across the round trip) is left ungraded in this run.
Why:      the message is the only part of an EntityAlreadyExists refusal that tells an operator WHICH duplicate to resolve and what to do about it. Tooling that sets up IRSA (eksctl, Terraform's iam_openid_connect_provider, CDK, hand-rolled bootstrap scripts) commonly matches or surfaces this text when deciding whether an existing provider is the same one; against the emulator they get a sentence AWS never sends, so a message-matching branch takes the wrong arm and a human reading the log sees guidance AWS would have given them stripped out.
Fix:      the IAM crate's CreateOpenIDConnectProvider handler (services/service-com-amazonaws-iam-awsidentitymanagementv20100508) — the duplicate-Url check that raises EntityAlreadyExistsException — must format the message as AWS words it, substituting only the request's Url into the fixed sentence pair; the error code and 409 status it already serves are correct and must not change.
Traces:   eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected.

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 403/459 passed (87.8%), 50 mismatched, 6 errored, 0 skipped, 0 unloadable; bootstrap_signal false. Service '### eks': 329/360 (91%) with 31 failures, 30 of them marked OWNED by open issues; this is the remainder.

[mismatch] eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected:
  File "check_eks_cluster_oidc_issuer_registers_once_as_iam_provider_duplicate_rejected.py", line 218, in run
    assert dup == ("EntityAlreadyExists", 409, ...)
  AssertionError: a second provider for the cluster issuer was answered ('EntityAlreadyExists', 409, 'Provider with url https://oidc.127.0.0.1/id/9C0EDA12DBC7B300F27CFBB553172C01 already exists.')

  Expected (AWS, with the run-specific URL masked to <url> by the check itself): ('EntityAlreadyExists', 409, 'An OIDC provider with the URL <url> already exists. Review the existing providers and resolve the duplicate before trying again.')
  Actual: ('EntityAlreadyExists', 409, 'Provider with url <url> already exists.')

  Fixed text of the required message: 'An OIDC provider with the URL ' + <url> + ' already exists. Review the existing providers and resolve the duplicate before trying again.' Variable part: <url> only — the Url member of the request (the cluster's identity.oidc.issuer). The check masks it with the regex '(?<=the URL )https://\\S+(?= already exists\\.)', so the emulator's wording additionally defeats the mask and leaks the raw per-run URL into the comparison; the IP literal and 32-hex id in the observed string are this environment's values, not the requirement.

  Everything the check grades BEFORE this point passed against the emulator: three DescribeCluster reads returned one stable issuer, it is an https URL with no port/userinfo/query/fragment and a /id/<32 upper-case hex> path, the first CreateOpenIDConnectProvider minted arn:<partition>:iam::<account>:oidc-provider/<host><path>, and GetOpenIDConnectProvider echoed Url and ClientIDList. Smithy confirms the modelled refusal: CreateOpenIDConnectProvider errors include EntityAlreadyExistsException with awsQueryError {code: EntityAlreadyExists, httpResponseCode: 409}. This is not a runner artefact — the emulator served the refusal, it is only its message that diverges, and the divergence is in the FIXED text, not in a per-run value.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 eks/ec2/iam clients at it.
1. Create an IAM role trusted by eks.amazonaws.com with AmazonEKSClusterPolicy attached, CreateCluster with it over two subnets in supported zones, and poll DescribeCluster to ACTIVE.
2. Read issuer = cluster.identity.oidc.issuer from DescribeCluster; let host_path = '<host><path>' of that URL.
3. iam.create_open_id_connect_provider(Url=issuer, ClientIDList=['sts.amazonaws.com']) — succeeds, returning arn:<partition>:iam::<account>:oidc-provider/<host_path>.
4. Call iam.create_open_id_connect_provider(Url=issuer, ClientIDList=['sts.amazonaws.com']) AGAIN and read Error.Code, ResponseMetadata.HTTPStatusCode and Error.Message. Expect ('EntityAlreadyExists', 409, 'An OIDC provider with the URL <issuer> already exists. Review the existing providers and resolve the duplicate before trying again.'). Observe the message 'Provider with url <issuer> already exists.' instead.
5. After the fix, confirm the rest of the flow the check grades after the refusal also holds: ListOpenIDConnectProviders still reports exactly the one ARN for that issuer, DeleteOpenIDConnectProvider then GetOpenIDConnectProvider answers ('NoSuchEntity', 404, 'OpenIDConnect Provider not found for arn <arn>'), re-registering the same issuer mints the SAME ARN, and DescribeCluster still reports the unchanged issuer.
6. Re-replay eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected to confirm.
