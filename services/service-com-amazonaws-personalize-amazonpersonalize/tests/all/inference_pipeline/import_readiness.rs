// SPDX-License-Identifier: CC0-1.0

//! A bulk import is ACCEPTED and then RUN, and every create resting on the records it
//! reads waits for it.
//!
//! `CreateDatasetImportJob` answers with the job's ARN while the import is still
//! outstanding — "Importing takes time. You must wait until the status shows as ACTIVE
//! before training a model using the dataset"
//! (`smithy_query(query="doc", shape="CreateDatasetImportJob")`) — so the job reports the
//! documented transient statuses (`CREATE PENDING > CREATE IN_PROGRESS`) until the clock
//! makes its terminal status due, and only a job that reached `ACTIVE` counts as records
//! its dataset group holds. Everything the service admits only for a group holding
//! records — `CreateSolution`, which is fitted to them, and `CreateFilter`, which selects
//! what a recommendation drawn from them may return — is therefore refused with the
//! service's fixed readiness sentence until that instant, and accepted after it.
//!
//! The rows span what the rule generalises over: WHICH create rests on the records, WHICH
//! dataset type the import filled (the precondition counts a completed import into any of
//! the group's datasets), and WHETHER the data the job was pointed at was really there —
//! so the recorded case (a solution refused for a group whose Interactions dataset has no
//! import at all) is one row among them.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use super::{
    avro_schema, error_code, error_message, interactions_fixture, items_fixture, DatasetFixture,
    Pipeline, BUCKET, CATALOG_ITEMS, CLIENT_ERROR_STATUS, TRANSIENT_STATUSES,
};

/// The whole sentence Amazon Personalize refuses such a create with. Fixed text with no
/// variable part: it names neither the group, nor the operation, nor the datasets the
/// group holds.
///
/// Written out here rather than read from the handler's own constant, so a test asserting
/// the emulator's own string cannot pass itself.
const RECORDS_REQUIRED_MESSAGE: &str = "Dataset group must contain an INTERACTIONS dataset \
     with successfully completed dataset import job or EVENT_INTERACTIONS";

/// The error code that refusal carries, and the status its class is answered with
/// (`InvalidInputException`, httpError 400, from
/// `smithy_query(query="operation", operation="CreateSolution,CreateFilter")`).
const INVALID_INPUT: &str = "InvalidInputException";

/// The `USER_PERSONALIZATION` recipe a solution is created with here. Source: the catalog
/// `recipeArn` is resolved against, as the parent suite names it.
const RECIPE: &str = "arn:aws:personalize:::recipe/aws-user-personalization";

/// A filter expression over the item records a recommendation may return, in the grammar
/// `CreateFilter$filterExpression` documents.
const FILTER_EXPRESSION: &str = "EXCLUDE ItemID WHERE Items.GENRE IN (\"Comedy\")";

/// How long a case waits for an import to settle before calling it stuck. Far above the
/// emulator's own import span, so a loaded machine does not fail the suite.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// How often it looks again while waiting for that CONDITION.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The create whose admission rests on the group's imported records.
#[derive(Debug, Clone, Copy)]
enum Dependent {
    /// `CreateSolution`: "the dataset group that provides the training data".
    Solution,
    /// `CreateFilter`: the selection applied to recommendations drawn from them.
    Filter,
}

impl Dependent {
    /// The operation this create calls.
    fn operation(self) -> &'static str {
        match self {
            Dependent::Solution => "CreateSolution",
            Dependent::Filter => "CreateFilter",
        }
    }

    /// Its request for the resource `name` in `group`.
    fn request(self, name: &str, group: &str) -> Value {
        match self {
            Dependent::Solution => json!({
                "name": name,
                "datasetGroupArn": group,
                "recipeArn": RECIPE,
            }),
            Dependent::Filter => json!({
                "name": name,
                "datasetGroupArn": group,
                "filterExpression": FILTER_EXPRESSION,
            }),
        }
    }

    /// The output member carrying the ARN the create answers with.
    fn arn_member(self) -> &'static str {
        match self {
            Dependent::Solution => "solutionArn",
            Dependent::Filter => "filterArn",
        }
    }

    /// The read that proves the create is backed by state: `(operation, ARN member,
    /// resource member)`.
    fn reader(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Dependent::Solution => ("DescribeSolution", "solutionArn", "solution"),
            Dependent::Filter => ("DescribeFilter", "filterArn", "filter"),
        }
    }
}

