// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for replacing a CloudWatchOmni lookup table's content: `UpdateLookup`
//! against the reads that report the table, `GetLookupData` and `GetLookup`.
//!
//! Every call goes through a real operation handler holding the SAME shared engine the router
//! hands every service, so a write is observable by the reader that runs next.
//!
//! The suite asserts the RULE rather than one recorded exchange: a lookup table IS the CSV
//! content it was LAST written from, so after a content write
//!
//! * `GetLookupData` answers that content in full and verbatim — "Replacing the content
//!   replaces every row: there is no partial row update" (`UpdateLookup`), so nothing of the
//!   content it held before survives;
//! * `GetLookup`'s `columns`, `rowCount` and `sizeBytes` are recomputed from it — the column
//!   names its header record names in header order, the data records under that header, and
//!   the content's own byte length — and `updatedAt` is the instant that content was written;
//! * the table's identity is untouched: its id, name, ARN and `createdAt` are what the create
//!   minted.
//!
//! And around it: "Only the fields you provide are changed", so a call that names no content
//! leaves the content and the instant it was written where they are; a refused call writes
//! nothing at all; and whatever the content is replaced with is held to the same reading a
//! create's content is.
//!
//! Each assertion names its case and the actual value, so a failure identifies the row of the
//! table that broke.

use std::sync::Arc;
use std::time::Instant;

use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::create_lookup::{CreateLookup, CreateLookupError};
use omni::ops::get_lookup::{GetLookup, GetLookupError};
use omni::ops::get_lookup_data::{GetLookupData, GetLookupDataError};
use omni::ops::get_telemetry_query_results::GetTelemetryQueryResults;
use omni::ops::start_telemetry_query::{StartTelemetryQuery, StartTelemetryQueryError};
use omni::ops::start_telemetry_query_session::{
    StartTelemetryQuerySession, StartTelemetryQuerySessionError,
};
use omni::ops::types::{
    CreateLookupInput, CreateLookupOutput, GetLookupDataInput, GetLookupDataOutput, GetLookupInput,
    GetLookupOutput, GetTelemetryQueryResultsInput, StartTelemetryQueryInput,
    StartTelemetryQuerySessionInput, UpdateLookupInput, UpdateLookupOutput,
};
use omni::ops::update_lookup::{UpdateLookup, UpdateLookupError, UpdateLookupErrorModeled};
use omni::scaffolded::Scaffolded;
use omni::state::{
    lookup_not_found_message, read_lookup_body, LOOKUP_IDENTIFIER_LENGTH,
    LOOKUP_SOURCE_AT_MOST_ONE, QUERY_STATUS_RUNNING,
};

use super::telemetry_query_execution::{SETTLE_DEADLINE, SETTLE_POLL_INTERVAL};

/// The region the suite signs for.
const REGION: &str = "us-west-2";

/// The access key id the suite signs with.
const ACCESS_KEY_ID: &str = "AKIDLOOKUPWRITE";

/// A query a submission admits: it names the account's datastore and bounds its scan, which is
/// what `StartTelemetryQuery` requires of one.
const QUERY: &str = "SELECT region, team FROM default WHERE timestamp BETWEEN \
                     '2026-01-01T00:00:00Z' AND '2026-01-02T00:00:00Z'";

/// The content every table in this suite is created from, before anything replaces it.
const CREATED_FROM: &str = "region_code,owner\nalpha,storage\nbeta,network\n";

/// A SigV4 `Authorization` header whose credential scope names this service's signing name
/// (the router's routing key), the region the handlers record and `ACCESS_KEY_ID`.
fn signed_request_parts() -> http::request::Parts {
    let (parts, ()) = http::Request::builder()
        .method("POST")
        .uri("/service/CloudWatchOmniFrontend/operation/Unused")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCESS_KEY_ID}/20260101/{REGION}/cloudwatch/aws4_request, \
                 SignedHeaders=host, Signature=emulator"
            ),
        )
        .body(())
        .expect("a well-formed request")
        .into_parts();
    parts
}

/// One emulator: one shared engine, the service mounted on a router, and the request metadata a
/// handler reads.
struct Omni {
    engine: Arc<engine::InMemoryEngine>,
    service: omni::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

impl Omni {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        // The router's service and the operations constructed below all hold the SAME engine,
        // so both front doors read and write one store.
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
        Self {
            service: omni::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts: signed_request_parts(),
        }
    }

    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    async fn create_lookup(
        &self,
        input: CreateLookupInput,
    ) -> Result<CreateLookupOutput, CreateLookupError> {
        CreateLookup::new(Arc::clone(&self.engine))
            .handle(input, &self.ctx())
            .await
    }

