// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for CloudWatchOmni's lookup tables: `CreateLookup`, `GetLookup`,
//! `GetLookupData`, `ListLookups` and `DeleteLookup`.
//!
//! Every call goes through a real operation handler holding the SAME shared engine the
//! router hands every service, so a create is observable by the reader that runs next.
//! Failures are the operations' own modelled errors, so each assertion checks the wire facts
//! that are requirements: the HTTP status, the error code and the message.
//!
//! The suite asserts the RULES rather than one recorded exchange:
//!
//! * a lookup table IS the CSV content it was filled from — "The first record is the header
//!   and supplies the column names" — so a create derives the table's columns, its row count
//!   and its size from that content, whatever form the CSV takes, and `GetLookupData` answers
//!   the content back verbatim;
//! * content that describes no table (a record disagreeing with the header, a header naming
//!   nothing or naming one column twice, a column outside the class a column name is drawn
//!   from) is a `ValidationException` (400) that persists nothing;
//! * "Exactly one of body and queryId must be specified", so a create naming neither source
//!   — or both — is refused with that rule and mints nothing;
//! * a table filled from a query holds the rows THAT query projected, with its columns in the
//!   order it projected them, read back exactly as a table filled from CSV is;
//! * "Lookup table names must be unique within the account and Region", so a second table
//!   under a live name is a `ConflictException` (409) that leaves the first one as it was —
//!   and the name is free again once the table is deleted;
//! * "Retrying with the same token returns the original lookup table instead of creating a
//!   duplicate", so a repeated create under one `clientToken` answers the first table and
//!   mints no second one;
//! * an id the store holds nothing under resolves to nothing: `ResourceNotFoundException`
//!   (404) from the read, the content read and the delete alike;
//! * `ListLookups` reports a summary of every table the account holds, in creation order and
//!   without the content, paged at `maxResults` with a `nextToken` that resumes where the
//!   page stopped, and refuses a token it did not mint.
//!
//! Each assertion names its case and the actual value, so a failure identifies the row of the
//! table that broke.

use std::sync::Arc;
use std::time::Instant;

use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::create_lookup::{CreateLookup, CreateLookupError, CreateLookupErrorModeled};
use omni::ops::delete_lookup::{DeleteLookup, DeleteLookupError, DeleteLookupErrorModeled};
use omni::ops::get_lookup::{GetLookup, GetLookupError, GetLookupErrorModeled};
use omni::ops::get_lookup_data::{
    GetLookupData, GetLookupDataError, GetLookupDataErrorModeled,
};
use omni::ops::list_lookups::{ListLookups, ListLookupsError, ListLookupsErrorModeled};
use omni::ops::get_telemetry_query_results::GetTelemetryQueryResults;
use omni::ops::start_telemetry_query::{StartTelemetryQuery, StartTelemetryQueryError};
use omni::ops::start_telemetry_query_session::{
    StartTelemetryQuerySession, StartTelemetryQuerySessionError,
};
use omni::ops::types::{
    CreateLookupInput, CreateLookupOutput, DeleteLookupInput, DeleteLookupOutput, GetLookupDataInput,
    GetLookupDataOutput, GetLookupInput, GetLookupOutput, GetTelemetryQueryResultsInput,
    ListLookupsInput, ListLookupsOutput, StartTelemetryQueryInput, StartTelemetryQuerySessionInput,
};
use omni::scaffolded::Scaffolded;
use omni::state::{
    lookup_already_exists_message, lookup_not_found_message, read_lookup_body,
    INVALID_NEXT_TOKEN_MESSAGE, LOOKUP_ARN_RESOURCE_TYPE, LOOKUP_BODY_HEADER_REQUIRED,
    LOOKUP_IDENTIFIER_LENGTH, LOOKUP_SOURCE_REQUIRED, MAX_LOOKUP_COLUMN_NAME,
    QUERY_STATUS_RUNNING,
};

use super::telemetry_query_execution::{SETTLE_DEADLINE, SETTLE_POLL_INTERVAL};

/// The region the suite signs for; the handlers record the signed region on each resource, so
/// every ARN below is expected to carry it.
const REGION: &str = "us-west-2";

/// The access key id the suite signs with.
const ACCESS_KEY_ID: &str = "AKIDLOOKUP";

/// A query a submission admits: it names the account's datastore and bounds its scan, which
/// is what `StartTelemetryQuery` requires of one.
const QUERY: &str = "SELECT region, team FROM default WHERE timestamp BETWEEN \
                     '2026-01-01T00:00:00Z' AND '2026-01-02T00:00:00Z'";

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

