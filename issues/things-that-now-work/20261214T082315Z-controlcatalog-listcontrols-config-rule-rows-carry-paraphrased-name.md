Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-controls-aws-config-configrule
Issue-Step: task#157
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-controls-aws-config-configrule
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/b5uo2i5cg3b32u00h3fx6fbrt"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/b5uo2i5cg3b32u00h3fx6fbrt"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/b5uo2i5cg3b32u00h3fx6fbrt"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/do2podvuuqioqdro24fny7tbf"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/do2podvuuqioqdro24fny7tbf"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/do2podvuuqioqdro24fny7tbf"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/96ojkxif5ixxv48cgnmbd6486"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/96ojkxif5ixxv48cgnmbd6486"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/96ojkxif5ixxv48cgnmbd6486"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/edlyctp7fji2loww5ndk0ym5w"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/edlyctp7fji2loww5ndk0ym5w"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/jy5yd51dcuq7lndh6tzq1odh"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/jy5yd51dcuq7lndh6tzq1odh"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/jy5yd51dcuq7lndh6tzq1odh"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/eii6ethb01dgch5ruy0ycag5g"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/6zhndmw4dunmhrc0kgb7hbs4q"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/6zhndmw4dunmhrc0kgb7hbs4q"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/6zhndmw4dunmhrc0kgb7hbs4q"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/i4cdcl01auws2k0z9x9nt0ka"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/i4cdcl01auws2k0z9x9nt0ka"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/i4cdcl01auws2k0z9x9nt0ka"].Name
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 14520690c50009f59fcd56dc8511d350811eb9ca

# controlcatalog ListControls Config-rule rows carry paraphrased Name/Description and shifted CreateTime