    async fn update_lookup(
        &self,
        input: UpdateLookupInput,
    ) -> Result<UpdateLookupOutput, UpdateLookupError> {
        UpdateLookup::new(Arc::clone(&self.engine))
            .handle(input, &self.ctx())
            .await
    }

    async fn get_lookup(&self, identifier: &str) -> Result<GetLookupOutput, GetLookupError> {
        GetLookup::new(Arc::clone(&self.engine))
            .handle(
                GetLookupInput {
                    identifier: identifier.to_string(),
                },
                &self.ctx(),
            )
            .await
    }

    async fn get_lookup_data(
        &self,
        identifier: &str,
    ) -> Result<GetLookupDataOutput, GetLookupDataError> {
        GetLookupData::new(Arc::clone(&self.engine))
            .handle(
                GetLookupDataInput {
                    identifier: identifier.to_string(),
                },
                &self.ctx(),
            )
            .await
    }

    async fn start_session(&self) -> Result<String, StartTelemetryQuerySessionError> {
        StartTelemetryQuerySession::new(Arc::clone(&self.engine))
            .handle(
                StartTelemetryQuerySessionInput { session_name: None },
                &self.ctx(),
            )
            .await
            .map(|output| output.session_id)
    }

    /// Submit `query_string` and wait until its run is no longer in flight, so the `queryId` it
    /// answers names a query whose RESULTS a table's content can be replaced from.
    ///
    /// A query runs out of band of the submission that accepted it, so what this waits on is the
    /// CONDITION — the record reporting a terminal status — polled until it holds or the
    /// generous deadline below passes.
    async fn start_query(
        &self,
        session_id: &str,
        query_string: &str,
    ) -> Result<String, StartTelemetryQueryError> {
        let query_id = StartTelemetryQuery::new(Arc::clone(&self.engine))
            .handle(
                StartTelemetryQueryInput {
                    query_string: query_string.to_string(),
                    session_id: session_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .map(|output| output.query_id)?;
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let read = GetTelemetryQueryResults::new(Arc::clone(&self.engine))
                .handle(
                    GetTelemetryQueryResultsInput {
                        query_id: query_id.clone(),
                        next_token: None,
                        max_results: None,
                    },
                    &self.ctx(),
                )
                .await
                .expect("the query the caller submitted is the caller's to read");
            if read.status != QUERY_STATUS_RUNNING {
                return Ok(query_id);
            }
            assert!(
                Instant::now() < deadline,
                "the run of {query_id:?} never left {QUERY_STATUS_RUNNING:?}, got {read:?}"
            );
            ::tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
        }
    }

    /// Create a table under `name` from [`CREATED_FROM`] and hand back the id the backend
    /// minted for it, which is what every lookup operation addresses it by.
    async fn created_table(&self, name: &str) -> String {
        let created = self
            .create_lookup(create_input(name, CREATED_FROM))
            .await
            .expect("a table created from readable CSV content");
        created
            .arn
            .rsplit('/')
            .next()
            .map(str::to_string)
            .filter(|id| id.chars().count() == LOOKUP_IDENTIFIER_LENGTH)
            .unwrap_or_else(|| panic!("the create answers an ARN ending in the minted id"))
    }
}

/// Require a modelled failure with the status and error code the model declares for it, and
/// hand the failure back so a row can assert its message as well.
fn refused<'a, O: std::fmt::Debug, E: OperationError + std::fmt::Debug>(
    case: &str,
    result: &'a Result<O, E>,
    expected_status: u16,
    expected_code: &str,
) -> &'a E {
    match result {
        Ok(output) => panic!(
            "case {case:?}: expected {expected_code} ({expected_status}), got Ok({output:?})"
        ),
        Err(error) => {
            assert_eq!(
                error.shape_name(),
                expected_code,
                "case {case:?}: expected error code {expected_code}, got {error:?}"
            );
            assert_eq!(
                error.http_status(),
                expected_status,
                "case {case:?}: expected HTTP {expected_status} for {expected_code}, got {}",
                error.http_status()
            );
            error
        }
    }
}

/// The whole message a refused write carries, so a row can assert the wording as well as the
/// code.
fn refusal_message(case: &str, error: &UpdateLookupError) -> String {
    match error {
        Scaffolded::Modeled(UpdateLookupErrorModeled::ValidationException(failure)) => {
            failure.message.clone()
        }
        Scaffolded::Modeled(UpdateLookupErrorModeled::ResourceNotFoundException(failure)) => {
            failure.message.clone()
        }
        other => panic!("case {case:?}: expected a refusal carrying a message, got {other:?}"),
    }
}

