// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a business-rule refusal of a create carries, end to end over HTTP through
//! the router this service mounts.
//!
//! The rule every case here asserts: a configuration the service cannot provision is refused
//! with HTTP 400 `ValidationException` carrying the service's OWN sentence for the rule it
//! broke — one sentence per rule, naming only what the request carried (the value, the
//! environment class, the folders, the release) and never the build's own catalog of
//! accepted values — and leaves no environment behind, so a read of the name still answers
//! `ResourceNotFoundException`. A configuration inside every rule is accepted and stored.
//!
//! Every expected sentence below is written out LITERALLY rather than taken from the
//! service's own message helpers: the fixed text is the contract a client matches on, so a
//! test that asked the service for it would assert nothing about the wording. Only the value
//! CATALOGS (the releases the service has retired, the release teams need) are read from the
//! service, because they are values rather than wording.
//!
//! The rows differ along what each rule generalises over: which release is refused and
//! whether the service never ran it or has retired it, which class is outside the published
//! set, which unit is counted and whether the count is under a floor, over a ceiling or the
//! only count its class accepts, which side of a sizing pair is the greater, in which
//! direction two DAG folders contain one another, and how a team configuration misses the
//! prerequisites teams have.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_mwaa_amazonmwaa::state;

/// A signed-looking request header so the router resolves this service by its SigV4
/// credential scope, as an SDK request does. Signature verification is off in this harness.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTEST/20260101/us-east-1/airflow/aws4_request, \
     SignedHeaders=host, Signature=0000";

/// The canonical emulator account id every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The name of the bucket every fixture's DAG code lives in.
const BUCKET_NAME: &str = "my-airflow-bucket-unique-name";

/// A second bucket, so a row can put a team's DAG code somewhere else entirely.
const OTHER_BUCKET_NAME: &str = "my-other-airflow-bucket";

/// The environment's own DAG folder in every fixture that does not name its own.
const DAG_PATH: &str = "dags";

/// The `S3BucketArn` of a bucket, which carries the bucket name as its whole resource
/// field.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// One HTTP answer, reduced to what these tests assert on.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code, which restJson1 carries in `__type`.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator, assembled as the router assembles it: one shared engine, one service.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_mwaa_amazonmwaa::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serialisable body"))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "api.airflow.us-east-1.amazonaws.com")
            .header("authorization", AUTHORIZATION)
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body().to_vec();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "expected a JSON body, got {error}: {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        Answer { status, body }
    }

    /// A create carrying the required members plus the row's own members, which override
    /// them.
    async fn create(&self, name: &str, extra: &Value) -> Answer {
        let mut body = json!({
            "ExecutionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/{name}-execution"),
            "SourceBucketArn": bucket_arn(BUCKET_NAME),
            "DagS3Path": DAG_PATH,
            "NetworkConfiguration": {
                "SubnetIds": ["subnet-aaa111", "subnet-bbb222"],
                "SecurityGroupIds": ["sg-111"],
            },
        });
        let target = body.as_object_mut().expect("an object body");
        for (member, value) in extra.as_object().expect("an object of extra members") {
            target.insert(member.clone(), value.clone());
        }
        self.send("PUT", &format!("/environments/{name}"), Some(body))
            .await
    }

    async fn get(&self, name: &str) -> Answer {
        self.send("GET", &format!("/environments/{name}"), None).await
    }
}

/// What a row expects of its create.
enum Expected {
    /// Refused with HTTP 400 `ValidationException` carrying exactly this sentence.
    Refused(String),
    /// Inside every rule, so the environment is created.
    Accepted,
}

/// One create: the members it carries beyond the required ones, and what it expects.
struct Row {
    label: String,
    extra: Value,
    expected: Expected,
}

fn refused(label: impl Into<String>, extra: Value, message: impl Into<String>) -> Row {
    Row {
        label: label.into(),
        extra,
        expected: Expected::Refused(message.into()),
    }
}

fn accepted(label: impl Into<String>, extra: Value) -> Row {
    Row {
        label: label.into(),
        extra,
        expected: Expected::Accepted,
    }
}

