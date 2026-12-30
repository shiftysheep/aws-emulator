Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: docdb-elastic__kms.cluster-customer-key-alias-resolves-and-grants-docdb-elastic-on-the-key docdb-elastic__kms.create-cluster-with-missing-kms-alias-rejected docdb-elastic__kms.create-cluster-nonexistent-kms-key-rejected docdb-elastic__kms.create-cluster-disabled-kms-key-rejected docdb-elastic__kms.create-cluster-asymmetric-kms-key-rejected docdb-elastic__kms.customer-key-cluster-gets-a-service-grant-and-calls-kms-as-docdb-elastic docdb-elastic__kms.create-cluster-key-policy-denying-create-grant-rejected
Issue-Key: docdb-elastic__kms.cluster-customer-key-alias-resolves-and-grants-docdb-elastic-on-the-key|run#26|AssertionError|assert cluster["kmsKeyId"] == key["Arn"], (
Issue-Key: docdb-elastic__kms.create-cluster-with-missing-kms-alias-rejected|run#20|AssertionError|assert active["kmsKeyId"] == key_arn, (
Issue-Key: docdb-elastic__kms.create-cluster-nonexistent-kms-key-rejected|run#25|AssertionError|assert accepted is None, f"CreateCluster accepted a key KMS does not hold: {accepted!r}"
Issue-Key: docdb-elastic__kms.create-cluster-disabled-kms-key-rejected|run#19|AssertionError|assert accepted is None, f"CreateCluster accepted a disabled key: {accepted!r}"
Issue-Key: docdb-elastic__kms.create-cluster-asymmetric-kms-key-rejected|run#13|AssertionError|raise AssertionError(f"CreateCluster accepted an asymmetric key: {created['cluster']['status']!r}")
Issue-Key: docdb-elastic__kms.customer-key-cluster-gets-a-service-grant-and-calls-kms-as-docdb-elastic|run#21|AssertionError|assert grants, f"expected a grant on the key for {grantee}, found none"
Issue-Key: docdb-elastic__kms.create-cluster-key-policy-denying-create-grant-rejected|run#16|AssertionError|assert direct == ("AccessDeniedException", _denial_text(denied, direct[1])), (
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Trace-Services: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda com.amazonaws.kms#TrentService
Issue-Commit: 3b52455b95d8a9ae826e8b01bb3d0809c0f6aeba

# docdb-elastic__kms: 6 net-new causes — CreateCluster never resolves or validates kmsKeyId against KMS (alias stored verbatim; nonexistent, disabled and asymmetric keys accepted), mints no service grant on a customer key, and KMS CreateGrant refuses a service-principal grantee with InvalidArnException

