Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dsql__kms.update-cluster-unknown-kms-key-rejected-key-switch-keeps-rows
Issue-Key: dsql__kms.update-cluster-unknown-kms-key-rejected-key-switch-keeps-rows|run#20|AssertionError|assert isinstance(endpoint, str) and endpoint.split(".")[0] == cluster_id, (
Issue-Finder-Service: com.amazonaws.dsql#DSQL
Issue-Trace-Services: com.amazonaws.dsql#DSQL com.amazonaws.kms#TrentService
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# dsql__kms: the cluster endpoint GetCluster/CreateCluster publish is the emulator's bare listener address, with no leading cluster-identifier label, so the endpoint does not name the cluster it belongs to

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCluster

## Description
Cause 1 of 1: every report of a DSQL cluster publishes `endpoint` as the bare address this emulator listens on (the replay shows the literal "127.0.0.1"), identical for every cluster in the process. Aurora DSQL's cluster endpoint is a DNS name whose FIRST label is the cluster's own identifier, so the published value no longer identifies the cluster it is reported for, and a client cannot derive or verify per-cluster connection details from it.

AWS: Smithy (services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json; smithy_query query="operation" operation="CreateCluster,GetCluster"): CreateCluster POST /cluster -> 200 and GetCluster GET /cluster/{identifier} -> 200 both carry output member `endpoint`, target Endpoint, pattern ^[a-zA-Z0-9.-]+$, not required; `identifier` is pattern ^[a-z0-9]{26}$. The model constrains only the character set, so the requirement is structural, from recorded behavior: the endpoint is a per-cluster DNS name of the form <cluster-identifier>.<service-and-region suffix> — its leading dot-separated label IS the 26-character cluster identifier, and that is what the IAM DbConnect/DbConnectAdmin auth tokens are presigned against (GenerateDbConnectAdminAuthToken takes that Hostname). No error is involved: this is a member value in a 200 success body. The suffix after the leading label is the deployment's own domain and is NOT a requirement here (a prior fix correctly stopped publishing AWS's production `.dsql.<region>.on.aws` zone); the leading cluster-identifier label is.
Emulator: GetCluster (and CreateCluster, which shares the same derivation) reports `endpoint` = the emulator's served listener address with no per-cluster label at all — "127.0.0.1" in the replay (the host itself is environment-specific; the invariant defect is that the value is the bare bind address and carries no cluster-identifier leading label, and is therefore the same string for every cluster). The handler derives it from the request context alone: `crate::state::cluster_endpoint(ctx)`, documented as "the address this emulator answers on … derived on every report rather than stored", with no reference to the cluster's identifier — unlike the sibling `cluster_vpc_endpoint`, which is "composed from the cluster's own identifier, endpoint-service suffix and Region".
Why: a client that reads `endpoint` from CreateCluster/GetCluster gets a value that does not name the cluster it asked about. Two clusters in the same account report the same endpoint, so a client holding several clusters cannot tell their endpoints apart, cannot route a connection to the right cluster, and cannot presign an auth token for a specific cluster's hostname (the token is bound to the Hostname passed in, which on AWS encodes the cluster identity). Any tooling that parses the identifier out of the endpoint, or that asserts the endpoint belongs to the cluster it was read from, breaks; the whole cross-service encryption flow (create under one KMS key, write rows, switch keys, read rows back) cannot even start.
Fix: the endpoint derivation in the DSQL service's state — the single helper every cluster read path and CreateCluster use — must compose the published name from the cluster's identifier and the address this emulator is reached at (the same way the per-cluster VPC-connection name is composed), so the leading label is the cluster identifier while the host still resolves to this deployment; every read path reporting a stored cluster must report that same value, and the data plane must accept a connection for that cluster at it.
Traces: dsql__kms.update-cluster-unknown-kms-key-rejected-key-switch-keeps-rows. File citations: services/service-com-amazonaws-dsql-dsql/src/ops/create_cluster.rs line 555 (`let endpoint_host = crate::state::cluster_endpoint(ctx);`) and lines 1016-1018 / 1061-1065 (the create and read outputs documented as reporting "the address this emulator answers on"); services/service-com-amazonaws-dsql-dsql/src/state.rs lines 392-397 (the Cluster record deliberately holds no endpoint) and lines 2161-2174 (the contrast with the per-cluster `cluster_vpc_endpoint`/`vpc_endpoint_service_name`); services/service-com-amazonaws-dsql-dsql/src/ops/get_cluster.rs (same value echoed on read).

