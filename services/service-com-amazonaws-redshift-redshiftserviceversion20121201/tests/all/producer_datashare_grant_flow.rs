// SPDX-License-Identifier: CC0-1.0

//! Who a producer may authorize a datashare for: the consumer its own database
//! granted the share's usage to, named by the identifier that grant recorded.
//!
//! The RULE under test: a datashare is granted on the producer's DATABASE
//! (`GRANT USAGE ON DATASHARE … TO …`) and each consumer that grant names
//! becomes one association of the share, reported under the identifier the
//! control plane names that consumer by — the account on its own, or, where the
//! grant sends the account through its Glue Data Catalog (`VIA DATA CATALOG`),
//! that account behind the `DataCatalog/` prefix. That identifier is the one
//! `AuthorizeDataShare$ConsumerIdentifier` moves from `PENDING_AUTHORIZATION` to
//! `AUTHORIZED`, so a consumer reaching the share through a catalog and the same
//! account reaching it directly are two consumers: neither grant authorizes the
//! other, and a `ConsumerIdentifier` the producer's database granted nothing to
//! is the datashare's own fault.
//!
//! The rows span what the rule generalises over: which clause of the grant names
//! the consumer, which account it names, and the case the clause is written in.
//! The two refusal halves — a `ConsumerIdentifier` that names no consumer at all,
//! and one that names a consumer this producer never granted — are asserted on
//! every row, because they are what a client branches on.
//!
//! The Data API is mounted beside the control plane on one engine, the way the
//! router mounts them, because the shares these cases act on are created by SQL
//! and nothing else mints one. The control-plane harness is
//! [`crate::cluster_lifecycle`]'s and the Data API harness
//! [`crate::snapshot_data`]'s; both own theirs.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, assert_refusal, Emulator};
use crate::snapshot_data::{create_cluster, run_sql};

/// The producer cluster every case runs on, and the database its statements run
/// in.
const PRODUCER: &str = "datashare-grant-producer";
const DATABASE: &str = "dev";

/// A consumer account of this partition that is not the emulator's own — a
/// datashare is shared ACROSS accounts, so the grants below name one.
const CONSUMER_ACCOUNT: &str = "111122223333";

/// The prefix the identifier of a consumer reaching a datashare through an
/// account's Glue Data Catalog is written with, spelled out here rather than read
/// from the crate so a wrong constant in the implementation cannot make this
/// suite pass.
///
/// Source: the Amazon Redshift *Database Developer Guide* procedure for sharing
/// data with the Glue Data Catalog, where a share granted `TO ACCOUNT
/// '<account>' VIA DATA CATALOG` is authorized by naming that consumer
/// `DataCatalog/<account>`.
const DATA_CATALOG_PREFIX: &str = "DataCatalog/";

/// A `ConsumerIdentifier` that is none of the forms a data consumer is named by,
/// so it names no consumer whatever datashare the request also carried.
const MALFORMED_CONSUMER: &str = "12345";

/// One row of the consumer table: what the grant names, and the two identifiers
/// the same account is then known by.
struct ConsumerRow {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The consumer clause the `GRANT USAGE ON DATASHARE … TO` ends with.
    clause: String,
    /// `DataShareAssociation$ConsumerIdentifier` that grant leaves behind, which
    /// is the `ConsumerIdentifier` `AuthorizeDataShare` moves.
    identifier: String,
    /// The OTHER identifier the same account is named by — a consumer this
    /// producer did not grant the share's usage to, so one it cannot authorize.
    counterpart: String,
}

/// The two identifiers the account `account` is named a datashare consumer by:
/// the account on its own, and the account reaching the share through its Glue
/// Data Catalog.
fn account_forms(account: &str) -> (String, String) {
    (
        account.to_string(),
        format!("{DATA_CATALOG_PREFIX}{account}"),
    )
}

/// The part of `body` describing the datashare `arn`: everything from its own
/// `DataShareArn` to the next share's, so one share's associations are read apart
/// from another's. A datashare's `<member>` opens with that element and an
/// association's does not, which is what makes the split the share boundary.
fn share_block(body: &str, arn: &str) -> String {
    let marker = format!("{arn}</DataShareArn>");
    body.split("<DataShareArn>")
        .find(|block| block.starts_with(&marker))
        .unwrap_or_else(|| panic!("the datashare {arn} must be reported: {body}"))
        .to_string()
}