/// One row: the dataset the import fills, the create resting on it, and whether the data
/// the job is pointed at is really there.
struct Row {
    case: &'static str,
    suffix: &'static str,
    fixture: DatasetFixture,
    dependent: Dependent,
    /// `false` for a job pointed at an object that does not exist: such a job settles in
    /// `CREATE FAILED` and imports nothing, so its group never holds imported records.
    data_present: bool,
}

/// Create a schema and a dataset for `fixture` in `group`, and return the dataset's ARN.
/// No import: the dataset is empty, which is the state the precondition is about.
async fn empty_dataset(
    emulator: &Pipeline,
    case: &str,
    suffix: &str,
    group: &str,
    fixture: &DatasetFixture,
) -> String {
    let schema = emulator
        .control_ok(
            "CreateSchema",
            &json!({
                "name": format!("{}-{suffix}", fixture.dataset_type),
                "schema": avro_schema(fixture.dataset_type, fixture.columns),
            }),
            case,
        )
        .await["schemaArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a schemaArn"))
        .to_string();
    emulator
        .control_ok(
            "CreateDataset",
            &json!({
                "name": format!("{}-{suffix}", fixture.dataset_type),
                "datasetGroupArn": group,
                "datasetType": fixture.dataset_type,
                "schemaArn": schema,
            }),
            case,
        )
        .await["datasetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a datasetArn"))
        .to_string()
}

/// `DescribeDatasetImportJob` once, without waiting: the read a client issues straight
/// after the submission.
async fn read_job(emulator: &Pipeline, job: &str, case: &str) -> Value {
    emulator
        .describe_once(
            "DescribeDatasetImportJob",
            "datasetImportJobArn",
            "datasetImportJob",
            job,
            case,
        )
        .await
}

/// Look again until the import job leaves the transient statuses, and report the status it
/// settled in. The wait is on that CONDITION, bounded by [`SETTLE_DEADLINE`].
async fn settled_status(emulator: &Pipeline, job: &str, case: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = read_job(emulator, job, case).await["status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if !reported.is_empty() && !TRANSIENT_STATUSES.contains(&reported.as_str()) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the import job never left {reported:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Move the instant the clock owes the import job `job` its terminal status to `due`.
///
/// The one member of the stored record the job's status is derived from, reached through
/// this service's own store seam — the same way the parent suite puts a campaign's
/// deployment back into the state a client sees while work is outstanding.
fn set_import_due(emulator: &Pipeline, job: &str, due: SystemTime, case: &str) {
    let store =
        service_com_amazonaws_personalize_amazonpersonalize::state::service_state(&*emulator.engine)
            .unwrap_or_else(|| panic!("case {case:?}: expected the engine to carry the store"));
    let mut store = store.lock();
    let record = store
        .dataset_import_jobs
        .get_mut(job)
        .unwrap_or_else(|| panic!("case {case:?}: expected the store to hold {job}"));
    record.active_at = due;
}

/// Assert `dependent` is refused for `group` with the readiness sentence.
async fn assert_refused(
    emulator: &Pipeline,
    row: &Row,
    name: &str,
    group: &str,
    when: &str,
) {
    let (status, body) = emulator
        .control(row.dependent.operation(), &row.dependent.request(name, group))
        .await;
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case {:?} ({when}): expected {} to be refused with {CLIENT_ERROR_STATUS}, got {status} \
         {body}",
        row.case,
        row.dependent.operation()
    );
    assert_eq!(
        error_code(&body),
        INVALID_INPUT,
        "case {:?} ({when}): expected {INVALID_INPUT}, got {body}",
        row.case
    );
    assert_eq!(
        error_message(&body),
        RECORDS_REQUIRED_MESSAGE,
        "case {:?} ({when}): expected the readiness sentence, got {body}",
        row.case
    );
}

/// The rows: each create that rests on the records, each dataset type an import can fill
/// them from, and an import whose data was not there at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a solution over an interactions import",
            suffix: "ready-solution",
            fixture: interactions_fixture(CATALOG_ITEMS),
            dependent: Dependent::Solution,
            data_present: true,
        },
        Row {
            case: "a filter over an interactions import",
            suffix: "ready-filter",
            fixture: interactions_fixture(CATALOG_ITEMS),
            dependent: Dependent::Filter,
            data_present: true,
        },
        Row {
            case: "a solution over an items import",
            suffix: "ready-items",
            fixture: items_fixture(CATALOG_ITEMS),
            dependent: Dependent::Solution,
            data_present: true,
        },
        Row {
            case: "a solution over an import that read nothing",
            suffix: "failed-solution",
            fixture: interactions_fixture(CATALOG_ITEMS),
            dependent: Dependent::Solution,
            data_present: false,
        },
        Row {
            case: "a filter over an import that read nothing",
            suffix: "failed-filter",
            fixture: interactions_fixture(CATALOG_ITEMS),
            dependent: Dependent::Filter,
            data_present: false,
        },
    ]
}

