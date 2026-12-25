// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a package's CONTENT VERSIONS: `UpdatePackage`, which puts the
//! next numbered version of a package's content in place, and
//! `GetPackageVersionHistory`, the read path it is proved through.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a
//! client sees, not what a handler returns. The harness comes from
//! [`super::domain_lifecycle`]; this suite adds no second copy of it.
//!
//! The READ path has its own suite ([`super::package_version_history`], which seeds
//! versions directly to fix their instants): what this one asserts is the rule
//! `UpdatePackage` follows, proved through that read over a history built by real
//! update calls.
//!
//! The tests assert RULES over sets of inputs, not one recorded call:
//!
//! * an update records the NEXT numbered version of the package's content and leaves
//!   the package copying it, over a table of four updates spanning the commit message
//!   absent and at both ends of its length constraint, each optional member carried
//!   and left out, and several Amazon S3 locations — a member the request leaves out
//!   changes nothing, and a version already recorded is never rewritten;
//! * the version the copy puts in place is the version the package reports as
//!   available to every call after the import that landed it, without any call asking
//!   for it;
//! * every member that NAMES a version of a package's content names it the way the
//!   service does — `v` before the number of that version — over the versions an
//!   account's own package goes through and the ones the published catalog carries;
//! * successive imports of one package are each served and each record the next version,
//!   while an import of a package that is not in its available state is refused and
//!   records none;
//! * a client that revises a package's content REPEATEDLY is served: imports issued one
//!   after another, each naming the same Amazon S3 location and its own commit message and
//!   each issued once a read has found the revision before it in place, are each accepted
//!   and each recorded, so the history ordered by `CreatedAt` holds one entry per accepted
//!   import carrying the message that import supplied, over a table spanning how many
//!   imports one client makes and the commit-message forms they carry;
//! * an id that names no package of the account is refused on both paths, over the
//!   id forms the model's pattern admits;
//! * the history is reported newest version first and pages through the whole log
//!   once whatever page size is asked for, with the published page bound and one past
//!   it, and refuses a token that names no version of the package;
//! * a package's history is bounded: versions are recorded up to the quota and the
//!   one past it is refused.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    package_version_label, published_packages, PACKAGE_NOT_FOUND, PACKAGE_STATUS_AVAILABLE,
    PACKAGE_STATUS_COPYING, PACKAGE_TYPE_TXT_DICTIONARY, PACKAGE_VERSION_QUOTA,
};

use super::domain_lifecycle::{create_baseline, error_code, poll_until, Answer, Emulator, PREFIX};
use super::package_associations::{content_in_place, content_not_in_place, PACKAGE_CONTENT};

/// The object every create and update of this suite IMPORTS is put at the Amazon S3
/// location the body names first ([`Emulator::given_object`]): an import whose location
/// holds no object is refused, and what these rows are about is the version SEQUENCE rather
/// than the content of a version.
fn given_source(emulator: &Emulator, body: &Value) {
    if let (Some(bucket), Some(key)) = (
        body["PackageSource"]["S3BucketName"].as_str(),
        body["PackageSource"]["S3Key"].as_str(),
    ) {
        emulator.given_object(bucket, key, PACKAGE_CONTENT);
    }
}

/// `CreatePackage`: `POST /2021-01-01/packages`.
async fn create(emulator: &Emulator, body: Value) -> Answer {
    given_source(emulator, &body);
    emulator
        .call("POST", &format!("{PREFIX}/packages"), Some(body))
        .await
}

/// `UpdatePackage`: `POST /2021-01-01/packages/update`.
async fn update(emulator: &Emulator, body: Value) -> Answer {
    given_source(emulator, &body);
    emulator
        .call("POST", &format!("{PREFIX}/packages/update"), Some(body))
        .await
}

/// `GetPackageVersionHistory`: `GET /2021-01-01/packages/{PackageID}/history`, with
/// the query members the request carries and none it does not.
async fn history(emulator: &Emulator, package_id: &str, query: &[(&str, String)]) -> Answer {
    let mut uri = format!("{PREFIX}/packages/{package_id}/history");
    for (index, (name, value)) in query.iter().enumerate() {
        let separator = if index == 0 { '?' } else { '&' };
        uri.push(separator);
        uri.push_str(&format!("{name}={value}"));
    }
    emulator.call("GET", &uri, None).await
}