/// The `Status` of the association `body` reports with `consumer`, or `None` when
/// it reports none with that consumer.
///
/// One datashare carries one association per consumer, each a `<member>` of
/// `<DataShareAssociations>`, so the blocks are read apart before the consumer's
/// own is matched.
fn association_status(body: &str, consumer: &str) -> Option<String> {
    body.split("<member")
        .filter(|block| {
            all_text(block, "ConsumerIdentifier").first().map(String::as_str) == Some(consumer)
        })
        .find_map(|block| all_text(block, "Status").into_iter().next())
}

/// The ARN of the datashare `name` produced by the namespace `namespace_arn`.
///
/// A datashare ARN names the producer namespace and the share's own name, so it
/// is DERIVED from the namespace the control plane published rather than written
/// out: a client that holds the namespace holds the share's address.
fn data_share_arn(namespace_arn: &str, name: &str) -> String {
    let token = namespace_arn.rsplit([':', '/']).next().unwrap_or_default();
    let prefix = namespace_arn
        .split_once(":namespace")
        .map(|(head, _)| head)
        .unwrap_or_default();
    format!("{prefix}:datashare:{token}/{name}")
}

/// An emulator with the Data API mounted beside the control plane, holding one
/// producer cluster — and that cluster's published namespace ARN.
async fn producer() -> (Emulator, String) {
    let emulator = Emulator::with_data_api();
    create_cluster(&emulator, "the producer", PRODUCER, DATABASE).await;
    let described = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", PRODUCER)])
        .await;
    let namespace = described.text("ClusterNamespaceArn").unwrap_or_else(|| {
        panic!(
            "the producer cluster must publish its namespace ARN, got body {}",
            described.body
        )
    });
    (emulator, namespace)
}