/// An `IdentityCenterConfiguration` that names an instance, which is what a team
/// configuration needs.
fn identity_center() -> Value {
    json!({
        "StartUrl": "https://d-0123456789.awsapps.com/start",
        "IdentityStoreId": "d-0123456789",
    })
}

/// A `TeamMap` of one team, with the Amazon S3 location of that team's DAG code.
fn team_map(team: &str, bucket: &str, path: &str) -> Value {
    json!({team: {"SourceBucketArn": bucket_arn(bucket), "DagS3Path": path}})
}

/// Run every row through `CreateEnvironment`: a refused row is a 400 carrying exactly the
/// sentence it expects and stores nothing, an accepted one is stored and read back.
async fn assert_rows(table: &str, rows: Vec<Row>) {
    let harness = Harness::new();
    for (index, row) in rows.iter().enumerate() {
        // `EnvironmentName` is `^[a-zA-Z][0-9a-zA-Z-_]*$`, so a row's environment is named
        // from its table and index rather than from values that carry dots and slashes.
        let name = format!("{table}Row{index:02}");
        let case = format!("{} {}", row.label, row.extra);
        let answer = harness.create(&name, &row.extra).await;
        match &row.expected {
            Expected::Refused(message) => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_code(),
                    "ValidationException",
                    "case {case:?}: expected a ValidationException, got {}",
                    answer.body
                );
                assert_eq!(
                    answer.message(),
                    *message,
                    "case {case:?}: expected the refusal {message:?}, got {:?}",
                    answer.message()
                );
                let read = harness.get(&name).await;
                assert_eq!(
                    read.status, 404,
                    "case {case:?}: a refused create must leave no environment behind, got {} {}",
                    read.status, read.body
                );
                assert_eq!(
                    read.error_code(),
                    "ResourceNotFoundException",
                    "case {case:?}: expected a ResourceNotFoundException, got {}",
                    read.body
                );
                assert_eq!(
                    read.message(),
                    format!("Environment {name} not found."),
                    "case {case:?}: expected the read to report the name it was asked about, \
                     got {:?}",
                    read.message()
                );
            }
            Expected::Accepted => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected CreateEnvironment 200, got {} {}",
                    answer.status, answer.body
                );
                let read = harness.get(&name).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: an accepted create must store an environment, got {} {}",
                    read.status, read.body
                );
            }
        }
    }
}

/// The releases the service runs that are below the release teams need, so a row that has to
/// break the teams floor can name one, and a row that must not break it can name the floor.
fn release_below_the_teams_floor() -> &'static str {
    state::SUPPORTED_AIRFLOW_VERSIONS
        .into_iter()
        .find(|version| !state::airflow_version_at_least(version, state::TEAMS_MIN_AIRFLOW_VERSION))
        .expect("a supported release below the release teams need")
}

#[tokio::test]
async fn a_release_the_service_does_not_run_names_the_release_and_the_documentation() {
    let mut rows = Vec::new();
    // Releases the modelled `@length(1, 32)` and `^[0-9a-z.]+$` admit that the service has
    // never run: one past the newest release it runs, one past a release it runs, a patch
    // level of a release it runs, and one from no line at all.
    for version in ["3.0.7", "2.7.3", "2.10.4", "9.9.9"] {
        rows.push(refused(
            "a release the service never ran",
            json!({ "AirflowVersion": version }),
            format!(
                "The Airflow version is invalid: {version}. Please refer to AWS documentation \
                 for the supported versions."
            ),
        ));
    }
    // A release the service HAS run and has retired is refused with its own sentence, so a
    // caller can tell "move to a newer release" from "that is no release of ours".
    for version in state::DEPRECATED_AIRFLOW_VERSIONS {
        rows.push(refused(
            "a release the service has retired",
            json!({ "AirflowVersion": version }),
            format!(
                "The Airflow version has been deprecated: {version}. Please refer to AWS \
                 documentation for the supported versions."
            ),
        ));
    }
    // The release refusal is decided before the class refusal, and still names the release.
    rows.push(refused(
        "a release the service never ran beside a class it does not run",
        json!({"AirflowVersion": "2.7.3", "EnvironmentClass": "mw1.nano"}),
        "The Airflow version is invalid: 2.7.3. Please refer to AWS documentation for the \
         supported versions.",
    ));
    // Every release the service runs is admitted.
    for version in state::SUPPORTED_AIRFLOW_VERSIONS {
        rows.push(accepted(
            "a release the service runs",
            json!({ "AirflowVersion": version }),
        ));
    }
    assert_rows("Release", rows).await;
}

