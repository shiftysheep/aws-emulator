// SPDX-License-Identifier: CC0-1.0

//! The Control Catalog serves the published text and release instant of a control an AWS
//! Config managed rule implements.
//!
//! The rule under test: **`Name`, `Description` and `CreateTime` are catalog CONTENT for the
//! control its `Arn` names, so each is served exactly as published — the text word for word,
//! the instant as recorded — by every reader, at every page size and in every session, never
//! re-worded, re-punctuated, re-scoped, restated as the negation of its published criterion,
//! or derived from anything in the row, the session or the request**. `ControlSummary$Name`
//! is the `@required` "display name of the control", `Description` the `@required`
//! "description of the control, as it may appear in the console" that "[d]escribes the
//! functionality of the control", and `CreateTime` "notes the time when the control was
//! released (start of its life) as a governance capability in Amazon Web Services"
//! (`smithy_query(query="shape", shape="ControlSummary",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/\
//! com-amazonaws-controlcatalog-controlcatalog.json")`). `ListControls` is `@readonly`, its
//! `Filter` only "narrows the results" and `MaxResults`/`NextToken` only page them, while
//! `GetControl` answers that same record; the catalog carries neither account nor Region in
//! its ARNs, so one ARN carries one such record for every caller and on every run, with no
//! request- or state-derived variable part in any of the three.
//!
//! The rows span what the rule generalises over within the AWS Config managed-rule slice of
//! the catalog: the governing service (CloudTrail, block storage, network interfaces, IAM,
//! Lambda, OpenSearch Service, SageMaker, certificates, log groups, addresses and backup
//! recovery points), the leading verb the published title uses (`Checks if` and `Check
//! that`), a criterion stated the COMPLIANT way round as well as the NON_COMPLIANT one, a
//! criterion that ends without a full stop, titles that expand an abbreviation and titles
//! that introduce none, a criterion that quotes a parameter name and one that does not, a
//! description that adds a sentence of its own between title and criterion, a global as well
//! as a regional control, and release instants a control holds alone beside ones two
//! controls share. Four rows are controls this project already served as published, so the
//! table is not the set of rows one report named.
//!
//! The sibling `controlcatalog_published_control_record_text` suite reads the same three
//! members over a different slice of the catalog; what this suite adds is this slice and a
//! SECOND session, so a value minted per run rather than published would show. The session,
//! the ARN form, the signed POST and the paginated walk come from the sibling
//! `controlcatalog_published_asset_library` suite rather than a second copy of them.

use std::collections::BTreeMap;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::controlcatalog_published_asset_library::{
    catalog_arn, emulator, listed_by_arn, post_ok, PAGE_SIZES,
};

/// One published control an AWS Config managed rule implements, as the catalog's own control
/// list publishes it.
///
/// Source: the Control Catalog's published `ListControls` record for the control named
/// `arn:{PARTITION}:controlcatalog:::control/{identifier}` — the display name and console
/// description published for it, and the instant it records as the control's release time in
/// seconds since the Unix epoch. `rule` is the AWS Config managed rule identifier that
/// implements the control, which is also the value the implementation filter selects it by.
struct PublishedRecord {
    identifier: &'static str,
    rule: &'static str,
    name: &'static str,
    description: &'static str,
    release_time: i64,
}