/// The smallest create the model admits, for a `name` filled from `body`.
fn create_input(name: &str, body: &str) -> CreateLookupInput {
    CreateLookupInput {
        name: name.to_string(),
        body: Some(body.to_string()),
        description: None,
        query_id: None,
        kms_key_arn: None,
        tags: None,
        client_token: None,
    }
}

/// An update that asks for nothing at all, for a row to fill the one member it is about.
fn update_input(identifier: &str) -> UpdateLookupInput {
    UpdateLookupInput {
        identifier: identifier.to_string(),
        body: None,
        description: None,
        query_id: None,
        kms_key_arn: None,
    }
}

/// Assert that both reads of `identifier` report `body` and the metadata derived from it: the
/// `columns` its header record names in header order, the `row_count` data records under that
/// header, and a `sizeBytes` that is the content's own length in bytes.
///
/// The expected columns and row count are the row's own, stated beside the content rather than
/// read out of it, so the assertion is what the content MEANS and not what the service's reader
/// made of it.
async fn reads_report(
    omni: &Omni,
    case: &str,
    identifier: &str,
    body: &str,
    columns: &[&str],
    row_count: i64,
) -> GetLookupOutput {
    let data = omni
        .get_lookup_data(identifier)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the content reads back, got {error:?}"));
    assert_eq!(
        data.rows, body,
        "case {case:?}: expected the last-written content verbatim, got {:?}",
        data.rows
    );
    let read = omni
        .get_lookup(identifier)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the table reads back, got {error:?}"));
    assert_eq!(
        read.columns, columns,
        "case {case:?}: expected the columns {columns:?} of the last-written content, got {:?}",
        read.columns
    );
    assert_eq!(
        read.row_count, row_count,
        "case {case:?}: expected {row_count} data records, got {}",
        read.row_count
    );
    assert_eq!(
        read.size_bytes,
        i64::try_from(body.len()).expect("a body shorter than i64::MAX"),
        "case {case:?}: expected the byte length {} of the last-written content, got {}",
        body.len(),
        read.size_bytes
    );
    // The reading the service does of that content agrees with the row's own account of it, so
    // a row states the table's shape once and both reads are held to it.
    let parsed = read_lookup_body(body).expect("the row's content describes a table");
    assert_eq!(
        (parsed.columns.len(), parsed.row_count),
        (columns.len(), row_count),
        "case {case:?}: the row's own account of the content, got {parsed:?}"
    );
    read
}

/// The columns [`CREATED_FROM`] names, in header order.
const CREATED_COLUMNS: [&str; 2] = ["region_code", "owner"];

/// How many data records [`CREATED_FROM`] carries.
const CREATED_ROWS: i64 = 2;