Related: 20261205T164511Z-dsql-getvpcendpointservicename-reports-clustervpcendpoint-as-the-bare-listener.md is the SAME defect already resolved for the `clusterVpcEndpoint` member of GetVpcEndpointServiceName (bare listener address instead of a DNS name whose leading label is the cluster identifier); the cluster `endpoint` member still has it. 20261109T235613Z-dsql-publishes-a-cluster-endpoint-on-a-host.md (open) and 20261109T163226Z-dsql-createcluster-publishes-a-cluster-endpoint-on-a.md (fixed) concern the opposite direction — publishing AWS's production hostname that the emulator does not serve — and neither covers the missing cluster-identifier label; the open endpoint/data-plane issues (20261023T121409Z, 20261127T131522Z, 20261227T204010Z, 20261228T081424Z) concern no PostgreSQL listener answering behind the endpoint. This check is marked neither ALREADY FILED nor OWNED in the replay report.

## Evidence
Check dsql__kms.update-cluster-unknown-kms-key-rejected-key-switch-keeps-rows (verdict mismatch), under service heading `### dsql__kms`:

  File "check_dsql__kms_update_cluster_unknown_kms_key_rejected_key_switch_keeps_rows.py", line 262, in run
    assert isinstance(endpoint, str) and endpoint.split(".")[0] == cluster_id, (
  AssertionError: GetCluster endpoint does not lead with the cluster id '01mb1mhhmkb5mhqpta3s9e72p6': '127.0.0.1'

The assertion is reached only after CreateCluster(kmsEncryptionKey=<CMK>) returned a well-formed 26-character identifier and a correct ARN, and GetCluster reported status ACTIVE with encryptionDetails {encryptionType: CUSTOMER_MANAGED_KMS_KEY, kmsKeyArn: <the key it was created with>, encryptionStatus: ENABLED} — those all pass.

Expected (AWS): GetCluster 200 with `endpoint` a DNS name whose first dot-separated label is the cluster's own identifier, i.e. endpoint.split(".")[0] == <identifier>, resolvable on the responding deployment.
Actual (emulator): GetCluster 200 with `endpoint` = the emulator's bare bind address ("127.0.0.1" here — a per-environment value), containing no cluster-identifier label and identical for every cluster the process serves.
No HTTP status or error code is involved; the divergence is the value of a member in a 200 body. Because the check stops here, the remaining expectations it carries — the unknown-key refusal ("ValidationException", "AWS KMS key <arn> not found. Verify the key ID or ARN and ensure the key exists in your AWS account and Region."), the ungranted-key refusal ("AccessDeniedException", "Aurora DSQL doesn't have permission to use the KMS key in this Region. Add the DSQL service principal to the key policy of your customer managed key and try again.") and the rows surviving a key switch — were never evaluated.

## Steps to Reproduce
1. Point an AWS DSQL client at the emulator.
2. Create a symmetric KMS CMK whose policy lets dsql.amazonaws.com use it.
3. Call CreateCluster(deletionProtectionEnabled=false, kmsEncryptionKey=<that key ARN>) and note the 26-character `identifier` it returns.
4. Poll GetCluster(identifier=<identifier>) until status ACTIVE and read `endpoint`.
5. Compare endpoint.split(".")[0] with <identifier>: they differ — the endpoint is the emulator's bare listener address and carries no cluster-identifier label.
6. Create a second cluster and read its endpoint too: it is the identical string, so the two clusters' endpoints are indistinguishable.
7. Re-replay dsql__kms.update-cluster-unknown-kms-key-rejected-key-switch-keeps-rows.