#[tokio::test]
async fn no_release_is_both_run_and_retired() {
    for version in state::DEPRECATED_AIRFLOW_VERSIONS {
        assert!(
            !state::SUPPORTED_AIRFLOW_VERSIONS.contains(&version),
            "case {version:?}: a retired release cannot also be one the service runs"
        );
    }
    // The release teams need is one the service runs, or no environment could declare a team
    // at all.
    assert!(
        state::SUPPORTED_AIRFLOW_VERSIONS.contains(&state::TEAMS_MIN_AIRFLOW_VERSION),
        "case {:?}: the release teams need must be one the service runs, which are {:?}",
        state::TEAMS_MIN_AIRFLOW_VERSION,
        state::SUPPORTED_AIRFLOW_VERSIONS
    );
}

#[tokio::test]
async fn a_class_the_service_does_not_run_names_the_class_and_the_documentation() {
    let mut rows = Vec::new();
    // Values `EnvironmentClass`'s `@length(1, 1024)` admits: a size that does not exist, a
    // generation that does not exist, a class whose case differs from the published one, and
    // a near-miss of a real one.
    for class in ["mw1.nano", "mw2.small", "MW1.small", "mw1.xxlarge"] {
        rows.push(refused(
            "a class the service does not run",
            json!({ "EnvironmentClass": class }),
            // The service runs the class value straight into the next word here; that
            // missing space is the fixed text of this refusal.
            format!(
                "The environment class is invalid: {class}.Please refer to AWS documentation \
                 for the supported classes."
            ),
        ));
    }
    for class in state::ENVIRONMENT_CLASSES {
        rows.push(accepted(
            "a class the service runs",
            json!({ "EnvironmentClass": class }),
        ));
    }
    assert_rows("Class", rows).await;
}

#[tokio::test]
async fn a_unit_count_outside_its_class_range_names_the_unit_the_class_and_the_bound() {
    let micro = state::MICRO_ENVIRONMENT_CLASS;
    let mut rows = vec![
        // The class that runs exactly one of each unit: the refusal names that one count,
        // whichever member carried the count and however far past it the count went.
        refused(
            "two web servers on the single-instance class",
            json!({"EnvironmentClass": micro, "MinWebservers": 2}),
            format!("The web server count for environment class {micro} must be 1."),
        ),
        refused(
            "a web-server ceiling above one on the single-instance class",
            json!({"EnvironmentClass": micro, "MaxWebservers": 5}),
            format!("The web server count for environment class {micro} must be 1."),
        ),
        refused(
            "two schedulers on the single-instance class",
            json!({"EnvironmentClass": micro, "Schedulers": 2}),
            format!("The scheduler count for environment class {micro} must be 1."),
        ),
        accepted(
            "one of each unit on the single-instance class",
            json!({
                "EnvironmentClass": micro,
                "MinWebservers": 1,
                "MaxWebservers": 1,
                "Schedulers": 1,
            }),
        ),
    ];
    // Every class that runs more than one of a unit: a count under the floor names the
    // count just below it, and a count over the ceiling the count just above it.
    for class in state::ENVIRONMENT_CLASSES
        .into_iter()
        .filter(|class| *class != micro)
    {
        let range = state::unit_count_range(class);
        let (floor, ceiling) = (*range.start(), *range.end());
        rows.push(refused(
            "a web-server floor below the class floor",
            json!({"EnvironmentClass": class, "MinWebservers": floor - 1}),
            format!(
                "The web server count for environment class {class} must be greater than {}.",
                floor - 1
            ),
        ));
        rows.push(refused(
            "a web-server ceiling above the class ceiling",
            json!({"EnvironmentClass": class, "MaxWebservers": ceiling + 1}),
            format!(
                "The web server count for environment class {class} must be less than {}.",
                ceiling + 1
            ),
        ));
        rows.push(refused(
            "a scheduler count below the class floor",
            json!({"EnvironmentClass": class, "Schedulers": floor - 1}),
            format!(
                "The scheduler count for environment class {class} must be greater than {}.",
                floor - 1
            ),
        ));
        rows.push(accepted(
            "counts at both bounds of the class range",
            json!({
                "EnvironmentClass": class,
                "MinWebservers": floor,
                "MaxWebservers": ceiling,
                "Schedulers": ceiling,
            }),
        ));
    }
    assert_rows("UnitCount", rows).await;
}

