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
Issue-Commit: 7e25f02993f2f364ccd59bb04fde3491e31dfbdc

# redshift DescribeDataSharesForProducer publishes a DataShareArn whose datashare name the emulator invents

> _Note: this issue was identified against the code base at commit `7e25f02993f2f364ccd59bb04fde3491e31dfbdc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDataSharesForProducer

## Description
One net-new root cause on the Redshift provisioned control plane, in the same family as the already-open read-path issue but on a different member and a different fixture step: the datashare that RegisterNamespace creates is reported under an ARN whose datashare-name segment is a constant the emulator chose for itself, so the ARN a 200 response publishes is not the ARN Amazon Redshift publishes for that datashare.

=== Cause 1 of 1: the registration datashare's DataShareArn carries an emulator-invented name segment ===

AWS: Smithy (com.amazonaws.redshift): DescribeDataSharesForProducer -> DescribeDataSharesForProducerResult{DataShares: list<DataShare>, Marker}; DataShare$DataShareArn is "The Amazon Resource Name (ARN) of the datashare that the consumer is to use", and DataShare$DataShareType is documented as "The type of the datashare created by RegisterNamespace" - i.e. registering a namespace with the Glue Data Catalog is what creates the datashare this read reports. The model fixes no ARN syntax, so for the ARN's CONTENT this is recorded behavior only: the recording asserts $.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn by SHAPE (the replay reports the recorded value as '<shaped-not-asserted>'), so the per-run parts of the ARN - the producer namespace GUID, the account id, the Region - are normalized away and what remains asserted is the ARN's FIXED text: the partition/service/resource-type fields and the datashare NAME segment behind the namespace, in the documented form arn:<partition>:redshift:<region>:<account>:datashare:<producer-namespace-guid>/<datashare-name>. The emulator's value fails that shape assertion, and the only field of it that is not derived from the producer namespace is the name segment.

Emulator: DescribeDataSharesForProducer answers HTTP 200 (as AWS does) and reports DataShareArn = arn:aws:redshift:<region>:<account>:datashare:<producer-namespace-guid>/datacatalog. The trailing name is the literal constant crate::state::REGISTRATION_DATA_SHARE_NAME = "datacatalog", whose own doc comment in the Redshift crate states the position plainly: "Amazon Redshift publishes no naming rule for the one a registration mints ... so the name is the emulator's own and says what the share is". Every datashare read and write of the service then resolves that invented ARN, so the emulator is self-consistent and diverges from AWS only at the wire.

Why: DataShareArn is the handle a client carries OUT of this read and back IN to AuthorizeDataShare, DeauthorizeDataShare, AssociateDataShareConsumer, DisassociateDataShareConsumer, RejectDataShare and DescribeDataShares(DataShareArn=...). A client that pins, logs, policy-matches (an IAM resource ARN for a datashare), or asserts on the ARN of the datashare its RegisterNamespace created gets a name Amazon Redshift never mints, so automation and IAM policies written against the emulator do not match the real resource; conversely an ARN taken from AWS is refused by the emulator with InvalidDataShareFault because the name segment differs.

Fix: the registration-datashare naming in the Redshift crate's state - crate::state::REGISTRATION_DATA_SHARE_NAME and namespace_data_share_arn()/data_share_arn() in src/state/namespace_data_shares.rs, which src/ops/register_namespace.rs mints the record through via open_namespace_data_share(). The name segment must be the one Amazon Redshift gives the datashare RegisterNamespace creates rather than a constant of the emulator's choosing, and the same rule has to stay the one the five datashare writes resolve an ARN by, so a share this service reports is a share its writes accept. The DescribeDataSharesForProducer handler itself (namespace resolution, status filter, paging) is a correct read of the record and needs no change.

Traces: redshift-cluster-audit-logging-and-catalog-registration#task#12.

Related, NOT covering: open issue 20261205T144504Z-redshift-read-paths-publish-emulator-synthesized-values-cluster.md files three other redshift reads that publish emulator-synthesized values (Cluster.Endpoint.Port, the event catalog, the reserved-node offering catalog). It carries neither this fixture step nor this member, so it does not gate a re-replay of this one.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 94 fixtures, 622 steps, 617 passed, 5 mismatched, score 99.2%).

Fixture redshift-cluster-audit-logging-and-catalog-registration, step task#12 (DescribeDataSharesForProducer), expected HTTP 200 / actual HTTP 200 - the status matches, the payload does not:
  $.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:redshift:us-west-2:000000000000:datashare:9d96925c-6987-4719-9e90-fb8a5786d3ec/datacatalog')
  Cluster: 1 affected step (redshift-cluster-audit-logging-and-catalog-registration#task#12).

Requirement vs per-run values in that string: 'arn', the partition, the service field 'redshift' and the resource type 'datashare' are fixed text; the Region (us-west-2 here), the account id (000000000000 here) and the producer namespace GUID (9d96925c-6987-4719-9e90-fb8a5786d3ec here) are values taken from the producer namespace's own ARN and are per-run, which is exactly why the recording asserts this member by shape rather than by value. The segment that is neither fixed-by-AWS nor request-derived is the trailing datashare NAME, 'datacatalog', which the emulator hard-codes (crate::state::REGISTRATION_DATA_SHARE_NAME) and which is what makes the value fail the shape assertion. No recorded literal from this run is itself a requirement.

Source read for the Fix: services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state/namespace_data_shares.rs lines 175-238 (REGISTRATION_DATA_SHARE_NAME, data_share_arn, namespace_data_share_arn) and lines 280-333 (open_namespace_data_share); services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/ops/register_namespace.rs lines 239-247; services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/ops/describe_data_shares_for_producer.rs lines 217-258.

## Steps to Reproduce
1. CreateCluster a provisioned cluster and poll DescribeClusters until ClusterStatus == 'available' (the fixture's earlier steps), noting the cluster's ClusterNamespaceArn.
2. Call RegisterNamespace with NamespaceIdentifier = that cluster and ConsumerIdentifiers = [<account id>]; it answers Status 'Registering'.
3. Call DescribeDataSharesForProducer(ProducerArn=<the cluster's ClusterNamespaceArn>).
4. Read DataShares[0].DataShareArn: its resource field is 'datashare:<namespace-guid>/datacatalog' - the trailing name is the emulator's own constant, not the name Amazon Redshift gives the datashare RegisterNamespace creates, so the value fails the recording's shape assertion for this member.
5. The same invented ARN is reported by DescribeDataShares and DescribeDataSharesForConsumer and is the only ARN the five datashare writes accept, so passing the ARN AWS would publish to AuthorizeDataShare is refused.
6. Re-replay redshift-cluster-audit-logging-and-catalog-registration#task#12 to confirm.