#[tokio::test]
async fn a_producer_authorizes_the_consumer_its_own_grant_named() {
    let (emulator, namespace) = producer().await;

    let (direct, catalog) = account_forms(CONSUMER_ACCOUNT);
    let (other_direct, other_catalog) = account_forms("444455556666");
    let (lower_direct, lower_catalog) = account_forms("777788889999");
    let rows = [
        ConsumerRow {
            case: "an account granted the share directly",
            clause: format!("ACCOUNT '{CONSUMER_ACCOUNT}'"),
            identifier: direct,
            counterpart: catalog,
        },
        ConsumerRow {
            case: "the same account granted it through its Glue Data Catalog",
            clause: format!("ACCOUNT '{CONSUMER_ACCOUNT}' VIA DATA CATALOG"),
            identifier: format!("{DATA_CATALOG_PREFIX}{CONSUMER_ACCOUNT}"),
            counterpart: CONSUMER_ACCOUNT.to_string(),
        },
        ConsumerRow {
            case: "another account granted it through its catalog",
            clause: "ACCOUNT '444455556666' VIA DATA CATALOG".to_string(),
            identifier: other_catalog,
            counterpart: other_direct,
        },
        ConsumerRow {
            case: "a catalog grant written in lower case throughout",
            clause: "account '777788889999' via data catalog".to_string(),
            identifier: lower_catalog,
            counterpart: lower_direct,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let share = format!("grantshare{index}");
        let arn = data_share_arn(&namespace, &share);
        for sql in [
            format!("CREATE DATASHARE {share}"),
            format!("GRANT USAGE ON DATASHARE {share} TO {}", row.clause),
        ] {
            run_sql(&emulator, row.case, PRODUCER, DATABASE, &sql).await;
        }

        // The grant's association is reported under the identifier the consumer
        // is named by, waiting for the producer's authorization — and under that
        // identifier alone.
        let produced = emulator
            .call(
                "DescribeDataSharesForProducer",
                &[("ProducerArn", namespace.as_str())],
            )
            .await;
        assert_eq!(
            produced.status, 200,
            "case {}: expected the producer's read served, got {} with body {}",
            row.case, produced.status, produced.body
        );
        let granted = share_block(&produced.body, &arn);
        assert_eq!(
            association_status(&granted, &row.identifier).as_deref(),
            Some("PENDING_AUTHORIZATION"),
            "case {}: expected the consumer {:?} waiting for authorization, got {granted}",
            row.case,
            row.identifier
        );
        assert_eq!(
            association_status(&granted, &row.counterpart),
            None,
            "case {}: expected no association with {:?}, which was never granted, got {granted}",
            row.case,
            row.counterpart
        );

        // A value that names no consumer at all is refused on the REQUEST, before
        // the datashare is resolved.
        let malformed = emulator
            .call(
                "AuthorizeDataShare",
                &[
                    ("DataShareArn", arn.as_str()),
                    ("ConsumerIdentifier", MALFORMED_CONSUMER),
                ],
            )
            .await;
        assert_refusal(
            &format!("{} with a malformed consumer identifier", row.case),
            &malformed,
            400,
            "InvalidParameterValue",
            state::CONSUMER_IDENTIFIER_INVALID,
        );

        // The other form of the same account is a consumer this producer's
        // database granted nothing to, so there is no sharing with it to
        // authorize.
        let ungranted = emulator
            .call(
                "AuthorizeDataShare",
                &[
                    ("DataShareArn", arn.as_str()),
                    ("ConsumerIdentifier", row.counterpart.as_str()),
                ],
            )
            .await;
        assert_refusal(
            &format!("{} with the ungranted form {:?}", row.case, row.counterpart),
            &ungranted,
            400,
            "InvalidDataShareFault",
            state::DATA_SHARE_NOT_AVAILABLE,
        );

        // The identifier the grant named IS authorized, with no writes allowed
        // because the call asked for none, and a later read reports it.
        let authorized = emulator
            .call(
                "AuthorizeDataShare",
                &[
                    ("DataShareArn", arn.as_str()),
                    ("ConsumerIdentifier", row.identifier.as_str()),
                ],
            )
            .await;
        assert_eq!(
            authorized.status, 200,
            "case {}: expected the authorization served, got {} with body {}",
            row.case, authorized.status, authorized.body
        );
        assert_eq!(
            association_status(&authorized.body, &row.identifier).as_deref(),
            Some("AUTHORIZED"),
            "case {}: expected {:?} authorized, got body {}",
            row.case,
            row.identifier,
            authorized.body
        );
        assert_eq!(
            authorized.text("ProducerAllowedWrites").as_deref(),
            Some("false"),
            "case {}: an authorization that asked for no writes allowed none, got body {}",
            row.case,
            authorized.body
        );

        let read_back = emulator
            .call(
                "DescribeDataSharesForProducer",
                &[("ProducerArn", namespace.as_str())],
            )
            .await;
        let settled = share_block(&read_back.body, &arn);
        assert_eq!(
            association_status(&settled, &row.identifier).as_deref(),
            Some("AUTHORIZED"),
            "case {}: a later producer read reports the authorization, got {settled}",
            row.case
        );
    }
}

#[tokio::test]
async fn both_forms_of_one_account_are_two_associations_of_one_share() {
    let (emulator, namespace) = producer().await;
    let share = "grantshareboth";
    let arn = data_share_arn(&namespace, share);
    let (direct, catalog) = account_forms(CONSUMER_ACCOUNT);

    for sql in [
        format!("CREATE DATASHARE {share}"),
        format!("GRANT USAGE ON DATASHARE {share} TO ACCOUNT '{CONSUMER_ACCOUNT}'"),
        format!(
            "GRANT USAGE ON DATASHARE {share} TO ACCOUNT '{CONSUMER_ACCOUNT}' VIA DATA CATALOG"
        ),
    ] {
        run_sql(&emulator, "both forms", PRODUCER, DATABASE, &sql).await;
    }

    // Authorizing one of them moves that association and leaves the other exactly
    // where its own grant put it.
    let authorized = emulator
        .call(
            "AuthorizeDataShare",
            &[
                ("DataShareArn", arn.as_str()),
                ("ConsumerIdentifier", catalog.as_str()),
            ],
        )
        .await;
    assert_eq!(
        authorized.status, 200,
        "case both forms: expected the authorization served, got {} with body {}",
        authorized.status, authorized.body
    );

    let read = emulator
        .call("DescribeDataShares", &[("DataShareArn", arn.as_str())])
        .await;
    assert_eq!(
        association_status(&read.body, &catalog).as_deref(),
        Some("AUTHORIZED"),
        "case both forms: expected the catalog consumer authorized, got body {}",
        read.body
    );
    assert_eq!(
        association_status(&read.body, &direct).as_deref(),
        Some("PENDING_AUTHORIZATION"),
        "case both forms: expected the direct consumer still waiting, got body {}",
        read.body
    );
}