/// The published records read here.
const PUBLISHED_RECORDS: &[PublishedRecord] = &[
    // The published criterion is stated the COMPLIANT way round, and the title expands the
    // key service as `(AWS KMS)`.
    PublishedRecord {
        identifier: "b5uo2i5cg3b32u00h3fx6fbrt",
        rule: "CLOUD_TRAIL_ENCRYPTION_ENABLED",
        name: "Checks if AWS CloudTrail is configured to use the server side encryption \
               (SSE) AWS Key Management Service (AWS KMS) encryption",
        description: "Checks if AWS CloudTrail is configured to use the server side \
                      encryption (SSE) AWS Key Management Service (AWS KMS) encryption. \
                      The rule is COMPLIANT if the KmsKeyId is defined.",
        release_time: 1_535_500_800,
    },
    PublishedRecord {
        identifier: "do2podvuuqioqdro24fny7tbf",
        rule: "EC2_EBS_ENCRYPTION_BY_DEFAULT",
        name: "Checks if Amazon Elastic Block Store (EBS) encryption is enabled by default",
        description: "Checks if Amazon Elastic Block Store (EBS) encryption is enabled by \
                      default. The rule is NON_COMPLIANT if the encryption is not enabled.",
        release_time: 1_590_364_800,
    },
    // The published text introduces no abbreviation for the interface and spells it in lower
    // case; the release instant is the one the control over HTTPS viewer policies shares.
    PublishedRecord {
        identifier: "96ojkxif5ixxv48cgnmbd6486",
        rule: "EC2_SECURITY_GROUP_ATTACHED_TO_ENI",
        name: "Checks if non-default security groups are attached to elastic network \
               interfaces",
        description: "Checks if non-default security groups are attached to elastic \
                      network interfaces. The rule is NON_COMPLIANT if the security group \
                      is not associated with a network interface.",
        release_time: 1_563_408_000,
    },
    // A global control, and a description that carries a sentence of its own between the
    // title and the criterion.
    PublishedRecord {
        identifier: "edlyctp7fji2loww5ndk0ym5w",
        rule: "IAM_USER_NO_POLICIES_CHECK",
        name: "Checks if none of your AWS Identity and Access Management (IAM) users have \
               policies attached",
        description: "Checks if none of your AWS Identity and Access Management (IAM) \
                      users have policies attached. IAM users must inherit permissions \
                      from IAM groups or roles. The rule is NON_COMPLIANT if there is at \
                      least one policy that is attached to the IAM user.",
        release_time: 1_479_772_800,
    },
    PublishedRecord {
        identifier: "jy5yd51dcuq7lndh6tzq1odh",
        rule: "LAMBDA_INSIDE_VPC",
        name: "Checks if a Lambda function is allowed access to a virtual private \
               cloud (VPC)",
        description: "Checks if a Lambda function is allowed access to a virtual \
                      private cloud (VPC). The rule is NON_COMPLIANT if the Lambda \
                      function is not VPC enabled.",
        release_time: 1_558_310_400,
    },
    PublishedRecord {
        identifier: "eii6ethb01dgch5ruy0ycag5g",
        rule: "OPENSEARCH_IN_VPC_ONLY",
        name: "Checks if Amazon OpenSearch Service domains are in an Amazon Virtual \
               Private Cloud (VPC)",
        description: "Checks if Amazon OpenSearch Service domains are in an Amazon \
                      Virtual Private Cloud (VPC). The rule is NON_COMPLIANT if an \
                      OpenSearch Service domain endpoint is public.",
        release_time: 1_636_416_000,
    },
    // The published title opens with `Check that` rather than `Checks if`, and the published
    // criterion ends without a full stop.
    PublishedRecord {
        identifier: "6zhndmw4dunmhrc0kgb7hbs4q",
        rule: "OPENSEARCH_NODE_TO_NODE_ENCRYPTION_CHECK",
        name: "Check that Amazon OpenSearch Service nodes are encrypted end to end",
        description: "Check that Amazon OpenSearch Service nodes are encrypted end to end. \
                      The rule is NON_COMPLIANT if the node-to-node encryption is not \
                      enabled on the domain",
        release_time: 1_637_193_600,
    },
    // The published criterion quotes the rule's own parameter name.
    PublishedRecord {
        identifier: "i4cdcl01auws2k0z9x9nt0ka",
        rule: "SAGEMAKER_ENDPOINT_CONFIGURATION_KMS_KEY_CONFIGURED",
        name: "Checks if AWS Key Management Service (AWS KMS) key is configured for an \
               Amazon SageMaker endpoint configuration",
        description: "Checks if AWS Key Management Service (AWS KMS) key is configured for \
                      an Amazon SageMaker endpoint configuration. The rule is \
                      NON_COMPLIANT if 'KmsKeyId' is not specified for the Amazon \
                      SageMaker endpoint configuration.",
        release_time: 1_575_936_000,
    },
    // Controls this project already served as the catalog publishes them: the rule is read
    // over the published class, not over the rows one report listed.
    PublishedRecord {
        identifier: "807si05f8op37hy9qnk5nzylq",
        rule: "ACM_CERTIFICATE_TRANSPARENT_LOGGING_ENABLED",
        name: "Checks if AWS Certificate Manager certificates have certificate \
               transparency logging enabled",
        description: "Checks if AWS Certificate Manager certificates have certificate \
                      transparency logging enabled. The rule is NON_COMPLIANT if \
                      CertificateTransparencyLoggingPreference is explicitly set \
                      DISABLED.",
        release_time: 1_779_840_000,
    },
    PublishedRecord {
        identifier: "br8f3rbgtez3tn85jjem3nom",
        rule: "CW_LOGGROUP_RETENTION_PERIOD_CHECK",
        name: "Checks if an Amazon CloudWatch LogGroup retention period is set to greater \
               than 365 days or else a specified retention period",
        description: "Checks if an Amazon CloudWatch LogGroup retention period is set to \
                      greater than 365 days or else a specified retention period. The rule \
                      is NON_COMPLIANT if the retention period is less than \
                      MinRetentionTime, if specified, or else 365 days.",
        release_time: 1_594_166_400,
    },
    PublishedRecord {
        identifier: "91sn66egshnk7jeyn0k6p5z8q",
        rule: "EIP_ATTACHED",
        name: "Checks if all Elastic IP addresses that are allocated to an AWS account are \
               attached to EC2 instances or in-use elastic network interfaces",
        description: "Checks if all Elastic IP addresses that are allocated to an AWS \
                      account are attached to EC2 instances or in-use elastic network \
                      interfaces. The rule is NON_COMPLIANT if the 'AssociationId' is \
                      null for the Elastic IP address.",
        release_time: 1_451_606_400,
    },
    PublishedRecord {
        identifier: "f2z4q47tqvr1h0ovoy5klwp7o",
        rule: "BACKUP_RECOVERY_POINT_ENCRYPTED",
        name: "Checks if a recovery point is encrypted",
        description: "Checks if a recovery point is encrypted. The rule is NON_COMPLIANT \
                      if the recovery point is not encrypted.",
        release_time: 1_626_998_400,
    },
];

