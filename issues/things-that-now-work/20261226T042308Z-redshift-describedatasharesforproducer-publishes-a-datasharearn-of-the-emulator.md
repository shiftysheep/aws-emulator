Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cluster-audit-logging-and-catalog-registration
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cluster-audit-logging-and-catalog-registration
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|DescribeDataSharesForProducer|2xx->2xx|$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: cee5b450e9809ca636f1999ed5c3120d2ca4ef7c

# redshift DescribeDataSharesForProducer publishes a DataShareArn of the emulator's own shape for the datashare a namespace registration creates

> _Resolution: the ARN's COMPOSITION is fixed — the producer-namespace segment is now the UUID the owning control plane publishes (a real RFC 4122 value rather than digest hex regrouped to look like one), which also fixes `Cluster$ClusterNamespaceArn`, the reserved node offering ids, the Identity Center application and zero-ETL integration ARNs and the response correlation ids. What is NOT settled is the share's own NAME segment: `RegisterNamespace` carries no name, the model fixes no format for `DataShareArn`, and the recorded value is masked in the corpus, so the fixture step's shape assertion on that field is still unmet and that component is declined rather than fixed. See `tests/all/published_uuid_identifiers.rs` in the Redshift crate for the rule that is now pinned._

> _Note: this issue was identified against the code base at commit `cee5b450e9809ca636f1999ed5c3120d2ca4ef7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDataSharesForProducer

## Description
One net-new root cause on the Redshift provisioned control plane's datashare read path. The step answers HTTP 200, so a client sees a well-formed, authoritative-looking response carrying a datashare ARN whose composition is the emulator's invention rather than the one Amazon Redshift publishes.

=== Cause 1 of 1: the DataShareArn reported for a registration-created datashare does not have the shape AWS publishes ===

AWS: Smithy (com.amazonaws.redshift): DescribeDataSharesForProducer -> DescribeDataSharesForProducerResult{DataShares: list<DataShare>, Marker}, erroring InvalidNamespaceFault (client, httpError 400); DataShare{DataShareArn "The Amazon Resource Name (ARN) of the datashare that the consumer is to use", ProducerArn "The Amazon Resource Name (ARN) of the producer namespace", DataShareAssociations, DataShareType "The type of the datashare created by RegisterNamespace"}. The model fixes no format for DataShareArn, so the ARN's COMPOSITION is recorded behavior only: a Redshift datashare ARN is arn:aws:redshift:<region>:<account>:datashare:<producer-namespace-identifier>/<datashare-name>, in which the fixed text is the arn/partition/service/datashare scaffolding and the variable parts are the Region and account of the producer namespace, that namespace's own identifier as the control plane that owns it publishes it (a UUID), and the datashare's own name. This fixture step asserts the field by SHAPE rather than by literal value (the recorded expectation is the placeholder '<shaped-not-asserted>'), i.e. the per-environment parts are deliberately waived and what is required is that the value have the shape the recorded AWS value has. The recording for the catalog-registration flow carries exactly one producer datashare at this step (path $.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn) and HTTP 200; the emulator also answers 200 with exactly one datashare, and its ARN does not conform.

Emulator: DescribeDataSharesForProducer reports DataShareArn = 'arn:aws:redshift:us-west-2:000000000000:datashare:ef56a7d9-2066-2da4-ca3e-cfc39d9a670d/datacatalog' where the recording's value is shape-asserted and does not match. Two components of that string are the emulator's own, by its own source:
  (a) The NAME segment is a hard-coded literal: services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state/namespace_data_shares.rs defines REGISTRATION_DATA_SHARE_NAME = "datacatalog", and its own doc comment states "Amazon Redshift publishes no naming rule for the one a registration mints, so the name is the emulator's own and says what the share is". data_share_arn()/namespace_data_share_arn() paste that literal behind the namespace token, so every registration-created datashare in every account and Region ends '/datacatalog'.
  (b) The NAMESPACE segment is not an identifier any namespace API minted: src/state/derived.rs::namespace_arn (and its sibling content_uuid) takes the first 32 lowercase hex characters of SHA-256("namespace/<cluster-identifier>/<region>") and re-groups them 8-4-4-4-12. The result is UUID-SHAPED but is not a UUID: it carries no version nibble (the third group here is '2da4', so the version nibble is '2') and no RFC 4122 variant nibble (the fourth group is 'ca3e', variant nibble 'c'), whereas a Redshift namespace identifier is a UUID whose third group begins '4' and whose fourth begins 8/9/a/b. The same derivation feeds Cluster$ClusterNamespaceArn, so the datashare ARN inherits it.
Hypothesis: the shape assertion fails because of one or both of those two components — the ARN's name segment being a literal AWS does not mint for this share, and/or the namespace segment not being a UUID. The replay masks the recorded value, so which of the two the comparator rejected is not visible from the output; both are the emulator's own invention and both are in the one derivation named under Fix.

Why: DataShareArn is the HANDLE for every datashare write — AuthorizeDataShare, DeauthorizeDataShare, AssociateDataShareConsumer, DisassociateDataShareConsumer and RejectDataShare all take a DataShareArn, and DescribeDataShares* is how a client discovers it. A client that persists the ARN, that parses the producer namespace out of it to correlate the share with the namespace DescribeClusters publishes, that matches it against a policy or an ARN pattern (the namespace segment of a real ARN is a UUID), or that asserts the name of the share a catalog registration created, gets a value that is well-formed-looking but is not the ARN AWS would have produced for the same registration, so datashare automation written against the emulator does not transfer to AWS.

Fix: the datashare ARN derivation in services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state/namespace_data_shares.rs — data_share_arn / namespace_data_share_arn and the REGISTRATION_DATA_SHARE_NAME literal they embed — together with the namespace identifier it splices in, minted by namespace_arn / content_uuid in src/state/derived.rs (which must produce a namespace identifier of AWS's form, not a SHA-256 digest re-grouped to look like one). The DescribeDataSharesForProducer handler itself is a correct read/filter of the stored record and needs no change, nor does the association/authorization bookkeeping in settle_namespace_data_shares.

Related, NOT covering: open issues 20261225T100639Z-redshift-redshift-data-the-authorizedatashare-datasharing-check-never.md and 20261225T100703Z-redshift-redshift-data-the-datashare-authorization-flow-never.md describe the datashare AUTHORIZATION flow not completing; neither concerns the ARN a registration-created datashare is published under and neither carries this WIRE fixture step, so neither gates a re-replay of it.

Traces: redshift-cluster-audit-logging-and-catalog-registration#task#12 (DescribeDataSharesForProducer).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 94 fixtures, 622 steps, 616 passed, 6 mismatched, score 99.0%).

Fixture redshift-cluster-audit-logging-and-catalog-registration, step task#12 (DescribeDataSharesForProducer), expected HTTP 200 / actual HTTP 200 — the status matches and the payload does not:
  $.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:redshift:us-west-2:000000000000:datashare:ef56a7d9-2066-2da4-ca3e-cfc39d9a670d/datacatalog')
  Cluster: 1 affected step, redshift-cluster-audit-logging-and-catalog-registration#task#12. stub_path empty, owned_by empty — no open issue carries this replay key.
  divergence_key: service=redshift|DescribeDataSharesForProducer|status=200->200|keys=$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn

Requirement: the ARN's SHAPE — arn:<partition>:redshift:<region>:<account>:datashare:<producer-namespace-identifier>/<datashare-name>, with a producer-namespace identifier of the form the owning control plane publishes (a UUID) and the datashare's own name. 'us-west-2', '000000000000', the digest 'ef56a7d9-2066-2da4-ca3e-cfc39d9a670d' and the string 'datacatalog' are this run's/this emulator's values, not requirements in themselves; the requirement is that each of those positions be filled the way AWS fills it for the same registration. The step's HTTP status (200) and the absence of an error are correct.

Source evidence for the emulator side (file/line citations only):
  services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state/namespace_data_shares.rs:147 — const REGISTRATION_DATA_SHARE_NAME: &str = "datacatalog", with the comment at :139-146 conceding the name is the emulator's own.
  same file :163-169 — data_share_arn() = emulator_arn("redshift", arn_region(producer_arn), "datashare:<namespace_token>/<name>").
  services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state/derived.rs:25-45 and :58-69 — short_digest/content_uuid/namespace_arn, which render SHA-256 hex in 8-4-4-4-12 form as the namespace identifier.

## Steps to Reproduce
1. CreateCluster a provisioned cluster and poll DescribeClusters until ClusterStatus == 'available' (as fixture redshift-cluster-audit-logging-and-catalog-registration does, including its audit-logging steps).
2. Call RegisterNamespace with the ProvisionedIdentifier naming that cluster and a ConsumerIdentifiers entry naming a consumer account, so the service creates the INTERNAL producer datashare for the Glue Data Catalog registration.
3. Call DescribeDataSharesForProducer with the cluster's ClusterNamespaceArn as ProducerArn.
4. Read DataShares[0].DataShareArn: the resource field is 'datashare:<sha256-derived token>/datacatalog' — the name segment is the emulator's hard-coded literal and the namespace segment is a SHA-256 digest re-grouped as 8-4-4-4-12 (no UUID version or variant nibble), so the ARN does not have the shape AWS publishes for the same registration.
5. Cross-check against DescribeClusters' Clusters[0].ClusterNamespaceArn: its namespace segment is the same non-UUID digest, which is where the datashare ARN takes it from.
6. Re-replay redshift-cluster-audit-logging-and-catalog-registration#task#12 to confirm the fix.