#[tokio::test]
async fn a_minimum_above_its_own_maximum_names_the_unit_the_pair_counts() {
    let rows = vec![
        refused(
            "a web-server minimum one above its maximum",
            json!({"MinWebservers": 3, "MaxWebservers": 2}),
            "The minimum number of web servers you specify must be less than, or equal to, \
             the maximum.",
        ),
        refused(
            "a web-server minimum far above its maximum",
            json!({"MinWebservers": 5, "MaxWebservers": 2}),
            "The minimum number of web servers you specify must be less than, or equal to, \
             the maximum.",
        ),
        refused(
            "a worker minimum above its maximum",
            json!({"MinWorkers": 5, "MaxWorkers": 1}),
            "MinWorkers must be less than or equal to MaxWorkers.",
        ),
        refused(
            "a worker minimum one above its maximum",
            json!({"MinWorkers": 2, "MaxWorkers": 1}),
            "MinWorkers must be less than or equal to MaxWorkers.",
        ),
        accepted(
            "a minimum equal to its maximum",
            json!({"MinWebservers": 2, "MaxWebservers": 2, "MinWorkers": 3, "MaxWorkers": 3}),
        ),
        accepted(
            "a minimum below its maximum",
            json!({"MinWebservers": 2, "MaxWebservers": 5, "MinWorkers": 1, "MaxWorkers": 10}),
        ),
    ];
    assert_rows("Pair", rows).await;
}

/// The sentence every overlap refusal opens with, before the pair of folders it names.
fn overlap_lead_in() -> String {
    "Each SourceBucket/DAGS3Path must be not a substring of any other SourceBucket/DAGS3Path \
     (there must be no overlap between Dags in global and teams scope). Overlapping paths: "
        .to_string()
}

#[tokio::test]
async fn overlapping_dag_folders_are_named_as_s3_locations_with_the_scope_each_belongs_to() {
    let teams_release = state::TEAMS_MIN_AIRFLOW_VERSION;
    let rows = vec![
        // A team folder inside the environment's own folder: the nested folder is named
        // first, each as the Amazon S3 location of the folder beside the scope it belongs to.
        refused(
            "a team folder inside the environment's folder",
            json!({
                "AirflowVersion": teams_release,
                "DagS3Path": "dags/",
                "IdentityCenterConfiguration": identity_center(),
                "Teams": team_map("analytics-crew", BUCKET_NAME, "dags/analytics/"),
            }),
            format!(
                "{}s3://{BUCKET_NAME}/dags/analytics/ (analytics-crew), \
                 s3://{BUCKET_NAME}/dags/ (global)",
                overlap_lead_in()
            ),
        ),
        // The containment the other way round: the environment's own folder is the nested
        // one, so it is the one named first.
        refused(
            "the environment's folder inside a team's folder",
            json!({
                "AirflowVersion": teams_release,
                "DagS3Path": "dags/analytics/",
                "IdentityCenterConfiguration": identity_center(),
                "Teams": team_map("analytics-crew", BUCKET_NAME, "dags/"),
            }),
            format!(
                "{}s3://{BUCKET_NAME}/dags/analytics/ (global), \
                 s3://{BUCKET_NAME}/dags/ (analytics-crew)",
                overlap_lead_in()
            ),
        ),
        // Folders at the same path are at the same depth, so the environment's own folder —
        // the first folder compared — is named first.
        refused(
            "a team folder at the environment's own path",
            json!({
                "AirflowVersion": teams_release,
                "DagS3Path": "dags/",
                "IdentityCenterConfiguration": identity_center(),
                "Teams": team_map("analytics-crew", BUCKET_NAME, "dags/"),
            }),
            format!(
                "{}s3://{BUCKET_NAME}/dags/ (global), s3://{BUCKET_NAME}/dags/ \
                 (analytics-crew)",
                overlap_lead_in()
            ),
        ),
        // The legal neighbour of the first row: a sibling folder whose name merely shares a
        // prefix with the environment's own folder is no overlap at all.
        accepted(
            "a sibling folder sharing a prefix with the environment's folder",
            json!({
                "AirflowVersion": teams_release,
                "DagS3Path": "dags/",
                "IdentityCenterConfiguration": identity_center(),
                "Teams": team_map("analytics-crew", BUCKET_NAME, "dags-analytics/"),
            }),
        ),
        // The same path in another bucket is another location, so it cannot overlap either.
        accepted(
            "the environment's own path in another bucket",
            json!({
                "AirflowVersion": teams_release,
                "DagS3Path": "dags/",
                "IdentityCenterConfiguration": identity_center(),
                "Teams": team_map("analytics-crew", OTHER_BUCKET_NAME, "dags/"),
            }),
        ),
    ];
    assert_rows("Overlap", rows).await;
}