> _Note: this issue was identified against the code base at commit `3b52455b95d8a9ae826e8b01bb3d0809c0f6aeba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Six net-new root causes in the DocumentDB Elastic customer-managed-key (CMK) path, all observed under the docdb-elastic__kms group (1/8). docdb-elastic itself answers every single-service check (41/41), so these are fidelity defects in the KMS-facing part of CreateCluster plus one in KMS's own CreateGrant.

Shared model reference (services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/smithy-model/com-amazonaws-docdbelastic-chimeradblionfishservicelambda.json): CreateCluster POST /cluster, input member kmsKeyId (String, optional), documented as "The KMS key identifier is the Amazon Resource Name (ARN) for the KMS encryption key. If you are creating a cluster using the same Amazon account that owns this KMS encryption key, you can use the KMS key alias instead of the ARN as the KMS encryption key." Modeled errors include ValidationException (400) and AccessDeniedException (403). The exact refusal wording of each arm is recorded behavior only and is reproduced per cause. No existing open issue covers this surface; the related open issue 20261229T143122Z-docdb-elastic-iam-docdb-elastic-operations-are-served-without-iam-authorization.md covers IAM authorization of docdb-elastic operations only and does not cover any cause below.

Cause 1 of 6: CreateCluster stores the kmsKeyId value verbatim instead of resolving a KMS alias to the key ARN, so the cluster reports 'alias/<name>' as its kmsKeyId forever.
Failing checks: docdb-elastic__kms.cluster-customer-key-alias-resolves-and-grants-docdb-elastic-on-the-key, docdb-elastic__kms.create-cluster-with-missing-kms-alias-rejected
AWS: the model explicitly allows an alias in place of the key ARN, and the created cluster records the key the alias resolves to — GetCluster/CreateCluster report cluster.kmsKeyId as the KMS key ARN 'arn:<partition>:kms:<region>:<account>:key/<key id>' (the alias is an input form only, never an output value). The variable parts are the partition, Region, account and key id of the key the alias targets, all taken from the resolved key; 'alias/' never appears in the response.
Emulator: GetCluster/CreateCluster report cluster.kmsKeyId = 'alias/<the alias name sent in the request>' (observed 'alias/sim2real-xsvc-elastic-0c36f4628df8' and 'alias/sim2real-xsvc-elastic-258109eb62cd'), i.e. the request value echoed back with no KMS lookup. Because the control cluster of create-cluster-with-missing-kms-alias-rejected fails on this, that check's later arm — CreateCluster naming an absent alias must be refused ValidationException 400 relaying KMS's "Alias arn:<partition>:kms:<region>:<account>:alias/<name> is not found. (Service: AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: <uuid>; Proxy: null)" — is never graded and is blocked behind this cause.

Cause 2 of 6: CreateCluster accepts a kmsKeyId naming a key KMS does not hold, instead of refusing it.
Failing check: docdb-elastic__kms.create-cluster-nonexistent-kms-key-rejected
AWS: refused HTTP 400 ValidationException relaying KMS's own NotFoundException. Fixed text: "Key '<key arn>' does not exist (Service: AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: <uuid>; Proxy: null)"; the variable parts are the key ARN taken from the request's kmsKeyId and a per-call KMS request id (a UUID; that id is a per-run value, not part of the template). No cluster of that name appears in ListClusters afterwards.
Emulator: HTTP 200 with a full cluster body — clusterArn, clusterEndpoint, status 'CREATING', and kmsKeyId echoing the made-up key ARN — so a key that does not exist in KMS is accepted and a cluster is created against it.

Cause 3 of 6: CreateCluster accepts a customer key that is Disabled in KMS, instead of refusing it.
Failing check: docdb-elastic__kms.create-cluster-disabled-kms-key-rejected
AWS: refused HTTP 400 ValidationException with the fixed message "KMS Key is Disabled (Service: null; Status Code: 0; Error Code: null; Request ID: null; Proxy: null)" (no variable parts). No cluster appears under the requested name and the key gains no grant; once kms.EnableKey restores the key the identical request is accepted, so only key state blocked it. KMS itself already refuses the key correctly in this emulator (generate_data_key answers DisabledException "<key arn> is disabled."), so only CreateCluster's key check is missing.
Emulator: HTTP 200 with status 'CREATING' and kmsKeyId set to the disabled key's ARN; the key's state is never read.

Cause 4 of 6: CreateCluster accepts an asymmetric (RSA_2048) KMS key, instead of refusing it — elastic clusters can only encrypt with a symmetric key.
Failing check: docdb-elastic__kms.create-cluster-asymmetric-kms-key-rejected
AWS: refused HTTP 400 ValidationException relaying KMS's InvalidKeyUsageException. Fixed text: "You cannot generate a data key with an asymmetric CMK (Service: AWSKMS; Status Code: 400; Error Code: InvalidKeyUsageException; Request ID: <uuid>; Proxy: null)"; the only variable part is the per-call KMS request id. The refused cluster name must not be listed and the key must gain no grant, while the asymmetric key itself stays usable for Encrypt/Decrypt.
Emulator: HTTP 200 with cluster.status 'CREATING' — the key's KeySpec/KeyUsage is never consulted.

Cause 5 of 6: a cluster created with a customer managed key mints no KMS grant for the Regional docdb-elastic service principal, so ListGrants on the key stays empty and nothing is retired when the cluster is deleted.
Failing check: docdb-elastic__kms.customer-key-cluster-gets-a-service-grant-and-calls-kms-as-docdb-elastic
AWS: recorded behavior only — creating a CMK-encrypted elastic cluster creates one or more grants on the key whose GranteePrincipal is 'docdb-elastic.<region>.amazonaws.com' and whose RetiringPrincipal is that same principal, allowing at least CreateGrant, Decrypt, DescribeKey, GenerateDataKey and GenerateDataKeyWithoutPlaintext; the grant's KeyId is the key ARN; DeleteCluster retires it, so ListGrants for that grantee returns none once the cluster is gone. The service's own CreateGrant, DescribeKey, GenerateDataKey and Decrypt calls on the key are recorded in CloudTrail with userIdentity.invokedBy 'docdb-elastic.amazonaws.com'. The variable parts are the Region in the grantee principal and the key ARN.
Emulator: kms.ListGrants(KeyId=<key ARN>) returns no grant with that grantee at all ('expected a grant on the key for docdb-elastic.us-west-2.amazonaws.com, found none'), so neither the grant's operation set, nor its retiring principal, nor its retirement on DeleteCluster, nor the service's CloudTrail-visible KMS calls can be observed.

Cause 6 of 6: KMS CreateGrant refuses an AWS service principal as GranteePrincipal with InvalidArnException instead of accepting the grantee and evaluating the key policy.
Failing check: docdb-elastic__kms.create-cluster-key-policy-denying-create-grant-rejected
AWS: CreateGrant(KeyId=<key arn>, GranteePrincipal='docdb-elastic.<region>.amazonaws.com', Operations=['Decrypt']) against a key whose key policy carries an explicit Deny of kms:CreateGrant for the account root reaches authorization and is refused HTTP 400 AccessDeniedException. Fixed text: "User: <caller principal ARN> is not authorized to perform: kms:CreateGrant on resource: <key arn> with an explicit deny in a resource-based policy." optionally continued by " Go to <console authorization-details URL> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization id>" — the caller ARN comes from the signing identity (sts:GetCallerIdentity), the key ARN from the request, and the console URL/authorization id are per-request values, not part of the template. (Smithy: kms CreateGrant models InvalidArnException 400 and GranteePrincipal pattern ^[\w+=,.@:/-]+$ with a separate GranteeServicePrincipal member; the recording shows AWS resolving a service-principal grantee name far enough to reach key-policy authorization.)
Emulator: HTTP 400 InvalidArnException with message "ARN is not valid: docdb-elastic.us-west-2.amazonaws.com" — the grantee is rejected as a malformed ARN before any key-policy evaluation, so the explicit deny is never reached. Everything the check grades after that point (CreateCluster against the deny-CreateGrant key must be refused AccessDeniedException relaying KMS's denial with "(Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <uuid>; Proxy: null)", no cluster and no leftover grant, then acceptance once the original key policy is restored) is blocked behind this refusal.

Why: a client cannot tell a usable customer key from an unusable one. Three key configurations AWS rejects at create time (a key KMS does not hold, a Disabled key, an asymmetric key) all come back status CREATING, so a cluster that could never encrypt its storage looks healthy and the failure is deferred to run time instead of surfacing as a 400 at the API. Because an alias is never resolved, any client that reads cluster.kmsKeyId to find the key behind a cluster — a key-rotation audit, a deletion-safety check, a CloudFormation drift read — gets an alias string where a key ARN is required, and an alias repointed at a different key silently changes the answer. Because no service grant is minted, a reviewer auditing which principals may use the key sees nothing and a key-deletion safety check reports the key unused, while nothing is left to retire on DeleteCluster. Finally, a caller granting KMS access to an AWS service principal gets InvalidArnException rather than an authorization verdict, so service-principal grants cannot be exercised or audited at all.

Fix: CreateCluster's kmsKeyId admission and KMS plumbing in the docdb-elastic service crate — resolve an alias (or alias ARN) to the key ARN before the cluster record is written and store only the key ARN (causes 1-2), check the resolved key's existence, KeyState and KeySpec/KeyUsage and refuse with the relayed KMS ValidationException wording (causes 2-4), and mint a grant for the Regional docdb-elastic principal on create and retire it on DeleteCluster, recording the service's KMS calls as invoked by docdb-elastic.amazonaws.com (cause 5). Cause 6 belongs in the KMS crate's CreateGrant handler: accept a service-principal grantee name as GranteePrincipal and evaluate the key policy (including explicit Deny of kms:CreateGrant) before any ARN-shape refusal.

Traces: the failing check ids listed per cause above.

## Evidence
Suite context: docdb-elastic__kms 1/8 (12%), 7 failed; docdb-elastic 41/41 (100%).

Cause 1 — alias stored verbatim:
  File "check_docdb_elastic__kms_cluster_customer_key_alias_resolves_and_grants_docdb_elastic_on_the_key.py", line 221, in run
    assert cluster["kmsKeyId"] == key["Arn"], (
  AssertionError: the cluster should record the key ARN the alias names, got 'alias/sim2real-xsvc-elastic-0c36f4628df8'
  File "check_docdb_elastic__kms_create_cluster_with_missing_kms_alias_rejected.py", line 234, in run
    assert active["kmsKeyId"] == key_arn, (
  AssertionError: expected the control cluster to report the key its alias names, got 'alias/sim2real-xsvc-elastic-258109eb62cd'

Cause 2 — nonexistent key accepted (expected ValidationException 400 relaying KMS NotFoundException):
  File "check_docdb_elastic__kms_create_cluster_nonexistent_kms_key_rejected.py", line 203, in run
    assert accepted is None, f"CreateCluster accepted a key KMS does not hold: {accepted!r}"
  AssertionError: CreateCluster accepted a key KMS does not hold: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'cluster': {..., 'kmsKeyId': 'arn:aws:kms:us-west-2:000000000000:key/882884eb-...', 'status': 'CREATING', ...}}
  Check assertion: code == "ValidationException" and message starts "Key '<missing arn>' does not exist (Service: AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: " and ends "; Proxy: null)". KMS itself already answers describe_key for that ARN with ("NotFoundException", "Key '<arn>' does not exist").

Cause 3 — disabled key accepted (expected ValidationException 400 'KMS Key is Disabled (Service: null; Status Code: 0; Error Code: null; Request ID: null; Proxy: null)'):
  File "check_docdb_elastic__kms_create_cluster_disabled_kms_key_rejected.py", line 218, in run
    assert accepted is None, f"CreateCluster accepted a disabled key: {accepted!r}"
  AssertionError: CreateCluster accepted a disabled key: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'cluster': {'status': 'CREATING', 'kmsKeyId': 'arn:aws:kms:us-west-2:000000000000:key/8128e7bb-...', ...}}
  In the same run kms.generate_data_key on that key correctly answered ("DisabledException", "<key arn> is disabled.").

Cause 4 — asymmetric key accepted (expected ValidationException 400 'You cannot generate a data key with an asymmetric CMK (Service: AWSKMS; Status Code: 400; Error Code: InvalidKeyUsageException; Request ID: <id>; Proxy: null)'):
  File "check_docdb_elastic__kms_create_cluster_asymmetric_kms_key_rejected.py", line 194, in run
    raise AssertionError(f"CreateCluster accepted an asymmetric key: {created['cluster']['status']!r}")
  AssertionError: CreateCluster accepted an asymmetric key: 'CREATING'

Cause 5 — no service grant on the customer key:
  File "check_docdb_elastic__kms_customer_key_cluster_gets_a_service_grant_and_calls_kms_as_docdb_elastic.py", line 261, in run
    assert grants, f"expected a grant on the key for {grantee}, found none"
  AssertionError: expected a grant on the key for docdb-elastic.us-west-2.amazonaws.com, found none
  Expected grant operations {CreateGrant, Decrypt, DescribeKey, GenerateDataKey, GenerateDataKeyWithoutPlaintext} with RetiringPrincipal == the same service principal.

Cause 6 — CreateGrant to a service principal refused as a bad ARN:
  File "check_docdb_elastic__kms_create_cluster_key_policy_denying_create_grant_rejected.py", line 207, in run
    assert direct == ("AccessDeniedException", _denial_text(denied, direct[1])), (
  AssertionError: a direct CreateGrant should meet the explicit deny with its authorization id, got ('InvalidArnException', 'ARN is not valid: docdb-elastic.us-west-2.amazonaws.com')
  Expected: ("AccessDeniedException", "User: <caller arn> is not authorized to perform: kms:CreateGrant on resource: <key arn> with an explicit deny in a resource-based policy.")

## Steps to Reproduce
Common setup: ec2 network with >=2 subnets in distinct AZs plus a security group; kms.CreateKey; docdb-elastic.CreateCluster(clusterName=<n>, authType='PLAIN_TEXT', adminUserName=<u>, adminUserPassword=<p>, shardCapacity=2, shardCount=1, shardInstanceCount=1, subnetIds=<subnets>, vpcSecurityGroupIds=[<sg>], kmsKeyId=<as stated>).

Cause 1: kms.CreateAlias(AliasName='alias/<n>', TargetKeyId=<key arn>); CreateCluster with kmsKeyId='alias/<n>'; wait for ACTIVE and call GetCluster -> cluster.kmsKeyId is 'alias/<n>' instead of the key ARN kms.DescribeKey(KeyId='alias/<n>') resolves to.

Cause 2: CreateCluster with kmsKeyId='arn:aws:kms:<region>:<account>:key/<random uuid>' (kms.DescribeKey on it answers NotFoundException) -> HTTP 200, cluster status 'CREATING', instead of ValidationException 400 relaying "Key '<arn>' does not exist (Service: AWSKMS; ... Error Code: NotFoundException; Request ID: <uuid>; Proxy: null)"; the cluster then appears in ListClusters.

Cause 3: kms.DisableKey(KeyId=<key>), confirm DescribeKey reads KeyState 'Disabled' and generate_data_key answers DisabledException; CreateCluster with that key -> HTTP 200 'CREATING' instead of ValidationException 400 'KMS Key is Disabled (Service: null; Status Code: 0; Error Code: null; Request ID: null; Proxy: null)'. Re-enable the key and repeat: the identical request must be the one that succeeds.

Cause 4: kms.CreateKey(KeySpec='RSA_2048', KeyUsage='ENCRYPT_DECRYPT'); CreateCluster with that key ARN -> HTTP 200 'CREATING' instead of ValidationException 400 'You cannot generate a data key with an asymmetric CMK (Service: AWSKMS; Status Code: 400; Error Code: InvalidKeyUsageException; Request ID: <uuid>; Proxy: null)'.

Cause 5: CreateCluster with a healthy symmetric CMK, wait for ACTIVE, then kms.ListGrants(KeyId=<key arn>) -> no grant whose GranteePrincipal is 'docdb-elastic.<region>.amazonaws.com'. On AWS such a grant exists (operations include CreateGrant, Decrypt, DescribeKey, GenerateDataKey, GenerateDataKeyWithoutPlaintext; RetiringPrincipal is the same principal) and is retired by DeleteCluster.

Cause 6: kms.PutKeyPolicy(KeyId=<key>, PolicyName='default', Policy=<Allow kms:* to arn:aws:iam::<account>:root plus Deny kms:CreateGrant to the same root>); kms.CreateGrant(KeyId=<key arn>, GranteePrincipal='docdb-elastic.<region>.amazonaws.com', Operations=['Decrypt']) -> InvalidArnException 400 'ARN is not valid: docdb-elastic.<region>.amazonaws.com' instead of AccessDeniedException 400 'User: <caller arn> is not authorized to perform: kms:CreateGrant on resource: <key arn> with an explicit deny in a resource-based policy.'
