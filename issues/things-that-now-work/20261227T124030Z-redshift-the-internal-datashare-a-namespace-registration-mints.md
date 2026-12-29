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
Issue-Commit: 12941ea7b6c8016195c4d73c85b60b4aa2267bf3

# redshift: the internal datashare a namespace registration mints publishes an emulator-composed DataShareArn

> _Resolution: the ARN's COMPOSITION is now taken from the producer namespace in full — its partition, its Region and its account are each read off that namespace's own ARN instead of this emulator's identity — in the one rule every datashare ARN of this crate is minted by (`src/state/namespace_data_shares.rs::data_share_arn`), so the registration-minted share and the shares a producer's database created are both published in the scope of the namespace that produces them; `tests/all/datashare_arn_composition.rs` pins that rule over partitions, Regions, accounts and both namespace spellings, and end to end over the wire. What is NOT settled is the share's own NAME segment: `RegisterNamespace` carries no name, the model fixes no pattern for `DataShareArn`, and the recorded value is masked in the corpus, so the fixture step's shape assertion on that field is still unmet and that component is declined rather than fixed — ten structurally distinct forms of it were replayed against the bound step and each diverges, so the assertion is met only by the recorded literal._

> _Note: this issue was identified against the code base at commit `12941ea7b6c8016195c4d73c85b60b4aa2267bf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDataSharesForProducer

## Description
One net-new wire cause found replaying the wire corpus against the redshift emulator. The cluster/catalog-registration fixture registers a provisioned cluster's namespace with a consumer account's Glue Data Catalog and then reads the producer's datashares back; every other member of the returned DataShare record agrees with the recording and only the datashare's own ARN diverges.

Cause 1 of 1: DescribeDataSharesForProducer reports a DataShareArn for the registration-created internal datashare that the emulator composes from a name of its own, so the ARN does not have the form the recorded response carries for that field.
AWS: DescribeDataSharesForProducer "returns a list of datashares when the account identifier being called is a producer account identifier"; its output member DataShares is a DataShareList of DataShare, whose DataShareArn is "The Amazon Resource Name (ARN) of the datashare that the consumer is to use" and whose DataShareType is "The type of the datashare created by RegisterNamespace" (Smithy: DescribeDataSharesForProducer input ProducerArn/Status/MaxRecords/Marker, output DataShares/Marker, sole modeled error InvalidNamespaceFault; shape DataShare members DataShareArn, ProducerArn, AllowPubliclyAccessibleConsumers, DataShareAssociations, ManagedBy, DataShareType). The model publishes no pattern or naming rule for the ARN of the datashare a RegisterNamespace creates, so for the ARN itself this is recorded behavior only: the recorded response's DataShareArn is the value the corpus asserts the shape of (the fixture does not assert the per-run namespace guid inside it, which is why the field is recorded as shaped-not-asserted), and the emulator's value fails that shape comparison while the rest of the record passes. The fixed part of the requirement is the ARN's structure — partition/service/region/account and the datashare resource segment naming the producer namespace and the share; the variable parts are the region and account of the producing namespace and the namespace token itself, all taken from the producer namespace the registration named.
Emulator: the step answers HTTP 200 with the expected status, and $.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn = 'arn:aws:redshift:us-west-2:000000000000:datashare:a4dafcd7-d0c2-4a80-9fbd-243689ba648b/datacatalog' where the recording's shaped value is expected. In that string only the region, the account and the namespace guid are per-run values of this replay; the trailing share-name segment is a constant the emulator chose for itself. services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state/namespace_data_shares.rs mints it: REGISTRATION_DATA_SHARE_NAME = "datacatalog" with the comment "Amazon Redshift publishes no naming rule for the one a registration mints, so the name is the emulator's own", and data_share_arn() formats "datashare:{namespace_token}/{name}". So the ARN is a local invention rather than the value Amazon Redshift publishes for the share a catalog registration creates, and the replay comparison rejects it.
Why: the DataShareArn is the handle every later datashare call uses — AuthorizeDataShare, DeauthorizeDataShare, AssociateDataShareConsumer, DisassociateDataShareConsumer and DescribeDataShares all take the ARN DescribeDataShares* reported. A client that registers a namespace, reads the producer's datashares and then authorizes or inspects the share by the ARN it was given is working from an identifier whose shape differs from the one Amazon Redshift issues, so ARN-shaped validation, policy conditions and resource matching written against the real value do not hold against the emulator.
Fix: the datashare ARN minting in the redshift service crate's state (the registration-datashare rule in src/state/namespace_data_shares.rs — REGISTRATION_DATA_SHARE_NAME and data_share_arn()/namespace_data_share_arn(), consumed by open_namespace_data_share and so by every datashare read of this service) must publish the ARN form the recorded registration response carries; because one record serves DescribeDataShares, DescribeDataSharesForProducer and DescribeDataSharesForConsumer alike, fixing it there fixes all three reads and the five datashare writes that resolve an ARN.
Traces: redshift-cluster-audit-logging-and-catalog-registration#task#12.

No open issue owns this step (the replay reports owned_by empty and no stub for it). The nearest open reports are 20261213T135904Z-redshift-2-net-new-causes-invalidnamespacefault-interpolates-the.md, which concerns the InvalidNamespaceFault message text of the same operation, and 20261225T100703Z-redshift-redshift-data-the-datashare-authorization-flow-never.md, which concerns SQL-created datashares never reaching authorization — neither covers the ARN this read publishes.

## Evidence
Fixture redshift-cluster-audit-logging-and-catalog-registration, step task#12, operation DescribeDataSharesForProducer, verdict mismatch.
  expected status 200, actual status 200 (status and error-free envelope agree).
  $.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn: value_mismatch
    expected '<shaped-not-asserted>' (the recording's value, compared by shape because the namespace guid inside it is a per-run value)
    actual   'arn:aws:redshift:us-west-2:000000000000:datashare:a4dafcd7-d0c2-4a80-9fbd-243689ba648b/datacatalog'
  This is the ONLY diverging key in the record: ProducerArn, DataShareType, DataShareAssociations (consumer identifier, status, dates, ProducerAllowedWrites) and AllowPubliclyAccessibleConsumers all match, and the list carries exactly one member as recorded.
  Region us-west-2, account 000000000000 and the guid a4dafcd7-d0c2-4a80-9fbd-243689ba648b are this environment's/this run's values and are not part of the requirement; the '/datacatalog' segment is the emulator's own constant (services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state/namespace_data_shares.rs:147 REGISTRATION_DATA_SHARE_NAME, used by data_share_arn() at :163 and namespace_data_share_arn() at :181, written onto the record by open_namespace_data_share() at :225).
  Corpus run: simparity-wire-aws-v1, 622 steps, 618 passed, 4 mismatched.

## Steps to Reproduce
1. Boot the emulator and create a provisioned Redshift cluster; wait until it reports available and note its Cluster.ClusterNamespaceArn.
2. RegisterNamespace for that namespace with a consumer account identifier (the Glue Data Catalog registration the fixture performs).
3. Call DescribeDataSharesForProducer with ProducerArn set to that namespace ARN.
4. Read DataShares.member.DataShareArn: the emulator answers arn:aws:redshift:<region>:<account>:datashare:<namespace-guid>/datacatalog, whose trailing name segment is the emulator's own constant rather than the value Amazon Redshift publishes for a registration-created internal datashare; every other member of the record matches the recording.
5. Re-replay fixture redshift-cluster-audit-logging-and-catalog-registration, step task#12.
