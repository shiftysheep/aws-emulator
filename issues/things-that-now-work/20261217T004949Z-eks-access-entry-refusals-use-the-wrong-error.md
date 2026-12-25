Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.associate-access-policy-on-ec2-linux-entry-rejected eks.update-access-entry-groups-on-ec2-linux-entry-rejected eks.access-scope-trailing-wildcard-admits-matching-namespace-and-forbids-its-neighbour eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected eks.describe-cluster-versions-max-results-bounds-rejected eks.list-nodegroups-max-results-out-of-range-rejected eks.update-cluster-config-unknown-authentication-mode-rejected eks.view-access-policy-forbids-a-secret-read-that-admin-view-permits
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.associate-access-policy-on-ec2-linux-entry-rejected|run#15|AssertionError|assert got == ("InvalidParameterException", _EXPECTED_MESSAGE), (
Issue-Key: eks.update-access-entry-groups-on-ec2-linux-entry-rejected|run#12|AssertionError|assert got == ("InvalidParameterException", _EXPECTED_MESSAGE), (
Issue-Key: eks.access-scope-trailing-wildcard-admits-matching-namespace-and-forbids-its-neighbour|_until#28|AssertionError|raise AssertionError(f"{what} did not happen within {cap:.0f}s; last value {value!r}")
Issue-Key: eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected|run#22|AssertionError|assert parts.port is None and parts.username is None and not parts.query and not parts.fragment, (
Issue-Key: eks|DescribeClusterVersions|InvalidParameterException
Issue-Key: eks.list-nodegroups-max-results-out-of-range-rejected|run#8|AssertionError|assert message == _RANGE_MESSAGE, f"maxResults={size}: message {message!r}"
Issue-Key: eks.update-cluster-config-unknown-authentication-mode-rejected|run#20|AssertionError|assert params.get("AuthenticationMode") == json.dumps("API"), (
Issue-Key: eks.view-access-policy-forbids-a-secret-read-that-admin-view-permits|run#16|AssertionError|assert status == 201, f"creating the secret answered {status}: {body!r}"
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# eks: access-entry refusals use the wrong error code and sentence, a trailing-wildcard access scope forbids its own namespace, the OIDC issuer is not a regional oidc. URL, maxResults bounds messages are wrong (and 0 is refused), Update params are not JSON-encoded, and the served cluster refuses secret creation (7 causes)

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateAccessPolicy

## Description
SEVEN net-new root causes in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend). These are the eks failures the suite report marks neither "ALREADY FILED" nor "OWNED by", excluding the two that are budget starvation already owned by 20261214T192412Z-eks-the-certificate-authority-lifecycle-after-the-in--r2.md (list-pod-identity-associations-max-results-outside-range-rejected and update-access-entry-repeated-token-restamps-the-entry, both "cluster still 'CREATING' when its wait ran out") and the 60-second process timeout on addon-configuration-values-reach-the-in-cluster-workload.

Cause 1 of 7: an operation attempted against a non-STANDARD access entry is refused with the wrong error code and a bespoke sentence.
AWS:      Smithy com.amazonaws.eks: AssociateAccessPolicy and UpdateAccessEntry both model InvalidParameterException (httpError 400) and InvalidRequestException (400). Access-entry types other than STANDARD (EC2_LINUX, EC2_WINDOWS, FARGATE_LINUX, HYBRID_LINUX, ...) admit neither access-policy associations nor kubernetesGroups/username edits, and BOTH operations refuse with code InvalidParameterException and the single message 'This operation can only be performed on Access Entries with a type of "STANDARD".' — the message is entirely fixed text with no variable parts.
Emulator: AssociateAccessPolicy answers InvalidRequestException 'An access policy cannot be associated to an access entry of type EC2_LINUX.' and UpdateAccessEntry answers InvalidParameterException 'kubernetesGroups cannot be specified for an access entry of type EC2_LINUX.' — two different codes and two bespoke per-operation sentences in place of the one shared refusal.
Why:      InvalidRequestException and InvalidParameterException are distinct SDK exception classes; a client catching EKS's modelled InvalidParameterException for this condition does not catch the emulator's InvalidRequestException at all, and message-matching clients see text AWS never emits.
Failing checks: eks.associate-access-policy-on-ec2-linux-entry-rejected, eks.update-access-entry-groups-on-ec2-linux-entry-rejected.