#[tokio::test]
async fn a_replacement_body_is_the_content_and_the_metadata_every_read_reports() {
    let omni = Omni::new();
    // Rows differ along what the rule generalises over: how many columns and data records the
    // replacement carries next to the content it replaces (more, fewer, none at all), the CSV
    // forms a field can take (quoted, carrying the delimiter, carrying a newline, empty), the
    // line terminator, and content whose byte length is not its character count.
    let wide_columns: Vec<String> = (0..12).map(|column| format!("c{column}")).collect();
    let wide = wide_columns.join(",");
    for (case, replacement, columns, rows) in [
        (
            "a column and a record added",
            "region_code,owner,tier\ngamma,compute,gold\ndelta,billing,silver\nepsilon,search,\
             bronze\n"
                .to_string(),
            vec!["region_code", "owner", "tier"],
            3,
        ),
        (
            "a column dropped and the rows kept",
            "region_code\ngamma\ndelta\n".to_string(),
            vec!["region_code"],
            2,
        ),
        (
            "every data record removed",
            "region_code,owner\n".to_string(),
            vec!["region_code", "owner"],
            0,
        ),
        (
            "a quoted field carrying the delimiter and a quote",
            "region_code,owner\n\"alpha,beta\",\"the \"\"storage\"\" team\"\n".to_string(),
            vec!["region_code", "owner"],
            1,
        ),
        (
            "a quoted field carrying a record terminator",
            "region_code,owner\ngamma,\"compute\nand storage\"\n".to_string(),
            vec!["region_code", "owner"],
            1,
        ),
        (
            "an empty field",
            "region_code,owner\ngamma,\ndelta,billing\n".to_string(),
            vec!["region_code", "owner"],
            2,
        ),
        (
            "CRLF record terminators",
            "region_code,owner\r\ngamma,compute\r\ndelta,billing\r\n".to_string(),
            vec!["region_code", "owner"],
            2,
        ),
        (
            "values whose byte length exceeds their character count",
            "region_code,owner\nαλφα,αποθήκευση\n".to_string(),
            vec!["region_code", "owner"],
            1,
        ),
        (
            "a wider header than the table ever held",
            format!("{wide}\n{}\n", ["v"; 12].join(",")),
            wide_columns.iter().map(String::as_str).collect(),
            1,
        ),
    ] {
        let identifier = omni.created_table("replaced").await;
        let created = omni
            .get_lookup(&identifier)
            .await
            .expect("the created table reads back");
        // The table is the content it was created from, until something replaces it.
        reads_report(
            &omni,
            "before the replacement",
            &identifier,
            CREATED_FROM,
            &CREATED_COLUMNS,
            CREATED_ROWS,
        )
        .await;

        let written = omni
            .update_lookup(UpdateLookupInput {
                body: Some(replacement.clone()),
                ..update_input(&identifier)
            })
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the replacement is accepted, got {error:?}")
            });

        let read = reads_report(&omni, case, &identifier, &replacement, &columns, rows).await;
        // Nothing of the previous content survives: the rows it carried are gone from the
        // content the read answers, rather than merged into it.
        let data = omni
            .get_lookup_data(&identifier)
            .await
            .expect("the content reads back");
        assert!(
            !data.rows.contains("alpha,storage"),
            "case {case:?}: a replaced row is gone, got {:?}",
            data.rows
        );
        // The write answers the same table the reads report, and the table's identity is
        // untouched by it.
        assert_eq!(
            written.arn, created.arn,
            "case {case:?}: expected the table's own ARN, got {:?}",
            written.arn
        );
        assert_eq!(
            read.name, created.name,
            "case {case:?}: a replacement renames nothing, got {:?}",
            read.name
        );
        assert_eq!(
            read.created_at.secs(),
            created.created_at.secs(),
            "case {case:?}: a replacement does not move createdAt, got {:?}",
            read.created_at
        );
        assert_eq!(
            read.updated_at.secs(),
            written.updated_at.secs(),
            "case {case:?}: expected the instant the write reported, got {:?}",
            read.updated_at
        );
        assert!(
            read.updated_at.secs() >= created.created_at.secs(),
            "case {case:?}: the content was written at or after the table was created, got {:?}",
            read.updated_at
        );

        // The staleness the rule is about is not a read-after-write race: a later re-read
        // reports the replacement too.
        reads_report(&omni, case, &identifier, &replacement, &columns, rows).await;

        omni.update_lookup(UpdateLookupInput {
            body: Some(CREATED_FROM.to_string()),
            ..update_input(&identifier)
        })
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: content is replaceable again: {error:?}"));
        // The content is whatever was written LAST, whichever direction the shape moved in.
        reads_report(
            &omni,
            case,
            &identifier,
            CREATED_FROM,
            &CREATED_COLUMNS,
            CREATED_ROWS,
        )
        .await;

        omni::ops::delete_lookup::DeleteLookup::new(Arc::clone(&omni.engine))
            .handle(
                omni::ops::types::DeleteLookupInput {
                    identifier: identifier.clone(),
                },
                &omni.ctx(),
            )
            .await
            .expect("the table is released for the next row");
    }
}

#[tokio::test]
async fn a_replacement_from_a_query_is_read_like_one_from_csv() {
    let omni = Omni::new();
    let identifier = omni.created_table("from_a_query").await;
    let session = omni.start_session().await.expect("a session starts");
    let query_id = omni
        .start_query(&session, QUERY)
        .await
        .expect("a bounded query over the account's datastore is submitted");

    omni.update_lookup(UpdateLookupInput {
        query_id: Some(query_id),
        ..update_input(&identifier)
    })
    .await
    .expect("content replaced from the caller's own completed query");

    // The content is the CSV that query's result set renders as — a header record naming the
    // columns it projected, in the order it projected them — and it reads back through the same
    // reading a submitted body goes through.
    reads_report(
        &omni,
        "a query source",
        &identifier,
        "region,team\n",
        &["region", "team"],
        0,
    )
    .await;
}