/// `DescribePackages` narrowed to one package: `POST /2021-01-01/packages/describe`.
async fn describe_one(emulator: &Emulator, package_id: &str, case: &str) -> Value {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({
                "Filters": [{ "Name": "PackageID", "Value": [package_id] }],
            })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from DescribePackages, got {} with {:?}",
        answer.status, answer.body
    );
    let reported = answer.body["PackageDetailsList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a PackageDetailsList, got {:?}", answer.body))
        .clone();
    assert_eq!(
        reported.len(),
        1,
        "case {case}: exactly the one package is reported, got {reported:?}"
    );
    reported[0].clone()
}

/// The `PackageDetails` of a successful answer, with the case named on failure.
fn details(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let details = &answer.body["PackageDetails"];
    assert!(
        details.is_object(),
        "case {case}: expected a PackageDetails object, got {:?}",
        answer.body
    );
    details.clone()
}

/// The `PackageVersionHistoryList` of a successful read, with the case named on
/// failure.
fn reported_history(answer: &Answer, case: &str) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageVersionHistoryList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a PackageVersionHistoryList array, got {:?}",
                answer.body
            )
        })
        .clone()
}

/// The reported versions, in the order the history reported them.
fn reported_versions(answer: &Answer, case: &str) -> Vec<String> {
    reported_history(answer, case)
        .iter()
        .map(|entry| {
            entry["PackageVersion"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected a PackageVersion, got {entry:?}"))
                .to_string()
        })
        .collect()
}

/// The create every case starts from: a dictionary package with a description and a
/// configuration, so an update that carries neither is observed to change neither.
fn create_body(name: &str) -> Value {
    json!({
        "PackageName": name,
        "PackageType": PACKAGE_TYPE_TXT_DICTIONARY,
        "PackageDescription": "synonyms of the catalogue",
        "PackageSource": { "S3BucketName": "package-bucket", "S3Key": "synonyms/v1.txt" },
        "PackageConfiguration": {
            "LicenseRequirement": "REQUIRED",
            "ConfigurationRequirement": "REQUIRED",
        },
    })
}

/// A created package whose content is in place, so it is available for an update: the copy
/// the create started is waited out the way a client waits for it — for the CONDITION a read
/// reports, never for a stretch of time.
async fn available_package(emulator: &Emulator, name: &str) -> String {
    let created = details(&create(emulator, create_body(name)).await, name);
    let package_id = created["PackageID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name}: expected a PackageID, got {created:?}"))
        .to_string();
    available(emulator, &package_id, name).await;
    package_id
}

/// `UpdatePackage` issued the way a client issues the next revision of a package's content:
/// once a read has found the previous import's copy landed, because a package whose copy is
/// still outstanding takes no further import.
async fn import(emulator: &Emulator, package_id: &str, body: Value, case: &str) -> Answer {
    available(emulator, package_id, case).await;
    update(emulator, body).await
}

/// An update that only replaces the package's content, from the Amazon S3 location
/// named.
fn source_only_update(package_id: &str, bucket: &str, key: &str) -> Value {
    json!({
        "PackageID": package_id,
        "PackageSource": { "S3BucketName": bucket, "S3Key": key },
    })
}

/// One update to make.
struct Row {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// `CommitMessage`, absent where `None`.
    commit_message: Option<String>,
    /// `PackageDescription`, absent where `None`.
    description: Option<&'static str>,
    /// `PackageConfiguration`, absent where `None`.
    configuration: Option<Value>,
    /// `PackageEncryptionOptions`, absent where `None`.
    encryption_options: Option<Value>,
    /// `PackageSource`: the bucket and key the content comes from.
    source: (&'static str, &'static str),
}

impl Row {
    /// This row as an `UpdatePackage` request body: every member the row carries, and
    /// none it does not.
    fn body(&self, package_id: &str) -> Value {
        let (bucket, key) = self.source;
        let mut body = json!({
            "PackageID": package_id,
            "PackageSource": { "S3BucketName": bucket, "S3Key": key },
        });
        if let Some(commit_message) = &self.commit_message {
            body["CommitMessage"] = json!(commit_message);
        }
        if let Some(description) = self.description {
            body["PackageDescription"] = json!(description);
        }
        if let Some(configuration) = &self.configuration {
            body["PackageConfiguration"] = configuration.clone();
        }
        if let Some(encryption_options) = &self.encryption_options {
            body["PackageEncryptionOptions"] = encryption_options.clone();
        }
        body
    }
}