#[tokio::test]
async fn a_team_configuration_missing_its_prerequisites_names_the_prerequisite() {
    let teams_release = state::TEAMS_MIN_AIRFLOW_VERSION;
    let below = release_below_the_teams_floor();
    let teams = team_map("analytics-crew", BUCKET_NAME, "teams/analytics/");
    let mut rows = vec![
        // No IAM Identity Center integration at all, and one that names no instance.
        refused(
            "teams with no IdentityCenterConfiguration",
            json!({"AirflowVersion": teams_release, "Teams": teams}),
            "Teams require IAM Identity Center integration to be configured on the environment",
        ),
        refused(
            "teams with an IdentityCenterConfiguration naming no instance",
            json!({
                "AirflowVersion": teams_release,
                "IdentityCenterConfiguration": json!({}),
                "Teams": team_map("analytics-crew", BUCKET_NAME, "teams/analytics/"),
            }),
            "Teams require IAM Identity Center integration to be configured on the environment",
        ),
        // The legal neighbour: the same request with the integration configured is inside
        // every rule.
        accepted(
            "teams with an IdentityCenterConfiguration naming an instance",
            json!({
                "AirflowVersion": teams_release,
                "IdentityCenterConfiguration": identity_center(),
                "Teams": team_map("analytics-crew", BUCKET_NAME, "teams/analytics/"),
            }),
        ),
        // A release older than the one teams need: the refusal names the release teams need
        // and the release the request asked for, rather than any reference the configuration
        // points at.
        refused(
            "teams on a release older than the one teams need",
            json!({
                "AirflowVersion": below,
                "IdentityCenterConfiguration": identity_center(),
                "Teams": team_map("analytics-crew", BUCKET_NAME, "teams/analytics/"),
            }),
            format!(
                "Airflow version must be at least {teams_release} while teams are defined on \
                 the environment. Requested version: {below}."
            ),
        ),
    ];
    // Every release the service runs below the one teams need is refused the same way, and
    // every release at or above it admits the same team configuration.
    for version in state::SUPPORTED_AIRFLOW_VERSIONS {
        let configuration = json!({
            "AirflowVersion": version,
            "IdentityCenterConfiguration": identity_center(),
            "Teams": team_map("analytics-crew", BUCKET_NAME, "teams/analytics/"),
        });
        if state::airflow_version_at_least(version, teams_release) {
            rows.push(accepted(
                "teams on a release at or above the one teams need",
                configuration,
            ));
        } else {
            rows.push(refused(
                "teams on a release older than the one teams need",
                configuration,
                format!(
                    "Airflow version must be at least {teams_release} while teams are defined \
                     on the environment. Requested version: {version}."
                ),
            ));
        }
    }
    assert_rows("Teams", rows).await;
}