/// Walk `/list-controls` to its end and return every control it served, keyed by `Arn`.
async fn controls(
    router: &MultiServiceRouter,
    page_size: Option<u32>,
    body: &str,
    case: &str,
) -> BTreeMap<String, Value> {
    listed_by_arn(router, "/list-controls", "Controls", page_size, body, case).await
}

/// The `ListControls` body that narrows the listing to one implementation identifier
/// (`ImplementationIdentifierFilterList` admits exactly one:
/// `smithy_query(query="shape", shape="ImplementationFilter")`).
fn identifier_filter(rule: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Identifiers":["{rule}"]}}}}}}"#)
}

/// Read one control back through `GetControl`.
async fn get_control(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    post_ok(
        router,
        "/get-control",
        &format!(r#"{{"ControlArn":"{arn}"}}"#),
        case,
    )
    .await
}

/// The whole-second instant a served control carries as its `CreateTime`.
fn create_time(case: &str, control: &Value) -> i64 {
    let seconds = control
        .get("CreateTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!(
                "case {case}: CreateTime must be a timestamp, got {:?}",
                control.get("CreateTime")
            )
        });
    assert!(
        seconds > 0.0 && seconds.fract() == 0.0,
        "case {case}: expected a whole-second instant after the epoch, got {seconds}"
    );
    seconds as i64
}

/// A served control carries the published text and release instant `row` records for it.
fn assert_published_record(case: &str, control: &Value, row: &PublishedRecord) {
    assert_eq!(
        control.get("Name").and_then(Value::as_str),
        Some(row.name),
        "case {case}: expected the published Name {:?}, got {:?}",
        row.name,
        control.get("Name")
    );
    assert_eq!(
        control.get("Description").and_then(Value::as_str),
        Some(row.description),
        "case {case}: expected the published Description {:?}, got {:?}",
        row.description,
        control.get("Description")
    );
    assert_eq!(
        create_time(case, control),
        row.release_time,
        "case {case}: expected the published release instant {}, got {:?}",
        row.release_time,
        control.get("CreateTime")
    );
}

/// Every published control carries the catalog's own name, description and release instant —
/// through the unfiltered listing, through the filter naming its implementation, and through
/// `GetControl` — at every page size.
#[tokio::test]
async fn every_published_config_rule_control_carries_the_catalogs_own_text() {
    let router = emulator();

    for page_size in PAGE_SIZES {
        let listing_case = format!("catalog maxResults={page_size:?}");
        let whole = controls(&router, page_size, "{}", &listing_case).await;
        assert!(
            !whole.is_empty(),
            "case {listing_case}: ListControls must publish the catalog's controls"
        );

        for row in PUBLISHED_RECORDS {
            let arn = catalog_arn("control", row.identifier);
            let case = format!("{} maxResults={page_size:?}", row.rule);
            let selected = controls(&router, page_size, &identifier_filter(row.rule), &case).await;
            let fetched = get_control(&router, &arn, &case).await;

            for (reader, served) in [
                ("unfiltered listing", whole.get(&arn)),
                ("identifier filter", selected.get(&arn)),
                ("GetControl", Some(&fetched)),
            ] {
                let case = format!("{case} {reader}");
                let control = served.unwrap_or_else(|| {
                    panic!(
                        "case {case}: the catalog must publish {arn}, got {:?}",
                        whole.keys().collect::<Vec<_>>()
                    )
                });
                assert_published_record(&case, control, row);
            }

            assert_eq!(
                selected.get(&arn),
                whole.get(&arn),
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }
    }
}

/// The record is published content, not a per-session value: a SECOND emulator session, with
/// its own engine, publishes byte for byte the record the first one published.
#[tokio::test]
async fn a_second_session_publishes_the_same_record() {
    let first_session = emulator();
    let second_session = emulator();
    let case = "the published AWS Config managed-rule control records";

    let first = controls(&first_session, None, "{}", case).await;
    let second = controls(&second_session, None, "{}", case).await;

    for row in PUBLISHED_RECORDS {
        let arn = catalog_arn("control", row.identifier);
        let case = format!("{} in a second session", row.rule);
        let listed = first
            .get(&arn)
            .unwrap_or_else(|| panic!("case {case}: the catalog must publish {arn}"));
        let relisted = second
            .get(&arn)
            .unwrap_or_else(|| panic!("case {case}: the catalog must publish {arn}"));

        assert_published_record(&case, listed, row);
        for reported in ["Name", "Description", "CreateTime"] {
            assert_eq!(
                relisted[reported], listed[reported],
                "case {case}: every session must publish one {reported}, got {:?} and {:?}",
                listed[reported], relisted[reported]
            );
        }

        let fetched = get_control(&second_session, &arn, &case).await;
        assert_published_record(&case, &fetched, row);
    }
}