/// One row per way an update differs, along what the rule generalises over: whether a
/// commit message is carried and its length at both ends of the modelled constraint
/// (`CommitMessage` is `@length(min: 0, max: 160)`), whether each optional member is
/// carried or left out, and the Amazon S3 location the content comes from. The rows
/// are applied in order to ONE package, so each one is also a case of "the version
/// before it is left exactly as it was".
fn update_rows() -> Vec<Row> {
    vec![
        // Nothing optional at all: the content is replaced and nothing else changes.
        Row {
            case: "nothing but the source",
            commit_message: None,
            description: None,
            configuration: None,
            encryption_options: None,
            source: ("package-bucket", "synonyms/v2.txt"),
        },
        // The shortest commit message the constraint allows, beside a new description.
        Row {
            case: "an empty commit message and a new description",
            commit_message: Some(String::new()),
            description: Some("synonyms of the catalogue, revised"),
            configuration: None,
            encryption_options: None,
            source: ("package-bucket", "synonyms/v3.txt"),
        },
        // The longest commit message the constraint allows, beside a configuration
        // that replaces the one the create carried.
        Row {
            case: "the longest commit message and a new configuration",
            // `CommitMessage` is `@length(min: 0, max: 160)`: this is its upper bound,
            // as the empty message above is its lower one.
            commit_message: Some("c".repeat(160)),
            description: None,
            configuration: Some(json!({
                "LicenseRequirement": "OPTIONAL",
                "LicenseFilepath": "licenses/LICENSE.txt",
                "ConfigurationRequirement": "NONE",
                "RequiresRestartForConfigurationUpdate": true,
            })),
            encryption_options: None,
            source: ("another-package-bucket", "dictionaries/synonyms.txt"),
        },
        // Every optional member at once, from a different bucket.
        Row {
            case: "every optional member",
            commit_message: Some("encrypted content".to_string()),
            description: Some("synonyms of the catalogue, encrypted"),
            configuration: Some(json!({
                "LicenseRequirement": "NONE",
                "ConfigurationRequirement": "OPTIONAL",
            })),
            encryption_options: Some(json!({
                "EncryptionEnabled": true,
                "KmsKeyIdentifier": "alias/opensearch-packages",
            })),
            source: ("another-package-bucket", "dictionaries/synonyms-v2.txt"),
        },
    ]
}