/// A submitted import is OUTSTANDING: its first read reports a documented transient
/// status, the creates resting on its records stay refused with the readiness sentence
/// while it is, and each of them is admitted only once the job has settled in `ACTIVE`.
#[tokio::test]
async fn a_submitted_import_is_outstanding_until_the_clock_makes_it_active() {
    for row in rows() {
        let emulator = Pipeline::new();
        let case = row.case;
        let suffix = row.suffix;
        let group = emulator.active_group(case, suffix).await;
        let dataset = empty_dataset(&emulator, case, suffix, &group, &row.fixture).await;

        // 1. No import at all: the group holds no records, so the create is refused.
        assert_refused(
            &emulator,
            &row,
            &format!("before-{suffix}"),
            &group,
            "before any import",
        )
        .await;

        // 2. The submission. The object is uploaded either way, so the bucket exists for
        //    the row whose job is pointed at a key nothing was written to.
        let key = format!("{suffix}/{}.csv", row.fixture.dataset_type);
        emulator.upload(&key, &row.fixture.csv).await;
        let location = if row.data_present {
            format!("s3://{BUCKET}/{key}")
        } else {
            format!("s3://{BUCKET}/{suffix}/absent.csv")
        };
        let job = emulator
            .start_import(case, suffix, &dataset, &location, None)
            .await;

        // 3. The FIRST read after the submission reports a status the import has not
        //    settled in: the submission was accepted, the import runs after it.
        let described = read_job(&emulator, &job, case).await;
        let first = described["status"].as_str().unwrap_or("").to_string();
        assert!(
            TRANSIENT_STATUSES.contains(&first.as_str()),
            "case {case:?}: the first DescribeDatasetImportJob after the submission must report \
             one of {TRANSIENT_STATUSES:?}, got {described}"
        );
        assert!(
            described["failureReason"].is_null(),
            "case {case:?}: an outstanding import reports no failureReason yet, got {described}"
        );

        // 4. While it is outstanding, the create resting on its records is refused — the
        //    due instant is held open through the store seam, so the assertion rests on
        //    the job's state rather than on how fast this host runs.
        set_import_due(
            &emulator,
            &job,
            SystemTime::now() + Duration::from_secs(600),
            case,
        );
        let held = read_job(&emulator, &job, case).await;
        assert!(
            TRANSIENT_STATUSES.contains(&held["status"].as_str().unwrap_or("")),
            "case {case:?}: a job whose completion is not due reports a transient status, got \
             {held}"
        );
        assert_refused(
            &emulator,
            &row,
            &format!("outstanding-{suffix}"),
            &group,
            "while the import is outstanding",
        )
        .await;

        // 5. Due now: the job settles, and what it settled in decides the create.
        set_import_due(&emulator, &job, SystemTime::now(), case);
        let settled = settled_status(&emulator, &job, case).await;
        let expected = if row.data_present {
            "ACTIVE"
        } else {
            "CREATE FAILED"
        };
        assert_eq!(
            settled, expected,
            "case {case:?}: expected the import to settle in {expected:?}, got {settled:?}"
        );

        let name = format!("after-{suffix}");
        if !row.data_present {
            // An import that read nothing imported nothing, so the precondition is still
            // unmet and the sentence is unchanged.
            assert_refused(
                &emulator,
                &row,
                &name,
                &group,
                "after an import that read nothing",
            )
            .await;
            continue;
        }

        let answered = emulator
            .control_ok(
                row.dependent.operation(),
                &row.dependent.request(&name, &group),
                case,
            )
            .await;
        let arn = answered[row.dependent.arn_member()]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {} to answer an {}, got {answered}",
                    row.dependent.operation(),
                    row.dependent.arn_member()
                )
            })
            .to_string();

        // The create is backed by state: the resource reads back under the ARN it
        // answered, carrying the name and the group the request named.
        let (operation, arn_member, resource_member) = row.dependent.reader();
        let read = emulator
            .describe_once(operation, arn_member, resource_member, &arn, case)
            .await;
        assert_eq!(
            read["name"].as_str(),
            Some(name.as_str()),
            "case {case:?}: expected {operation} to report the name the create was asked for, \
             got {read}"
        );
        assert_eq!(
            read["datasetGroupArn"].as_str(),
            Some(group.as_str()),
            "case {case:?}: expected {operation} to report the group the create named, got {read}"
        );
    }
}