Cause 2 of 7: an access scope whose namespace ends in a wildcard does not admit the namespaces it matches.
AWS:      Smithy: AssociateAccessPolicy.accessScope (AccessScope {type: namespace|cluster, namespaces}). A namespace entry with a trailing '*' matches every namespace with that prefix, so a principal granted a namespaced policy over '<prefix>*' CAN read objects in a namespace matching the prefix and CANNOT read them in a namespace that does not match; the authorization decision reaches the cluster's API server, which answers 200 for the matching namespace and 403 Forbidden for the neighbour.
Emulator: the scoped reader is forbidden in the MATCHING namespace too — the API server answers 403 with 'configmaps "marker" is forbidden: User "<principal>" cannot get resource "configmaps" in API group "" in the namespace "<matching namespace>"' for the whole wait, so the grant never takes effect.
Why:      prefix wildcards are the standard way to scope an access policy across a family of namespaces; treating the wildcard as a literal namespace name denies a principal the access the control plane says it has, and the divergence is a silent authorization failure rather than an API error.
Failing check: eks.access-scope-trailing-wildcard-admits-matching-namespace-and-forbids-its-neighbour.

Cause 3 of 7: the cluster's OIDC issuer is not a regional 'oidc.' URL.
AWS:      Smithy: Cluster.identity.oidc.issuer (OIDC.issuer, "The issuer URL for the OIDC identity provider"). The published issuer is 'https://oidc.<regional EKS endpoint host>/id/<32 upper-case hex>' — an https URL whose HOST is the regional EKS endpoint host under an added 'oidc.' label, with NO port, userinfo, query or fragment, and whose PATH is exactly /id/ followed by 32 upper-case hex digits. IAM then keys an OIDC provider on <host><path> (the provider ARN is arn:<partition>:iam::<account>:oidc-provider/<host><path> and GetOpenIDConnectProvider's Url is <host><path>).
Emulator: DescribeCluster publishes an issuer built from the bare EKS endpoint authority INCLUDING its port and with no 'oidc.' label — 'https://<endpoint-host>:<port>/id/<32 hex>' (the check fails on the port/userinfo/query/fragment assertion before it reaches the host assertion). The /id/<32 upper-case hex> path shape is correct.
Why:      the issuer string is consumed verbatim: IRSA trust policies embed '<host>/id/<ID>' as the Federated principal and as the sub/aud condition key prefix, and IAM derives the OIDC provider ARN and Url from it. A host carrying a port and missing the oidc. label mints a provider ARN that does not match any trust policy a real deployment writes, so the whole IRSA registration path (CreateOpenIDConnectProvider, its duplicate EntityAlreadyExists refusal, and re-registration after delete) is unverifiable.
Failing check: eks.cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected.

Cause 4 of 7: DescribeClusterVersions refuses maxResults=0 and uses the wrong bounds message.
AWS:      Smithy: DescribeClusterVersions.maxResults targets DescribeClusterVersionMaxResults with @range min 1 max 100, but the RECORDED service behavior is wider at the low end: maxResults=0 is ACCEPTED and serves the whole listing (the same set maxResults=100 returns, with no nextToken), while maxResults=101 is refused with InvalidParameterException and the message 'MaxResults must be between 0 to 100' — fixed text, no variable parts.
Emulator: maxResults=0 is REFUSED with InvalidParameterException 'maxResults must be a number between 1 and 100.', so the check dies before it can even reach the 101 case. Both the accepted range and the message wording diverge.
Why:      callers that pass maxResults=0 to mean "no page limit" get a 400 instead of the full listing, and a client matching the documented bounds sentence sees different text with different capitalisation, a different preposition and a trailing period AWS does not emit.
Failing check: eks.describe-cluster-versions-max-results-bounds-rejected.

Cause 5 of 7: ListNodegroups' out-of-range maxResults message is wrong.
AWS:      Smithy: ListNodegroups.maxResults targets ListNodegroupsRequestMaxResults with @range min 1 max 100 and the operation models InvalidParameterException (400); an out-of-range value is refused with the message 'maxResults needs to be between 1 and 100' — fixed text, no variable parts, no trailing period.
Emulator: the code is right (InvalidParameterException) but the message is 'maxResults must be a number between 1 and 100.' — different wording and a trailing period.
Why:      the two causes together show one shared defect surface: a single generic bounds sentence is emitted for every paginated EKS operation, where AWS words the refusal per operation (and, for DescribeClusterVersions, with a different range). Clients that assert on the refusal text, and any documentation generated from it, are wrong for both.
Failing check: eks.list-nodegroups-max-results-out-of-range-rejected.

Cause 6 of 7: the Update record's params values are not JSON-encoded.
AWS:      Smithy: UpdateClusterConfig returns an Update whose params is a list of UpdateParam {type: UpdateParamType, value: String}; the value doc is "The value of the keys submitted as part of an update request" and the recorded encoding is a JSON document — a string value appears QUOTED, e.g. the AuthenticationMode param of an accessConfig update carries the value "\"API\"" (json.dumps of the mode), not the bare mode.
Emulator: DescribeUpdate/UpdateClusterConfig record params {'AuthenticationMode': 'API'} — the bare, unquoted string.
Why:      a client that json.loads an UpdateParam value (the documented way to read structured params such as a Logging or VpcConfig payload, which are JSON objects) fails on the scalar params, and cannot tell a JSON string from a raw one. The encoding must be uniform across param types.
Failing check: eks.update-cluster-config-unknown-authentication-mode-rejected (whose earlier half — UpdateClusterConfig refusing an authenticationMode outside the enum — already passes).

Cause 7 of 7: the served cluster's Kubernetes API refuses to create a Secret.
AWS:      recorded behavior only (the Kubernetes API served behind the cluster endpoint, not the EKS Smithy model). POST /api/v1/namespaces/<ns>/secrets is a supported core/v1 collection write: it answers 201 with the created Secret for an authorized principal, and 403 Forbidden for one whose RBAC does not permit it. 405 MethodNotAllowed is reserved for a verb the resource genuinely does not support.
Emulator: creating a Secret answers HTTP 405 with {'kind': 'Status', 'status': 'Failure', 'message': 'the server does not allow POST on /api/v1/namespaces/default/secrets', 'reason': 'MethodNotAllowed', 'code': 405} — the collection does not accept writes at all.
Why:      Secret creation is the fixture for every RBAC differential over secrets, which is the single most important EKS access-policy distinction (AmazonEKSAdminViewPolicy may read Secrets, AmazonEKSViewPolicy may not). With POST on secrets unsupported, that differential — and any workload that mounts a Secret it creates — cannot run at all, and the 405 misreports a missing feature as a protocol-level method restriction.
Failing check: eks.view-access-policy-forbids-a-secret-read-that-admin-view-permits.
Fix:      the eks crate's access-entry validation shared by AssociateAccessPolicy/UpdateAccessEntry (cause 1), the access-scope-to-RBAC projection's namespace matcher (cause 2), the cluster state/serializer that derives identity.oidc.issuer from the service endpoint (cause 3), the pagination-bounds validation of DescribeClusterVersions and ListNodegroups and their refusal messages (causes 4-5), the Update/UpdateParam serializer (cause 6), and the served Kubernetes API's core/v1 secrets collection handler (cause 7).
Traces:   the eight failing checks listed in trace_ids.

## Evidence
Suite simparity-behavioral-aws-v1: 365/441 passed; eks 326/359 (91%) with 33 failures, most marked "OWNED by" existing issues. The eight below are net-new.

Cause 1 — [mismatch] associate-access-policy-on-ec2-linux-entry-rejected:
  AssertionError: the EC2_LINUX association was refused ('InvalidRequestException', 'An access policy cannot be associated to an access entry of type EC2_LINUX.'), expected InvalidParameterException 'This operation can only be performed on Access Entries with a type of "STANDARD".'
  [mismatch] update-access-entry-groups-on-ec2-linux-entry-rejected:
  AssertionError: groups on the EC2_LINUX entry were refused ('InvalidParameterException', 'kubernetesGroups cannot be specified for an access entry of type EC2_LINUX.'), expected InvalidParameterException 'This operation can only be performed on Access Entries with a type of "STANDARD".'

Cause 2 — [mismatch] access-scope-trailing-wildcard-admits-matching-namespace-and-forbids-its-neighbour, line 287:
  AssertionError: the scoped reader reading the matching namespace did not happen within 5s; last value (403, {'kind': 'Status', 'status': 'Failure', 'message': 'configmaps "marker" is forbidden: User "sim2real-wcns-r-..." cannot get resource "configmaps" in API group "" in the namespace "s2r...-dev"', 'reason': 'Forbidden', 'code': 403})
  Expected: 200 in the namespace matching the scope's '<prefix>*' entry, 403 only in the non-matching neighbour.

Cause 3 — [mismatch] cluster-oidc-issuer-registers-once-as-iam-provider-duplicate-rejected, line 189:
  assert parts.port is None and parts.username is None and not parts.query and not parts.fragment
  AssertionError: issuer 'https://127.0.0.1:39297/id/83598AECEFB65783C1BB90366B7EDE80' carries a port, userinfo, query or fragment
  The following assertion the check would reach requires parts.hostname == 'oidc.' + urlsplit(eks.meta.endpoint_url).hostname; the emulator's issuer host is the bare endpoint authority with no 'oidc.' label. The /id/<32 upper-case hex> path IS correct.

Cause 4 — [error] describe-cluster-versions-max-results-bounds-rejected:
  botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the DescribeClusterVersions operation: maxResults must be a number between 1 and 100.
  raised by eks.describe_cluster_versions(maxResults=0), which AWS answers 200 with the full listing. The check's expected 101-refusal is ('InvalidParameterException', 'MaxResults must be between 0 to 100').

Cause 5 — [mismatch] list-nodegroups-max-results-out-of-range-rejected, line 183:
  assert message == _RANGE_MESSAGE  (_RANGE_MESSAGE = 'maxResults needs to be between 1 and 100')
  AssertionError: maxResults=0: message 'maxResults must be a number between 1 and 100.'

Cause 6 — [mismatch] update-cluster-config-unknown-authentication-mode-rejected, line 196:
  assert params.get("AuthenticationMode") == json.dumps("API")
  AssertionError: the update records params {'AuthenticationMode': 'API'}, expected AuthenticationMode '"API"'

Cause 7 — [mismatch] view-access-policy-forbids-a-secret-read-that-admin-view-permits:
  AssertionError: creating the secret answered 405: {'kind': 'Status', 'apiVersion': 'v1', 'status': 'Failure', 'message': 'the server does not allow POST on /api/v1/namespaces/default/secrets', 'reason': 'MethodNotAllowed', 'details': None, 'code': 405}
  Expected: 201 Created for an authorized principal (403 Forbidden when RBAC denies), never 405.

## Steps to Reproduce
Boot the emulator and point boto3 eks, iam and ec2 clients plus a Kubernetes client (SigV4-presigned token against the cluster endpoint) at it. Fixture where needed: VPC + two subnets in two AZs, an EKS cluster role, an ACTIVE cluster with accessConfig.authenticationMode 'API'.
1. Cause 1: eks.create_access_entry(clusterName=..., principalArn=<a role>, type='EC2_LINUX'); then eks.associate_access_policy(..., policyArn='arn:aws:eks::aws:cluster-access-policy/AmazonEKSViewPolicy', accessScope={'type': 'cluster'}) and eks.update_access_entry(..., kubernetesGroups=['x']). Both must be refused with code InvalidParameterException and the message 'This operation can only be performed on Access Entries with a type of "STANDARD".'; observed InvalidRequestException / a per-operation sentence.
2. Cause 2: create namespaces '<p>-dev' and '<other>'; create a STANDARD access entry for a role and associate AmazonEKSViewPolicy with accessScope {'type': 'namespace', 'namespaces': ['<p>*']}; from that principal GET /api/v1/namespaces/<p>-dev/configmaps/marker -> expect 200, and the same in '<other>' -> expect 403. Observed 403 in BOTH.
3. Cause 3: read eks.describe_cluster(name=...)['cluster']['identity']['oidc']['issuer'] -> expect 'https://oidc.<urlsplit(eks endpoint).hostname>/id/<32 upper-case hex>' with no port/userinfo/query/fragment; observed the bare endpoint authority including its port. Then iam.create_open_id_connect_provider(Url=<issuer>) and check the ARN is arn:<partition>:iam::<account>:oidc-provider/<host><path>.
4. Cause 4: eks.describe_cluster_versions(maxResults=0) with botocore parameter_validation disabled -> expect 200 and the same set maxResults=100 returns, with no nextToken; observed InvalidParameterException. Then maxResults=101 -> expect InvalidParameterException 'MaxResults must be between 0 to 100'.
5. Cause 5: eks.list_nodegroups(clusterName=..., maxResults=0) (and 101) with parameter validation disabled -> expect InvalidParameterException 'maxResults needs to be between 1 and 100'; observed 'maxResults must be a number between 1 and 100.'.
6. Cause 6: eks.update_cluster_config(name=..., accessConfig={'authenticationMode': 'API'}), then read the returned update (or eks.describe_update) and inspect update['params'] -> the AuthenticationMode param's value must be the JSON document '"API"'; observed the bare 'API'. (The enum refusal for an unknown authenticationMode already matches.)
7. Cause 7: against the cluster endpoint POST /api/v1/namespaces/default/secrets with a core/v1 Secret body -> expect 201 (or 403 if RBAC denies); observed 405 MethodNotAllowed. Then compare a Secret GET under AmazonEKSAdminViewPolicy (permitted) and AmazonEKSViewPolicy (forbidden).
Replay the eight checks in trace_ids to confirm.