/// An update records the next numbered version of the package's content, carrying the
/// commit message and configuration of that version; a member the request leaves out
/// changes nothing; and the history reports every version recorded so far, newest
/// first, never rewriting one it already reported.
#[tokio::test]
async fn an_update_records_the_next_version_and_the_history_reports_it() {
    let emulator = Emulator::new();
    let package_id = available_package(&emulator, "pkg-versions-table").await;

    // What the stored record carries now: the create's own values, each replaced only
    // by a row that names it.
    let mut expected_description = json!("synonyms of the catalogue");
    let mut expected_configuration = json!({
        "LicenseRequirement": "REQUIRED",
        "ConfigurationRequirement": "REQUIRED",
    });
    let mut expected_encryption = Value::Null;
    let mut previous_history = reported_history(
        &history(&emulator, &package_id, &[]).await,
        "GetPackageVersionHistory(created)",
    );
    assert_eq!(
        previous_history.len(),
        1,
        "case GetPackageVersionHistory(created): the create's content is the first \
         version, got {previous_history:?}"
    );

    for (index, row) in update_rows().iter().enumerate() {
        let case = format!("UpdatePackage({})", row.case);
        let version = index + 2;
        let answered = details(
            &import(&emulator, &package_id, row.body(&package_id), &case).await,
            &case,
        );

        // The new content is being copied, so the version the package has available is
        // still the one the import before this left in place: the version being copied is
        // not available until that copy lands.
        assert_eq!(
            answered["PackageStatus"].as_str(),
            Some(PACKAGE_STATUS_COPYING),
            "case {case}: the new content is being copied, got {answered:?}"
        );
        assert_eq!(
            answered["AvailablePackageVersion"].as_str(),
            Some(package_version_label(u32::try_from(version - 1).unwrap_or(1)).as_str()),
            "case {case}: the version in place is the one the copy in flight replaces, \
             got {answered:?}"
        );

        // A member the request named is the package's new value; one it left out
        // leaves the stored value standing.
        if let Some(description) = row.description {
            expected_description = json!(description);
        }
        if let Some(configuration) = &row.configuration {
            expected_configuration = configuration.clone();
        }
        if let Some(encryption_options) = &row.encryption_options {
            expected_encryption = encryption_options.clone();
        }
        assert_eq!(
            answered["PackageDescription"], expected_description,
            "case {case}: the description is the one the update left in place, got {answered:?}"
        );
        assert_eq!(
            answered["AvailablePackageConfiguration"], expected_configuration,
            "case {case}: the configuration is the one the update left in place, got {answered:?}"
        );
        assert_eq!(
            answered["PackageEncryptionOptions"], expected_encryption,
            "case {case}: the encryption options are the ones the update left in place, \
             got {answered:?}"
        );

        // The copy the update started is owed its outcome by the clock: no call asks
        // for the move, and once it has fallen due the version it copied is the one
        // the package reports as available. The case waits for that CONDITION.
        available(&emulator, &package_id, &case).await;
        let settled = describe_one(&emulator, &package_id, &case).await;
        assert_eq!(
            settled["PackageStatus"].as_str(),
            Some(PACKAGE_STATUS_AVAILABLE),
            "case {case}: the copy has fallen due, so the package is available, got {settled:?}"
        );
        assert_eq!(
            settled["AvailablePackageVersion"].as_str(),
            Some(format!("v{version}").as_str()),
            "case {case}: the copy put version {version} in place, got {settled:?}"
        );

        let read = history(&emulator, &package_id, &[]).await;
        let reported = reported_history(&read, &case);
        assert_eq!(
            reported.len(),
            version,
            "case {case}: the history holds every version recorded so far, got {reported:?}"
        );

        // Newest version first, every version numbered one past the one before it, and
        // each named the way the service names a package version: `v` before the number.
        let expected_versions: Vec<String> =
            (1..=version).rev().map(|number| format!("v{number}")).collect();
        assert_eq!(
            reported_versions(&read, &case),
            expected_versions,
            "case {case}: the history is reported newest version first, got {reported:?}"
        );

        // The newest entry is this update's: its commit message, the configuration
        // the package carries for this version, and the instant the version was
        // recorded.
        let newest = &reported[0];
        assert_eq!(
            newest["CommitMessage"],
            row.commit_message
                .as_ref()
                .map_or(Value::Null, |message| json!(message)),
            "case {case}: the newest version carries the commit message the update gave it, \
             got {newest:?}"
        );
        assert_eq!(
            newest["PackageConfiguration"], expected_configuration,
            "case {case}: the newest version carries the configuration of that version, \
             got {newest:?}"
        );
        assert!(
            newest["CreatedAt"].is_number(),
            "case {case}: the newest version carries the instant it was created, got {newest:?}"
        );

        // Reported newest first, so each entry was created at or before the one above
        // it — the history is chronological in the order it is reported.
        for pair in reported.windows(2) {
            let newer = pair[0]["CreatedAt"].as_f64().unwrap_or_default();
            let older = pair[1]["CreatedAt"].as_f64().unwrap_or_default();
            assert!(
                newer >= older,
                "case {case}: a version is reported before the ones created earlier, \
                 got {newer} then {older}"
            );
        }

        // A version already recorded is never rewritten: everything below the newest
        // entry is exactly what the previous read reported.
        assert_eq!(
            reported[1..].to_vec(),
            previous_history,
            "case {case}: the versions recorded before this update are unchanged, \
             got {reported:?}"
        );
        previous_history = reported;
    }
}