> _Note: this issue was identified against the code base at commit `14520690c50009f59fcd56dc8511d350811eb9ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListControls

## Description
This issue bundles 8 causes with ONE shared fault: for AWS Config managed-rule controls that the emulator DOES return under the correct catalog-assigned ARN, the per-control metadata on the returned `ControlSummary` is not the published metadata. Three members diverge independently of one another: `CreateTime` is an unrelated release timestamp (off by months to years, in both directions), `Description` is a paraphrase of the published description, and `Name` is a paraphrase of the published display name. Every cause is a 200 -> 200 mismatch on `$.Controls[Arn=...]`, so the HTTP status, the ListControlsResponse envelope, the page shape and the ARN are all correct and only the record contents diverge. All eight are on the single fixture `controlcatalog-catalog-list-controls-aws-config-configrule`, which points at one shared seed table for the Config managed-rule slice of the catalog.

AWS: Smithy (services/service-com-amazonaws-controlcatalog-controlcatalog) `ListControls` -> POST /list-controls, output `Controls` required list of `ControlSummary`. `ControlSummary.Name` required, "The display name of the control"; `ControlSummary.Description` required, "A description of the control, as it may appear in the console. Describes the functionality of the control."; `ControlSummary.CreateTime` Timestamp, "A timestamp that notes the time when the control was released (start of its life) as a governance capability in Amazon Web Services."; `ControlSummary.Arn` required with pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$. For a given control ARN these are stable catalog-published facts: there is NO request-derived or state-derived variable part in a control's display name, description or release timestamp, so the whole string/value is fixed text and ANY wording, punctuation, casing or value difference is a defect. The exact published strings and timestamps are recorded behavior only (the model does not enumerate catalog content), so the recorded 200 response is the requirement.
Emulator: HTTP 200 with the correct ARN, but a CreateTime that is a different date entirely, and Name/Description text that has been reworded (abbreviation expansions added or dropped, "Checks if" <-> "Checks whether"/"Check that", COMPLIANT/NON_COMPLIANT clauses rewritten or inverted, scope narrowed to "account-level").
Why: a client that keys a compliance inventory on a control's release date computes the wrong control age and the wrong "new since" set; a client that diffs the published Name/Description against its own copy of the catalog sees a spurious change on every poll and can re-publish wrong control text to auditors; in Cause 1 the emulator actually INVERTS the published compliance predicate (published: COMPLIANT if the KmsKeyId is defined; emulator: NON_COMPLIANT if the KmsKeyId is not defined), so a client reading the description to decide what the control asserts is actively misinformed.
Fix: the ListControls seed/state table for the AWS Config managed-rule control set — the Name, Description and CreateTime columns of the affected rows. Not the serializer and not the handler: the surrounding record, the ARN and the paginated envelope serialize correctly, only the stored values are wrong.
Traces: the 8 fixture steps named per cause below, all on fixture controlcatalog-catalog-list-controls-aws-config-configrule.

Cause 1 of 8: control `arn:aws:controlcatalog:::control/b5uo2i5cg3b32u00h3fx6fbrt` (CloudTrail server-side encryption with KMS).
  AWS: recorded response gives CreateTime 1535500800.0, Name 'Checks if AWS CloudTrail is configured to use the server side encryption (SSE) AWS Key Management Service (AWS KMS) encryption' and Description 'Checks if AWS CloudTrail is configured to use the server side encryption (SSE) AWS Key Management Service (AWS KMS) encryption. The rule is COMPLIANT if the KmsKeyId is defined.'
  Emulator: CreateTime 1592870400; Name 'Checks if AWS CloudTrail is configured to use the server side encryption (SSE) AWS Key Management Service key encryption'; Description '... AWS Key Management Service key encryption. The rule is NON_COMPLIANT if the KmsKeyId is not defined.' The '(AWS KMS)' expansion is replaced by the word 'key', and the published COMPLIANT predicate is restated as its NON_COMPLIANT negation.
  Why / Fix: as above; this is the worst cause of the eight because the compliance predicate itself is rewritten.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#157.

Cause 2 of 8: control `arn:aws:controlcatalog:::control/do2podvuuqioqdro24fny7tbf` (EBS encryption by default).
  AWS: recorded response gives CreateTime 1590364800.0, Name 'Checks if Amazon Elastic Block Store (EBS) encryption is enabled by default' and Description 'Checks if Amazon Elastic Block Store (EBS) encryption is enabled by default. The rule is NON_COMPLIANT if the encryption is not enabled.'
  Emulator: CreateTime 1559260800; Name 'Checks if the account-level Amazon Elastic Block Store (EBS) encryption by default is enabled'; Description 'Checks if the account-level Amazon Elastic Block Store (EBS) encryption by default is enabled. The rule is NON_COMPLIANT if the account-level encryption by default is not enabled.' The emulator narrows the published scope by inserting 'account-level'.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#242.

Cause 3 of 8: control `arn:aws:controlcatalog:::control/96ojkxif5ixxv48cgnmbd6486` (non-default security groups attached to network interfaces).
  AWS: recorded response gives CreateTime 1563408000.0, Name 'Checks if non-default security groups are attached to elastic network interfaces' and Description 'Checks if non-default security groups are attached to elastic network interfaces. The rule is NON_COMPLIANT if the security group is not associated with a network interface.'
  Emulator: CreateTime 1698624000; Name 'Checks if non-default security groups are attached to Elastic network interfaces (ENIs)'; Description '... Elastic network interfaces (ENIs). The rule is NON_COMPLIANT if the security group is not associated with an Elastic network interface (ENI).' The '(ENI)' abbreviation and the capitalised 'Elastic' are not in the published text.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#270.

Cause 4 of 8: control `arn:aws:controlcatalog:::control/edlyctp7fji2loww5ndk0ym5w` (no policies attached directly to IAM users).
  AWS: recorded response gives CreateTime 1479772800.0 and Description 'Checks if none of your AWS Identity and Access Management (IAM) users have policies attached. IAM users must inherit permissions from IAM groups or roles. The rule is NON_COMPLIANT if there is at least one policy that is attached to the IAM user.'
  Emulator: CreateTime 1594339200; Description '... The rule is NON_COMPLIANT if there is at least one IAM user with a policy attached.' The final clause is rewritten from policy-subject to user-subject. Name matches on this row.
  Why / Fix: as above; this cause shows Description and CreateTime diverge independently of Name, so a fix limited to Name leaves it failing.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#417.

Cause 5 of 8: control `arn:aws:controlcatalog:::control/jy5yd51dcuq7lndh6tzq1odh` (Lambda function inside a VPC).
  AWS: recorded response gives CreateTime 1558310400.0, Name 'Checks if a Lambda function is allowed access to a virtual private cloud (VPC)' and Description 'Checks if a Lambda function is allowed access to a virtual private cloud (VPC). The rule is NON_COMPLIANT if the Lambda function is not VPC enabled.'
  Emulator: CreateTime 1610150400; Name 'Checks if an AWS Lambda function is allowed access to a virtual private cloud (VPC)'; Description likewise prefixed with 'an AWS'. The published text says 'a Lambda function', not 'an AWS Lambda function'.
  Why / Fix: as above. Even a one-word difference is a defect here, because the whole string is fixed published text with no variable part.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#471.

Cause 6 of 8: control `arn:aws:controlcatalog:::control/eii6ethb01dgch5ruy0ycag5g`.
  AWS: recorded response gives CreateTime 1636416000.0.
  Emulator: CreateTime 1532476800 — more than four years earlier. CreateTime is the SOLE divergent key on this row: Name, Description and every other member match, which proves the CreateTime column is wrong independently of the text columns.
  Why / Fix: as above; the CreateTime column of this seed row.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#530.

Cause 7 of 8: control `arn:aws:controlcatalog:::control/6zhndmw4dunmhrc0kgb7hbs4q` (OpenSearch node-to-node encryption).
  AWS: recorded response gives CreateTime 1637193600.0, Name 'Check that Amazon OpenSearch Service nodes are encrypted end to end' and Description 'Check that Amazon OpenSearch Service nodes are encrypted end to end. The rule is NON_COMPLIANT if the node-to-node encryption is not enabled on the domain' (published text ends with no full stop).
  Emulator: CreateTime 1612310400; Name 'Checks if Amazon OpenSearch Service nodes are encrypted end to end'; Description '... end to end. The rule is NON_COMPLIANT if the node-to-node encryption is not enabled on the domain.' The published leading verb 'Check that' is rewritten to 'Checks if' and a trailing full stop is added.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#532.

Cause 8 of 8: control `arn:aws:controlcatalog:::control/i4cdcl01auws2k0z9x9nt0ka` (KMS key configured for a SageMaker endpoint configuration).
  AWS: recorded response gives CreateTime 1575936000.0, Name 'Checks if AWS Key Management Service (AWS KMS) key is configured for an Amazon SageMaker endpoint configuration' and Description "Checks if AWS Key Management Service (AWS KMS) key is configured for an Amazon SageMaker endpoint configuration. The rule is NON_COMPLIANT if 'KmsKeyId' is not specified for the Amazon SageMaker endpoint configuration."
  Emulator: CreateTime 1686614400; Name 'Checks if an AWS Key Management Service (KMS) key is configured for an Amazon SageMaker endpoint configuration'; Description 'Checks if an AWS Key Management Service (KMS) key is configured ... The rule is NON_COMPLIANT if KmsKeyId is not specified ...' The published '(AWS KMS)' abbreviation is served as '(KMS)', an article is inserted, and the quotes around 'KmsKeyId' are dropped.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#643.

Relation to open issues: several controlcatalog ListControls issues are already open — "controlcatalog ListControls serves unpublished control Name, CreateTime and GovernedResources" (20261207T221054Z) and "controlcatalog ListControls serves a synthesized AWS Config control catalog: empty pages and minted-ARN substitutes" (20261213T071435Z). The replay reported all eight clusters above as UNOWNED: the first of those issues carries a disjoint set of replay keys (task#210, task#283, task#398, task#405, task#410, task#462, task#668, task#670, task#687, task#694) and names a different set of control ARNs, and the second is about records served under a minted ARN or omitted from the page entirely rather than records served correctly but with wrong contents. Closing either of those does not close these eight rows, which must be re-replayed on the steps listed above.

## Evidence
All 8 clusters are verdict=mismatch with expected_status 200 and actual_status 200, affected_count 1 each, stub_path empty and owned_by empty. Only `$.Controls[Arn=...]` member values diverge; status, envelope and ARN match.

1. task#157 $.Controls[Arn="arn:aws:controlcatalog:::control/b5uo2i5cg3b32u00h3fx6fbrt"].CreateTime: expected 1535500800.0, got 1592870400; .Description: expected 'Checks if AWS CloudTrail is configured to use the server side encryption (SSE) AWS Key Management Service (AWS KMS) encryption. The rule is COMPLIANT if the KmsKeyId is defined.', got 'Checks if AWS CloudTrail is configured to use the server side encryption (SSE) AWS Key Management Service key encryption. The rule is NON_COMPLIANT if the KmsKeyId is not defined.'; .Name: expected 'Checks if AWS CloudTrail is configured to use the server side encryption (SSE) AWS Key Management Service (AWS KMS) encryption', got 'Checks if AWS CloudTrail is configured to use the server side encryption (SSE) AWS Key Management Service key encryption'.
2. task#242 $.Controls[Arn="arn:aws:controlcatalog:::control/do2podvuuqioqdro24fny7tbf"].CreateTime: expected 1590364800.0, got 1559260800; .Description: expected 'Checks if Amazon Elastic Block Store (EBS) encryption is enabled by default. The rule is NON_COMPLIANT if the encryption is not enabled.', got 'Checks if the account-level Amazon Elastic Block Store (EBS) encryption by default is enabled. The rule is NON_COMPLIANT if the account-level encryption by default is not enabled.'; .Name: expected 'Checks if Amazon Elastic Block Store (EBS) encryption is enabled by default', got 'Checks if the account-level Amazon Elastic Block Store (EBS) encryption by default is enabled'.
3. task#270 $.Controls[Arn="arn:aws:controlcatalog:::control/96ojkxif5ixxv48cgnmbd6486"].CreateTime: expected 1563408000.0, got 1698624000; .Description: expected 'Checks if non-default security groups are attached to elastic network interfaces. The rule is NON_COMPLIANT if the security group is not associated with a network interface.', got 'Checks if non-default security groups are attached to Elastic network interfaces (ENIs). The rule is NON_COMPLIANT if the security group is not associated with an Elastic network interface (ENI).'; .Name: expected 'Checks if non-default security groups are attached to elastic network interfaces', got 'Checks if non-default security groups are attached to Elastic network interfaces (ENIs)'.
4. task#417 $.Controls[Arn="arn:aws:controlcatalog:::control/edlyctp7fji2loww5ndk0ym5w"].CreateTime: expected 1479772800.0, got 1594339200; .Description: expected 'Checks if none of your AWS Identity and Access Management (IAM) users have policies attached. IAM users must inherit permissions from IAM groups or roles. The rule is NON_COMPLIANT if there is at least one policy that is attached to the IAM user.', got '... The rule is NON_COMPLIANT if there is at least one IAM user with a policy attached.' (Name matches; these two are the only divergent keys.)
5. task#471 $.Controls[Arn="arn:aws:controlcatalog:::control/jy5yd51dcuq7lndh6tzq1odh"].CreateTime: expected 1558310400.0, got 1610150400; .Description: expected 'Checks if a Lambda function is allowed access to a virtual private cloud (VPC). The rule is NON_COMPLIANT if the Lambda function is not VPC enabled.', got 'Checks if an AWS Lambda function is allowed access to a virtual private cloud (VPC). The rule is NON_COMPLIANT if the Lambda function is not VPC enabled.'; .Name: expected 'Checks if a Lambda function is allowed access to a virtual private cloud (VPC)', got 'Checks if an AWS Lambda function is allowed access to a virtual private cloud (VPC)'.
6. task#530 $.Controls[Arn="arn:aws:controlcatalog:::control/eii6ethb01dgch5ruy0ycag5g"].CreateTime: expected 1636416000.0, got 1532476800 (the SOLE divergent key for this cluster).
7. task#532 $.Controls[Arn="arn:aws:controlcatalog:::control/6zhndmw4dunmhrc0kgb7hbs4q"].CreateTime: expected 1637193600.0, got 1612310400; .Description: expected 'Check that Amazon OpenSearch Service nodes are encrypted end to end. The rule is NON_COMPLIANT if the node-to-node encryption is not enabled on the domain', got 'Checks if Amazon OpenSearch Service nodes are encrypted end to end. The rule is NON_COMPLIANT if the node-to-node encryption is not enabled on the domain.'; .Name: expected 'Check that Amazon OpenSearch Service nodes are encrypted end to end', got 'Checks if Amazon OpenSearch Service nodes are encrypted end to end'.
8. task#643 $.Controls[Arn="arn:aws:controlcatalog:::control/i4cdcl01auws2k0z9x9nt0ka"].CreateTime: expected 1575936000.0, got 1686614400; .Description: expected "Checks if AWS Key Management Service (AWS KMS) key is configured for an Amazon SageMaker endpoint configuration. The rule is NON_COMPLIANT if 'KmsKeyId' is not specified for the Amazon SageMaker endpoint configuration.", got 'Checks if an AWS Key Management Service (KMS) key is configured for an Amazon SageMaker endpoint configuration. The rule is NON_COMPLIANT if KmsKeyId is not specified for the Amazon SageMaker endpoint configuration.'; .Name: expected 'Checks if AWS Key Management Service (AWS KMS) key is configured for an Amazon SageMaker endpoint configuration', got 'Checks if an AWS Key Management Service (KMS) key is configured for an Amazon SageMaker endpoint configuration'.

Model citation: smithy_query query=shape shape=ControlSummary on services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json -> `Arn` required (length 34..2048, pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$), `Name` required "The display name of the control", `Description` required "A description of the control, as it may appear in the console. Describes the functionality of the control.", `CreateTime` Timestamp "A timestamp that notes the time when the control was released (start of its life) as a governance capability in Amazon Web Services." No modeled constraint enumerates catalog content, so the recorded 200 response supplies the published values (recorded behavior only).

## Steps to Reproduce
1. Clone the repository and boot the emulator from this checkout, then replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus().
2. Fixture `controlcatalog-catalog-list-controls-aws-config-configrule` drives POST /list-controls (controlcatalog ListControls) across the AWS Config managed-rule slice of the catalog; every step returns HTTP 200 with a well-formed ListControlsResponse, so the divergence is only visible by comparing member values of the matched `$.Controls` element, never by status.
3. Representative: run step `task#157`, locate the `$.Controls` element whose `Arn` is `arn:aws:controlcatalog:::control/b5uo2i5cg3b32u00h3fx6fbrt`, and compare `CreateTime`, `Name` and `Description` with the recorded response. CreateTime comes back 1592870400 instead of 1535500800, and the published sentence 'The rule is COMPLIANT if the KmsKeyId is defined.' is served as 'The rule is NON_COMPLIANT if the KmsKeyId is not defined.'
4. Repeat for steps task#242, task#270, task#417, task#471, task#530, task#532 and task#643 of the same fixture, matching each returned control by its `Arn` as listed in the evidence section.
5. Note that the columns fail independently: task#530 diverges on `CreateTime` alone, task#417 diverges on `CreateTime` and `Description` with a correct `Name`, and the rest diverge on `CreateTime` plus both text members — a fix that corrects only one column leaves the other causes failing.
6. Re-replay all eight steps above to confirm a fix; replaying only the representative leaves seven causes unexercised.