/// One emulator: one shared engine, the service mounted on a router, and the request metadata
/// a handler reads.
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
        input: &CreateLookupInput,
    ) -> Result<CreateLookupOutput, CreateLookupError> {
        CreateLookup::new(Arc::clone(&self.engine))
            .handle(input.clone(), &self.ctx())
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

    async fn list_lookups(
        &self,
        input: ListLookupsInput,
    ) -> Result<ListLookupsOutput, ListLookupsError> {
        ListLookups::new(Arc::clone(&self.engine))
            .handle(input, &self.ctx())
            .await
    }

    async fn delete_lookup(
        &self,
        identifier: &str,
    ) -> Result<DeleteLookupOutput, DeleteLookupError> {
        DeleteLookup::new(Arc::clone(&self.engine))
            .handle(
                DeleteLookupInput {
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
    /// answers names a query whose RESULTS a table can be filled from.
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

/// The whole message a header naming `column` outside the class a column name is drawn from
/// earns.
///
/// `LookupColumnName`'s `@length(min: 1, max: 128)` and `^[a-z_][a-z0-9_]*$`
/// (`smithy_query(query="shape",shape="LookupColumnList")`) is what the column has to be, and
/// the refusal states that class rather than the one character that broke it.
fn outside_the_column_class(column: &str) -> String {
    format!(
        "body's header record names the column {column:?}, which is not a column name of at \
         most {MAX_LOOKUP_COLUMN_NAME} lowercase letters, digits and underscores, not starting \
         with a digit."
    )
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

/// The whole message a refused create carries, so a row can assert the wording as well as the
/// code.
fn create_refusal_message(case: &str, error: &CreateLookupError) -> String {
    match error {
        Scaffolded::Modeled(CreateLookupErrorModeled::ValidationException(failure)) => {
            failure.message.clone()
        }
        Scaffolded::Modeled(CreateLookupErrorModeled::ConflictException(failure)) => {
            failure.message.clone()
        }
        other => panic!("case {case:?}: expected a refusal carrying a message, got {other:?}"),
    }
}

/// The id a create minted, read off the ARN it answered, which is where the model's own
/// example puts it: the `lookup` resource type, the table's name, then the id.
fn minted_id(case: &str, name: &str, arn: &str) -> String {
    let id = arn.rsplit('/').next().unwrap_or_default().to_string();
    assert!(
        arn.contains(&format!(":{REGION}:")),
        "case {case:?}: the ARN carries the region the request was signed for, got {arn:?}"
    );
    assert!(
        arn.contains(&format!("{LOOKUP_ARN_RESOURCE_TYPE}/{name}/{id}")),
        "case {case:?}: the ARN names the resource type, the table's name and its id, got \
         {arn:?}"
    );
    assert_eq!(
        id.chars().count(),
        LOOKUP_IDENTIFIER_LENGTH,
        "case {case:?}: a lookupId is {LOOKUP_IDENTIFIER_LENGTH} characters, got {id:?}"
    );
    assert!(
        id.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
        "case {case:?}: a lookupId is lowercase letters and digits, got {id:?}"
    );
    id
}

#[tokio::test]
async fn csv_content_names_the_columns_and_the_rows_a_read_reports() {
    let omni = Omni::new();
    // Rows differ along what the rule generalises over: how many columns and data records the
    // content carries, the CSV forms a field can take (quoted, carrying the delimiter, a
    // newline, an escaped quote, an empty value), the line terminator, and a column name at
    // the longest the class admits.
    let longest_column = "c".repeat(MAX_LOOKUP_COLUMN_NAME);
    for (case, name, body) in [
        ("a header alone", "regions", "region\n".to_string()),
        (
            "one column and one record",
            "one_region",
            "region\nus-east-1\n".to_string(),
        ),
        (
            "several columns and records",
            "team_tiers",
            "region,team,tier\nus-east-1,core,1\neu-west-1,search,2\n".to_string(),
        ),
        (
            "no trailing newline",
            "unterminated",
            "region,team\nus-east-1,core".to_string(),
        ),
        (
            "CRLF terminators",
            "crlf_rows",
            "region,team\r\nus-east-1,core\r\n".to_string(),
        ),
        (
            "a quoted field carrying the delimiter and a newline",
            "quoted_rows",
            "region,note\nus-east-1,\"core, search\"\neu-west-1,\"two\nlines \"\"quoted\"\"\"\n"
                .to_string(),
        ),
        (
            "an empty field",
            "sparse_rows",
            "region,team\nus-east-1,\n".to_string(),
        ),
        (
            "a column name at the longest the class admits",
            "wide_name",
            format!("{longest_column}\nvalue\n"),
        ),
    ] {
        let created = omni
            .create_lookup(&CreateLookupInput {
                description: Some(format!("the {case} table")),
                ..create_input(name, &body)
            })
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: expected a create, got {error:?}"));
        let identifier = minted_id(case, name, &created.arn);

        // The metadata a read reports is DERIVED from the content, so the expectation is read
        // from that content rather than restated row by row.
        let content = read_lookup_body(&body)
            .unwrap_or_else(|reason| panic!("case {case:?}: the body is content, got {reason:?}"));
        let read = omni
            .get_lookup(&identifier)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: expected a read, got {error:?}"));
        assert_eq!(
            read.name, name,
            "case {case:?}: expected the name the create carried, got {:?}",
            read.name
        );
        assert_eq!(
            read.arn, created.arn,
            "case {case:?}: the read reports the ARN the create answered, got {:?}",
            read.arn
        );
        assert_eq!(
            read.columns, content.columns,
            "case {case:?}: expected columns {:?}, got {:?}",
            content.columns, read.columns
        );
        assert_eq!(
            read.row_count, content.row_count,
            "case {case:?}: expected {} data rows, got {}",
            content.row_count, read.row_count
        );
        assert_eq!(
            read.size_bytes,
            i64::try_from(body.len()).expect("a body shorter than i64::MAX"),
            "case {case:?}: expected the content's own byte count, got {}",
            read.size_bytes
        );
        assert_eq!(
            read.description.as_deref(),
            Some(format!("the {case} table").as_str()),
            "case {case:?}: expected the description the create carried, got {:?}",
            read.description
        );
        assert_eq!(
            read.kms_key_arn, None,
            "case {case:?}: no key was named, so none is reported, got {:?}",
            read.kms_key_arn
        );
        assert_eq!(
            read.created_at, created.created_at,
            "case {case:?}: the read reports the instant the create answered, got {:?}",
            read.created_at
        );
        assert_eq!(
            read.updated_at, created.created_at,
            "case {case:?}: nothing has written the content since, got {:?}",
            read.updated_at
        );

        // The content comes back exactly as it was written: a cell's text is the table's data.
        let data = omni
            .get_lookup_data(&identifier)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: expected the content, got {error:?}"));
        assert_eq!(
            data.rows, body,
            "case {case:?}: expected the content verbatim, got {:?}",
            data.rows
        );
    }
}

#[tokio::test]
async fn an_empty_description_is_the_same_as_naming_none() {
    let omni = Omni::new();
    let created = omni
        .create_lookup(&CreateLookupInput {
            description: Some(String::new()),
            ..create_input("no_description", "region\nus-east-1\n")
        })
        .await
        .expect("a create carrying an empty description");
    let read = omni
        .get_lookup(&minted_id(
            "an empty description",
            "no_description",
            &created.arn,
        ))
        .await
        .expect("the created table reads back");
    assert_eq!(
        read.description, None,
        "an empty string is equivalent to omitting the field, got {:?}",
        read.description
    );
}

#[tokio::test]
async fn content_that_describes_no_table_is_refused_and_persists_nothing() {
    let omni = Omni::new();
    // Rows differ along WHY the content describes no table, which is what the reading
    // generalises over: a record that disagrees with the header, a header naming nothing, a
    // column named twice, and a column outside the class a column name is drawn from — one
    // row per boundary of that class.
    for (case, body, expected) in [
        (
            "a record shorter than the header",
            "region,team\nus-east-1\n".to_string(),
            "body record at line 2 carries 1 fields but the header record names 2.".to_string(),
        ),
        (
            "a record longer than the header",
            "region\nus-east-1,core\n".to_string(),
            "body record at line 2 carries 2 fields but the header record names 1.".to_string(),
        ),
        (
            "a header naming no column",
            "\n".to_string(),
            LOOKUP_BODY_HEADER_REQUIRED.to_string(),
        ),
        (
            "a column named twice",
            "region,region\nus-east-1,eu-west-1\n".to_string(),
            "body's header record names the column \"region\" more than once.".to_string(),
        ),
        (
            "a column starting with a digit",
            "1region\nus-east-1\n".to_string(),
            outside_the_column_class("1region"),
        ),
        (
            "a column carrying an uppercase letter",
            "Region\nus-east-1\n".to_string(),
            outside_the_column_class("Region"),
        ),
        (
            "a column carrying a hyphen",
            "region-id\nus-east-1\n".to_string(),
            outside_the_column_class("region-id"),
        ),
        (
            "a column one character longer than the class admits",
            format!("{}\nvalue\n", "c".repeat(MAX_LOOKUP_COLUMN_NAME + 1)),
            outside_the_column_class(&"c".repeat(MAX_LOOKUP_COLUMN_NAME + 1)),
        ),
    ] {
        let result = omni
            .create_lookup(&create_input("refused_table", &body))
            .await;
        let message =
            create_refusal_message(case, refused(case, &result, 400, "ValidationException"));
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
    // Nothing was persisted for any of them: the name every refused create asked for is still
    // free.
    omni.create_lookup(&create_input("refused_table", "region\nus-east-1\n"))
        .await
        .expect("a refused create persists nothing, so the name it asked for is free");
}

#[tokio::test]
async fn exactly_one_content_source_is_required() {
    let omni = Omni::new();
    // The rule is about the REQUEST, so the rows are the two ways it can be broken.
    for (case, body, query_id) in [
        ("neither source", None, None),
        (
            "both sources",
            Some("region\nus-east-1\n".to_string()),
            Some("a-query".to_string()),
        ),
    ] {
        let result = omni
            .create_lookup(&CreateLookupInput {
                body,
                query_id,
                ..create_input("sourceless", "unused\n")
            })
            .await;
        let message =
            create_refusal_message(case, refused(case, &result, 400, "ValidationException"));
        assert_eq!(
            message, LOOKUP_SOURCE_REQUIRED,
            "case {case:?}: expected {LOOKUP_SOURCE_REQUIRED:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_table_filled_from_a_query_holds_what_that_query_projected() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session starts");
    let query_id = omni
        .start_query(&session, QUERY)
        .await
        .expect("a bounded query over the account's datastore is submitted");

    let created = omni
        .create_lookup(&CreateLookupInput {
            body: None,
            query_id: Some(query_id.clone()),
            ..create_input("from_a_query", "unused\n")
        })
        .await
        .expect("a table filled from the caller's own completed query");
    let identifier = minted_id("a query source", "from_a_query", &created.arn);
    let read = omni
        .get_lookup(&identifier)
        .await
        .expect("the created table reads back");
    // The columns are the ones the statement projected, in the order it projected them, and
    // the rows are the ones it answered over the telemetry the account held.
    assert_eq!(
        read.columns,
        vec!["region".to_string(), "team".to_string()],
        "expected the query's own projection, got {:?}",
        read.columns
    );
    assert_eq!(
        read.row_count, 0,
        "the account's datastore holds no record, so the query projected no row, got {}",
        read.row_count
    );
    let data = omni
        .get_lookup_data(&identifier)
        .await
        .expect("the content reads back");
    assert_eq!(
        data.rows, "region,team\n",
        "expected a header record naming the projected columns, got {:?}",
        data.rows
    );

    // An id this caller submitted no query under fills no table, and this operation models no
    // miss of its own, so it is the parameter refusal.
    let result = omni
        .create_lookup(&CreateLookupInput {
            body: None,
            query_id: Some("00000000-0000-4000-8000-000000000000".to_string()),
            ..create_input("from_no_query", "unused\n")
        })
        .await;
    refused(
        "a query nobody submitted",
        &result,
        400,
        "ValidationException",
    );
}

#[tokio::test]
async fn a_lookup_name_is_taken_until_the_table_is_deleted() {
    let omni = Omni::new();
    const NAME: &str = "taken_name";
    let first = omni
        .create_lookup(&create_input(NAME, "region\nus-east-1\n"))
        .await
        .expect("the first create under the name");
    let identifier = minted_id("the first create", NAME, &first.arn);

    // A second table under a live name conflicts with it rather than replacing it — whatever
    // content the second create carries.
    for (case, body) in [
        ("the same content", "region\nus-east-1\n"),
        ("different content", "region,team\neu-west-1,search\n"),
    ] {
        let result = omni.create_lookup(&create_input(NAME, body)).await;
        let message =
            create_refusal_message(case, refused(case, &result, 409, "ConflictException"));
        assert_eq!(
            message,
            lookup_already_exists_message(NAME),
            "case {case:?}: expected {:?}, got {message:?}",
            lookup_already_exists_message(NAME)
        );
    }
    // The first table is untouched by the refusals.
    let read = omni
        .get_lookup(&identifier)
        .await
        .expect("the first table is still there");
    assert_eq!(
        read.columns,
        vec!["region".to_string()],
        "the refused creates left the first table as it was, got {:?}",
        read.columns
    );

    // Deleting it releases the name, so a create under that name is admitted again — and it
    // is a NEW table, under an id of its own.
    omni.delete_lookup(&identifier)
        .await
        .expect("the table is deleted");
    let gone = omni.get_lookup(&identifier).await;
    refused("a deleted table", &gone, 404, "ResourceNotFoundException");
    let second = omni
        .create_lookup(&create_input(NAME, "region,team\neu-west-1,search\n"))
        .await
        .expect("the name is free once the table is deleted");
    let reborn = minted_id("the create after the delete", NAME, &second.arn);
    assert_ne!(
        reborn, identifier,
        "a table created under a released name is a new table, got {reborn:?}"
    );
    let read = omni
        .get_lookup(&reborn)
        .await
        .expect("the second table reads back");
    assert_eq!(
        read.columns,
        vec!["region".to_string(), "team".to_string()],
        "expected the second table's own columns, got {:?}",
        read.columns
    );
}

#[tokio::test]
async fn a_retry_under_one_client_token_answers_the_table_it_created() {
    let omni = Omni::new();
    let input = CreateLookupInput {
        client_token: Some("one-token".to_string()),
        ..create_input("retried", "region\nus-east-1\n")
    };
    let first = omni.create_lookup(&input).await.expect("the first create");
    let identifier = minted_id("the first create", "retried", &first.arn);

    // "Retrying with the same token returns the original lookup table instead of creating a
    // duplicate" — including a retry that asks for a different name, since the token names
    // the table the first attempt created.
    for (case, retried) in [
        ("the same request", input.clone()),
        (
            "a retry under another name",
            CreateLookupInput {
                name: "retried_elsewhere".to_string(),
                ..input.clone()
            },
        ),
    ] {
        let replayed = omni
            .create_lookup(&retried)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: expected a replay, got {error:?}"));
        assert_eq!(
            replayed.arn, first.arn,
            "case {case:?}: expected the original table's ARN, got {:?}",
            replayed.arn
        );
        assert_eq!(
            replayed.created_at, first.created_at,
            "case {case:?}: expected the original creation instant, got {:?}",
            replayed.created_at
        );
    }
    // No second table was minted: the name the retry asked for is still free.
    omni.create_lookup(&create_input(
        "retried_elsewhere",
        "region\nus-east-1\n",
    ))
    .await
    .expect("a replayed retry minted nothing under the name it asked for");

    // Once the table is gone the token names nothing to replay, so the same token creates
    // again rather than reporting a table that is not there.
    omni.delete_lookup(&identifier)
        .await
        .expect("the table is deleted");
    let after = omni
        .create_lookup(&input)
        .await
        .expect("the token names no table once it is deleted");
    assert_ne!(
        after.arn, first.arn,
        "expected a new table, got the deleted one's ARN {:?}",
        after.arn
    );
}

#[tokio::test]
async fn a_listing_reports_every_table_in_creation_order_without_its_content() {
    let omni = Omni::new();
    // Rows differ along the content each table holds, so the summary each one reports is
    // derived from its own content rather than from the listing.
    let tables = [
        ("first_table", "region\nus-east-1\n"),
        ("second_table", "region,team\neu-west-1,search\nap-south-1,core\n"),
        ("third_table", "region,team,tier\nus-east-2,core,1\n"),
    ];
    let mut created = Vec::new();
    for (name, body) in tables {
        created.push(
            omni.create_lookup(&create_input(name, body))
                .await
                .unwrap_or_else(|error| panic!("case {name:?}: expected a create, got {error:?}")),
        );
    }

    let listed = omni
        .list_lookups(ListLookupsInput::default())
        .await
        .expect("a listing of the account's tables");
    assert_eq!(
        listed.next_token, None,
        "every table fits one page, so no cursor is handed back, got {:?}",
        listed.next_token
    );
    assert_eq!(
        listed.items.len(),
        tables.len(),
        "expected {} summaries, got {}",
        tables.len(),
        listed.items.len()
    );
    for (index, ((name, body), summary)) in tables.iter().zip(&listed.items).enumerate() {
        let content = read_lookup_body(body).expect("the body is content");
        assert_eq!(
            summary.name, *name,
            "case {index}: the listing is in creation order, got {:?}",
            summary.name
        );
        assert_eq!(
            summary.arn, created[index].arn,
            "case {index}: expected the ARN the create answered, got {:?}",
            summary.arn
        );
        assert_eq!(
            summary.columns, content.columns,
            "case {index}: expected columns {:?}, got {:?}",
            content.columns, summary.columns
        );
        assert_eq!(
            summary.row_count, content.row_count,
            "case {index}: expected {} data rows, got {}",
            content.row_count, summary.row_count
        );
        assert_eq!(
            summary.size_bytes,
            i64::try_from(body.len()).expect("a body shorter than i64::MAX"),
            "case {index}: expected the content's own byte count, got {}",
            summary.size_bytes
        );
    }

    // A page bounded by `maxResults` carries a cursor that resumes where it stopped, and the
    // pages together are the whole listing in the same order.
    let mut walked: Vec<String> = Vec::new();
    let mut next_token = None;
    loop {
        let page = omni
            .list_lookups(ListLookupsInput {
                max_results: Some(2),
                next_token: next_token.clone(),
            })
            .await
            .expect("a bounded page");
        assert!(
            page.items.len() <= 2,
            "a page carries at most the bound the request asked for, got {}",
            page.items.len()
        );
        walked.extend(page.items.iter().map(|summary| summary.name.clone()));
        next_token = page.next_token;
        if next_token.is_none() {
            break;
        }
    }
    let expected: Vec<String> = tables
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect();
    assert_eq!(
        walked, expected,
        "expected the whole listing across pages, got {walked:?}"
    );

    // A cursor this service did not mint names no resume point.
    let refused_token = omni
        .list_lookups(ListLookupsInput {
            max_results: None,
            next_token: Some("not-a-token".to_string()),
        })
        .await;
    let error = refused("a foreign token", &refused_token, 400, "ValidationException");
    match error {
        Scaffolded::Modeled(ListLookupsErrorModeled::ValidationException(failure)) => {
            assert_eq!(
                failure.message, INVALID_NEXT_TOKEN_MESSAGE,
                "a foreign token: expected {INVALID_NEXT_TOKEN_MESSAGE:?}, got {:?}",
                failure.message
            );
        }
        other => panic!("a foreign token: expected the token refusal, got {other:?}"),
    }

    // A deleted table leaves the listing with it.
    let identifier = minted_id("the first create", "first_table", &created[0].arn);
    omni.delete_lookup(&identifier)
        .await
        .expect("the table is deleted");
    let listed = omni
        .list_lookups(ListLookupsInput::default())
        .await
        .expect("a listing after the delete");
    assert_eq!(
        listed
            .items
            .iter()
            .map(|summary| summary.name.clone())
            .collect::<Vec<String>>(),
        vec!["second_table".to_string(), "third_table".to_string()],
        "expected the deleted table to be gone from the listing, got {:?}",
        listed.items
    );
}

#[tokio::test]
async fn an_id_the_store_holds_nothing_under_resolves_to_nothing() {
    let omni = Omni::new();
    // The id is well formed — `LookupIdentifier` fixes 25 characters — so what is being
    // asserted is the miss, not the shape constraint the front door already checks.
    let absent = "a".repeat(LOOKUP_IDENTIFIER_LENGTH);
    let expected = lookup_not_found_message(&absent);

    let read = omni.get_lookup(&absent).await;
    match refused("a read", &read, 404, "ResourceNotFoundException") {
        Scaffolded::Modeled(GetLookupErrorModeled::ResourceNotFoundException(failure)) => {
            assert_eq!(
                failure.message, expected,
                "a read: expected {expected:?}, got {:?}",
                failure.message
            );
        }
        other => panic!("a read: expected the miss, got {other:?}"),
    }

    let data = omni.get_lookup_data(&absent).await;
    match refused("a content read", &data, 404, "ResourceNotFoundException") {
        Scaffolded::Modeled(GetLookupDataErrorModeled::ResourceNotFoundException(failure)) => {
            assert_eq!(
                failure.message, expected,
                "a content read: expected {expected:?}, got {:?}",
                failure.message
            );
        }
        other => panic!("a content read: expected the miss, got {other:?}"),
    }

    let deleted = omni.delete_lookup(&absent).await;
    match refused("a delete", &deleted, 404, "ResourceNotFoundException") {
        Scaffolded::Modeled(DeleteLookupErrorModeled::ResourceNotFoundException(failure)) => {
            assert_eq!(
                failure.message, expected,
                "a delete: expected {expected:?}, got {:?}",
                failure.message
            );
        }
        other => panic!("a delete: expected the miss, got {other:?}"),
    }
}