#[tokio::test]
async fn only_the_fields_the_request_provides_are_changed() {
    let omni = Omni::new();
    let identifier = omni.created_table("partially_updated").await;
    let replacement = "region_code,owner,tier\ngamma,compute,gold\n";
    /// The columns `replacement`'s header record names, in header order.
    const REPLACED_COLUMNS: [&str; 3] = ["region_code", "owner", "tier"];
    let written = omni
        .update_lookup(UpdateLookupInput {
            body: Some(replacement.to_string()),
            description: Some("the regions this account owns".to_string()),
            ..update_input(&identifier)
        })
        .await
        .expect("a content and description replacement");
    let read = reads_report(
        &omni,
        "content and description",
        &identifier,
        replacement,
        &REPLACED_COLUMNS,
        1,
    )
    .await;
    assert_eq!(
        read.description.as_deref(),
        Some("the regions this account owns"),
        "expected the description the write named, got {:?}",
        read.description
    );

    // A call that names no content leaves the content alone — and `updatedAt` is "the timestamp
    // when the lookup table's content was last written", so it stays at the instant the content
    // the table still holds was written.
    omni.update_lookup(UpdateLookupInput {
        description: Some("renamed in words only".to_string()),
        ..update_input(&identifier)
    })
    .await
    .expect("a description-only update");
    let after = reads_report(
        &omni,
        "a description-only update",
        &identifier,
        replacement,
        &REPLACED_COLUMNS,
        1,
    )
    .await;
    assert_eq!(
        after.description.as_deref(),
        Some("renamed in words only"),
        "expected the new description, got {:?}",
        after.description
    );
    assert_eq!(
        after.updated_at.secs(),
        written.updated_at.secs(),
        "a call that wrote no content does not move updatedAt, got {:?}",
        after.updated_at
    );

    // "Supply an empty string to remove it, leaving the table with no description."
    omni.update_lookup(UpdateLookupInput {
        description: Some(String::new()),
        ..update_input(&identifier)
    })
    .await
    .expect("an update that removes the description");
    let cleared = reads_report(
        &omni,
        "a removed description",
        &identifier,
        replacement,
        &REPLACED_COLUMNS,
        1,
    )
    .await;
    assert!(
        cleared.description.is_none(),
        "an empty description leaves the table with none, got {:?}",
        cleared.description
    );
}

#[tokio::test]
async fn a_refused_replacement_leaves_the_table_as_it_was() {
    let omni = Omni::new();
    let identifier = omni.created_table("unchanged").await;
    // Rows span the ways a write can name no content this service would hold: two sources at
    // once, content that describes no table (a record disagreeing with the header, a header
    // naming nothing, a header naming one column twice, a column outside the class a column
    // name is drawn from) and a table that is not there.
    let missing = "0".repeat(LOOKUP_IDENTIFIER_LENGTH);
    for (case, input, status, code, expected_message) in [
        (
            "both content sources",
            UpdateLookupInput {
                body: Some("region_code\ngamma\n".to_string()),
                query_id: Some("a-query".to_string()),
                ..update_input(&identifier)
            },
            400,
            "ValidationException",
            Some(LOOKUP_SOURCE_AT_MOST_ONE.to_string()),
        ),
        (
            "a record disagreeing with the header",
            UpdateLookupInput {
                body: Some("region_code,owner\ngamma\n".to_string()),
                ..update_input(&identifier)
            },
            400,
            "ValidationException",
            None,
        ),
        (
            "a header naming one column twice",
            UpdateLookupInput {
                body: Some("owner,owner\ngamma,delta\n".to_string()),
                ..update_input(&identifier)
            },
            400,
            "ValidationException",
            None,
        ),
        (
            "a column outside the class a column name is drawn from",
            UpdateLookupInput {
                body: Some("Region Code\ngamma\n".to_string()),
                ..update_input(&identifier)
            },
            400,
            "ValidationException",
            None,
        ),
        (
            "a query this caller never submitted",
            UpdateLookupInput {
                query_id: Some("00000000-0000-4000-8000-000000000000".to_string()),
                ..update_input(&identifier)
            },
            400,
            "ValidationException",
            None,
        ),
        (
            "a table the store holds nothing under",
            UpdateLookupInput {
                body: Some("region_code\ngamma\n".to_string()),
                ..update_input(&missing)
            },
            404,
            "ResourceNotFoundException",
            Some(lookup_not_found_message(&missing)),
        ),
    ] {
        let result = omni.update_lookup(input).await;
        let error = refused(case, &result, status, code);
        let message = refusal_message(case, error);
        assert!(
            !message.is_empty(),
            "case {case:?}: a refusal says what was wrong, got {message:?}"
        );
        if let Some(expected) = expected_message {
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
        // Nothing was written for any of them: the table still reports the content it held.
        reads_report(
            &omni,
            case,
            &identifier,
            CREATED_FROM,
            &CREATED_COLUMNS,
            CREATED_ROWS,
        )
        .await;
    }
}