/// Successive imports of one package's content are each served and each record the next
/// version; an import of a package that is NOT in its available state is refused with the
/// service's own wording and records nothing.
#[tokio::test]
async fn an_import_is_refused_only_while_the_package_is_not_in_its_available_state() {
    let emulator = Emulator::new();
    let package_id = available_package(&emulator, "pkg-versions-serial").await;

    // One import after another, each issued once a read has found the previous import's
    // copy landed: the package is then in its available state, so the import is served and
    // takes the next version number.
    for (case, key) in [
        ("UpdatePackage(second revision)", "synonyms/v2.txt"),
        ("UpdatePackage(third revision)", "synonyms/v3.txt"),
        ("UpdatePackage(fourth revision)", "synonyms/v4.txt"),
    ] {
        details(
            &import(
                &emulator,
                &package_id,
                source_only_update(&package_id, "package-bucket", key),
                case,
            )
            .await,
            case,
        );
    }
    assert_eq!(
        reported_versions(
            &history(&emulator, &package_id, &[]).await,
            "GetPackageVersionHistory(successive imports)"
        ),
        vec![
            "v4".to_string(),
            "v3".to_string(),
            "v2".to_string(),
            "v1".to_string()
        ],
        "case GetPackageVersionHistory(successive imports): every import recorded its version"
    );

    // A package that is NOT in its available state takes no import at all. The state is
    // set on the stored record the handler reads
    // ([`super::package_associations::content_not_in_place`]), so the case is about the
    // status the gate is keyed on rather than about the instant the copy of an import this
    // suite issued happens to land.
    let case = "UpdatePackage(content not in place)";
    content_not_in_place(&emulator, &package_id);
    let refused = update(
        &emulator,
        source_only_update(&package_id, "package-bucket", "synonyms/v5.txt"),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case {case}: expected 400, got {} with {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        error_code(&refused),
        "BaseException",
        "case {case}: expected BaseException, got {:?}",
        refused.body
    );
    assert_eq!(
        refused.body["message"].as_str(),
        Some("Operation not allowed. The package is not in desired state."),
        "case {case}: the refusal says the package is not in a state to be updated, got {:?}",
        refused.body
    );
    assert_eq!(
        reported_versions(&history(&emulator, &package_id, &[]).await, case),
        vec![
            "v4".to_string(),
            "v3".to_string(),
            "v2".to_string(),
            "v1".to_string()
        ],
        "case {case}: the refused import recorded no version"
    );

    // And the same call is served once the record carries its content in place, so the
    // refusal above is about the package's status and not about the call.
    let case = "UpdatePackage(content in place again)";
    content_in_place(&emulator, &package_id);
    details(
        &update(
            &emulator,
            source_only_update(&package_id, "package-bucket", "synonyms/v5.txt"),
        )
        .await,
        case,
    );
    assert_eq!(
        reported_versions(&history(&emulator, &package_id, &[]).await, case),
        vec![
            "v5".to_string(),
            "v4".to_string(),
            "v3".to_string(),
            "v2".to_string(),
            "v1".to_string()
        ],
        "case {case}: the served import recorded the next version"
    );
}

/// One client cadence to drive: the commit message each import of a run carries, in the
/// order the imports are issued.
struct Cadence {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// `CommitMessage` per import, in import order; `None` for an import that carries
    /// none. Its length is how many imports the run issues.
    messages: Vec<Option<String>>,
}

/// One row per client cadence, along what the rule generalises over: how many imports one
/// client makes in a row (one, two, three, six), and
/// the forms a commit message takes — absent, and present at both ends of the modelled
/// length constraint (`CommitMessage` is `@length(min: 0, max: 160)`).
fn cadences() -> Vec<Cadence> {
    vec![
        Cadence {
            case: "one revision",
            messages: vec![Some("revised".to_string())],
        },
        Cadence {
            case: "two revisions, the second carrying no message",
            messages: vec![Some("revised".to_string()), None],
        },
        Cadence {
            case: "three revisions in a row",
            messages: vec![
                Some("synonyms added".to_string()),
                Some("synonyms corrected".to_string()),
                Some("synonyms pruned".to_string()),
            ],
        },
        Cadence {
            case: "six revisions spanning the message forms",
            messages: vec![
                Some(String::new()),
                Some("c".repeat(160)),
                None,
                Some("revised once more".to_string()),
                Some("\u{e9}t\u{e9} des synonymes".to_string()),
                Some("last".to_string()),
            ],
        },
    ]
}

/// Each entry's instant and commit message, in the order the read reported them.
fn instants_and_messages(reported: &[Value], case: &str) -> Vec<(f64, Option<String>)> {
    reported
        .iter()
        .map(|entry| {
            let created_at = entry["CreatedAt"].as_f64().unwrap_or_else(|| {
                panic!("case {case}: expected a CreatedAt on every entry, got {entry:?}")
            });
            (
                created_at,
                entry["CommitMessage"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// A client that revises a package's content again once the previous revision is in place is
/// served: that import is accepted and records the next numbered version, so a run of
/// revisions leaves one history entry per accepted import — carrying the commit message that
/// import supplied, and at an instant that never moves backwards along the run.
#[tokio::test]
async fn imports_issued_one_after_another_each_record_their_version_in_order() {
    let emulator = Emulator::new();

    for (index, cadence) in cadences().into_iter().enumerate() {
        // Every row runs on its own package, so one row's revisions are not another's
        // precondition.
        let name = format!("pkg-versions-cadence-{index}");
        let package_id = available_package(&emulator, &name).await;

        // One import after another, every one naming the same Amazon S3 location the create
        // imported from and every one issued once a read has found the revision before it in
        // place: a client that revises a package again is a client the service takes.
        for (issued, message) in cadence.messages.iter().enumerate() {
            let case = format!("UpdatePackage({}, import {})", cadence.case, issued + 1);
            let mut body = source_only_update(&package_id, "package-bucket", "synonyms/v1.txt");
            if let Some(message) = message {
                body["CommitMessage"] = json!(message);
            }
            let answered = details(&import(&emulator, &package_id, body, &case).await, &case);
            assert_eq!(
                answered["PackageID"].as_str(),
                Some(package_id.as_str()),
                "case {case}: the import answers the package it was made on, got {answered:?}"
            );
        }

        // One entry per accepted import, beside the version the create imported.
        let case = format!("GetPackageVersionHistory({})", cadence.case);
        let read = history(&emulator, &package_id, &[]).await;
        let reported = reported_history(&read, &case);
        let expected_entries = cadence.messages.len() + 1;
        assert_eq!(
            reported.len(),
            expected_entries,
            "case {case}: expected one entry per accepted import beside the create's, \
             got {reported:?}"
        );
        let expected_versions: Vec<String> = (1..=expected_entries)
            .rev()
            .map(|number| package_version_label(u32::try_from(number).unwrap_or(1)))
            .collect();
        assert_eq!(
            reported_versions(&read, &case),
            expected_versions,
            "case {case}: expected the whole numbered sequence, got {reported:?}"
        );

        // The history is reported newest version first, so reading it backwards is the
        // order the imports were made: along that order no entry was created before the
        // one ahead of it.
        let mut entries = instants_and_messages(&reported, &case);
        entries.reverse();
        for pair in entries.windows(2) {
            assert!(
                pair[1].0 >= pair[0].0,
                "case {case}: an import recorded its version before the import ahead of it, \
                 got {} then {}",
                pair[0].0,
                pair[1].0
            );
        }

        // And ordered by that instant, the entries carry the commit messages in the order
        // the imports supplied them — the create's version carrying none, because a create
        // has no commit message to give.
        entries.sort_by(|left, right| left.0.total_cmp(&right.0));
        let ordered: Vec<Option<String>> = entries
            .iter()
            .map(|(_, message)| message.clone())
            .collect();
        let expected_messages: Vec<Option<String>> = ::std::iter::once(None)
            .chain(cadence.messages.iter().cloned())
            .collect();
        assert_eq!(
            ordered, expected_messages,
            "case {case}: expected the commit messages in the order the imports were made, \
             got {ordered:?}"
        );
    }
}

/// An id that names no package of this account is refused as a bad input value on both
/// paths that resolve one, over the id forms the model's pattern admits.
#[tokio::test]
async fn an_unknown_package_id_is_not_found_on_every_path_that_resolves_one() {
    let emulator = Emulator::new();
    // The package this account does hold, so the refusals below are about the id and
    // not about an empty store.
    let held = available_package(&emulator, "pkg-versions-held").await;

    // `PackageID` is pattern `^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$`: the `pkg-` form a
    // caller's own package takes, and the `[FG][0-9]+` form the service's published
    // packages take. Neither names a package of this account.
    let unknown = [
        "pkg-00000000000000000000000000000000",
        "pkg-abcdef0123456789",
        "F123456",
        "G7",
    ];

    for id in unknown {
        assert_ne!(id, held, "the unknown ids are not the created package's id");

        let case = format!("UpdatePackage({id})");
        let refused = update(
            &emulator,
            source_only_update(id, "package-bucket", "synonyms/v2.txt"),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case}: expected 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: expected ValidationException, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.body["message"].as_str(),
            Some(PACKAGE_NOT_FOUND),
            "case {case}: the refusal carries the fixed id-free sentence, got {:?}",
            refused.body
        );

        let case = format!("GetPackageVersionHistory({id})");
        let refused = history(&emulator, id, &[]).await;
        assert_eq!(
            refused.status, 400,
            "case {case}: expected 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: expected ValidationException, got {:?}",
            refused.body
        );
    }

    // The package the account does hold still reports its own history, so nothing of
    // the refusals above touched it.
    assert_eq!(
        reported_versions(
            &history(&emulator, &held, &[]).await,
            "GetPackageVersionHistory(held)"
        ),
        vec!["v1".to_string()],
        "case GetPackageVersionHistory(held): the stored package's history stands"
    );
}

/// The history pages through the whole log exactly once, newest version first,
/// whatever page size is asked for; the published page bound is accepted and one past
/// it refused; and a token that names no version of the package is refused.
#[tokio::test]
async fn the_history_pages_the_whole_log_once() {
    let emulator = Emulator::new();
    let package_id = available_package(&emulator, "pkg-versions-paged").await;

    // Three updates, each waited out — for the CONDITION the copy owes, not for a
    // stretch of time — so the log holds four versions.
    for version in 2..=4 {
        let case = format!("UpdatePackage(v{version})");
        details(
            &update(
                &emulator,
                source_only_update(
                    &package_id,
                    "package-bucket",
                    &format!("synonyms/v{version}.txt"),
                ),
            )
            .await,
            &case,
        );
        available(&emulator, &package_id, &case).await;
    }

    let whole_log: Vec<String> = vec![
        "v4".to_string(),
        "v3".to_string(),
        "v2".to_string(),
        "v1".to_string(),
    ];

    // Every page size from one result to past the whole log, plus the largest page
    // `MaxResults`'s `@range(max: 100)` allows and the default (no page size), walks
    // the log once: every version, in the one order, with no repeats and no gaps.
    for page_size in ["1", "2", "3", "4", "5", "100", "0"] {
        let case = format!("GetPackageVersionHistory(maxResults={page_size})");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..=whole_log.len() {
            let mut query = vec![("maxResults", page_size.to_string())];
            if let Some(next) = &token {
                query.push(("nextToken", next.clone()));
            }
            let page = history(&emulator, &package_id, &query).await;
            walked.extend(reported_versions(&page, &case));
            token = page.body["NextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            token, None,
            "case {case}: the last page of the log carries no token"
        );
        assert_eq!(
            walked, whole_log,
            "case {case}: paging walks the whole log once, newest version first"
        );
    }

    // `MaxResults` is `@range(max: 100)`: the bound itself is a page size, and one
    // past it — like a negative page size, which is no page size at all — is a
    // malformed request rather than a page.
    for page_size in ["101", "-1"] {
        let case = format!("GetPackageVersionHistory(maxResults={page_size})");
        let refused = history(
            &emulator,
            &package_id,
            &[("maxResults", page_size.to_string())],
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case}: expected 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: expected ValidationException, got {:?}",
            refused.body
        );
    }

    // A token names the version the next page starts at: one that names no version of
    // this package names no place in its history, whether it is written in the label
    // form the history reports or in no version form at all.
    for token in ["v5", "v0", "5", "0", "not-a-version"] {
        let case = format!("GetPackageVersionHistory(nextToken={token})");
        let refused = history(&emulator, &package_id, &[("nextToken", token.to_string())]).await;
        assert_eq!(
            refused.status, 400,
            "case {case}: expected 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: expected ValidationException, got {:?}",
            refused.body
        );
    }
}

/// A package's version history is bounded: versions are recorded up to the quota and
/// the update past it is refused, with the stored log left at the quota.
#[tokio::test]
async fn a_packages_version_history_is_bounded() {
    let emulator = Emulator::new();
    let package_id = available_package(&emulator, "pkg-versions-quota").await;

    // The log is brought to one version short of the quota the way a handler reaches
    // the store: what is under test is the BOUND rather than the import path, which the
    // table above drives.
    {
        let store = emulator.store();
        let mut guard = store.lock();
        let package = guard
            .packages
            .get_mut(&package_id)
            .expect("the created package is in the store");
        let now = SystemTime::now();
        while package.versions.len() < PACKAGE_VERSION_QUOTA - 1 {
            package.add_version(None, None, now, None);
        }
    }

    // The version that reaches the quota is recorded.
    let case = "UpdatePackage(at the quota)";
    details(
        &update(
            &emulator,
            source_only_update(&package_id, "package-bucket", "synonyms/at-quota.txt"),
        )
        .await,
        case,
    );
    assert_eq!(
        reported_history(&history(&emulator, &package_id, &[]).await, case).len(),
        PACKAGE_VERSION_QUOTA,
        "case {case}: the log holds the quota's worth of versions"
    );

    // The one past it is refused, and records nothing.
    let case = "UpdatePackage(past the quota)";
    let refused = import(
        &emulator,
        &package_id,
        source_only_update(&package_id, "package-bucket", "synonyms/past-quota.txt"),
        case,
    )
    .await;
    assert_eq!(
        refused.status, 409,
        "case {case}: expected 409, got {} with {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        error_code(&refused),
        "LimitExceededException",
        "case {case}: expected LimitExceededException, got {:?}",
        refused.body
    );
    assert_eq!(
        reported_history(&history(&emulator, &package_id, &[]).await, case).len(),
        PACKAGE_VERSION_QUOTA,
        "case {case}: the refused update left the log at the quota"
    );
}

/// Look again until the package reports the content as in place, so a case waits for
/// the CONDITION the copy span owes rather than for a stretch of time.
async fn available(emulator: &Emulator, package_id: &str, case: &str) {
    poll_until(case, || async {
        describe_one(emulator, package_id, case).await["PackageStatus"].as_str()
            == Some(PACKAGE_STATUS_AVAILABLE)
    })
    .await;
}

/// Every member that NAMES a version of a package's content names it the way the
/// service does: the letter `v` before the number of that version.
///
/// The rows span the class the rule covers rather than one call: a package the account
/// created, at the version its create imported and at every version an update adds;
/// every member that reports a version — the listing's `AvailablePackageVersion`, each
/// `PackageVersionHistory$PackageVersion`, the token that resumes a history and an
/// association's `DomainPackageDetails$PackageVersion`; and the packages the SERVICE
/// publishes, whose histories the catalog states, including ones with more than one
/// version.
#[tokio::test]
async fn every_member_that_names_a_package_version_names_it_v_before_its_number() {
    let emulator = Emulator::new();
    let created = details(
        &create(&emulator, create_body("pkg-version-labels")).await,
        "CreatePackage(pkg-version-labels)",
    );
    let package_id = created["PackageID"]
        .as_str()
        .unwrap_or_else(|| panic!("case CreatePackage: expected a PackageID, got {created:?}"))
        .to_string();

    // One row per number of versions the package has had: the create's own, then one
    // more per update. Each row states the WHOLE history as it is reported, newest
    // version first, so the label of every version is asserted on every row.
    let rows: [(&str, &[&str]); 3] = [
        ("the version the create imported", &["v1"]),
        ("the version one update added", &["v2", "v1"]),
        ("the version a second update added", &["v3", "v2", "v1"]),
    ];
    for (index, (case, labels)) in rows.iter().enumerate() {
        if index > 0 {
            let body = source_only_update(
                &package_id,
                "package-bucket",
                &format!("labels/content-{index}.txt"),
            );
            details(&update(&emulator, body).await, case);
        }
        available(&emulator, &package_id, case).await;

        let listed = describe_one(&emulator, &package_id, case).await;
        assert_eq!(
            listed["AvailablePackageVersion"].as_str(),
            Some(labels[0]),
            "case {case}: expected the available version named {:?}, got {listed:?}",
            labels[0]
        );
        let read = history(&emulator, &package_id, &[]).await;
        assert_eq!(
            reported_versions(&read, case),
            labels.to_vec(),
            "case {case}: expected the history named {labels:?}, got {:?}",
            read.body
        );
    }

    // The token that resumes a history names the version the next page starts at, in
    // the same form: the page after the newest of three versions starts at the second.
    let case = "the token of a one-result page";
    let paged = history(&emulator, &package_id, &[("maxResults", "1".to_string())]).await;
    assert_eq!(
        paged.body["NextToken"].as_str(),
        Some("v2"),
        "case {case}: expected the token to name the next version, got {:?}",
        paged.body
    );

    // An association carries the version it put on the domain, named the same way.
    let case = "the version an association put on the domain";
    let domain = "pkg-version-labels";
    create_baseline(&emulator, domain).await;
    let associated = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/associate/{package_id}/{domain}"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        associated.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        associated.status, associated.body
    );
    assert_eq!(
        associated.body["DomainPackageDetails"]["PackageVersion"].as_str(),
        Some("v3"),
        "case {case}: expected the version the package has available, got {:?}",
        associated.body
    );

    // The packages the SERVICE publishes are named the same way, whatever number of
    // versions the catalog carries for one: every entry of every published history,
    // read by the id the catalog publishes it under.
    let mut longest = 0;
    for published in published_packages() {
        let case = format!("the published package {}", published.package_id);
        let expected: Vec<String> = (1..=published.versions.len())
            .rev()
            .map(|number| format!("v{number}"))
            .collect();
        longest = longest.max(published.versions.len());
        let read = history(&emulator, &published.package_id, &[]).await;
        assert_eq!(
            reported_versions(&read, &case),
            expected,
            "case {case}: expected the published history named {expected:?}, got {:?}",
            read.body
        );
        let listed = describe_one(&emulator, &published.package_id, &case).await;
        assert_eq!(
            listed["AvailablePackageVersion"].as_str(),
            expected.first().map(String::as_str),
            "case {case}: expected the available version of the published package named {:?}, \
             got {listed:?}",
            expected.first()
        );
    }
    assert!(
        longest > 1,
        "case the published catalog: expected it to publish a package with more than one \
         version, got a longest history of {longest}"
    );
}
