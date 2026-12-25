// SPDX-License-Identifier: CC0-1.0

//! How a project's secondary source VERSIONS are held to the sources they are the versions of,
//! driven over the wire the router serves: `POST /` with `X-Amz-Target:
//! CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! The rules under test, the first two about the ONE pairing a `ProjectSourceVersion` states —
//! "A source identifier and its corresponding version":
//!
//! * every `secondarySourceVersions` entry names a secondary source the configuration HOLDS; an
//!   entry naming any other identifier is the version of nothing and is refused `400
//!   InvalidInputException`;
//! * no two entries name the SAME source, because each states the version that one source is
//!   pinned at and two of them state two versions for one source;
//! * a configuration carrying more secondary SOURCES than the model lets the list hold
//!   (`smithy_query(query="shape", shape="ProjectSources")`: `@length(0..12)`) is refused by
//!   naming what the list holds and that maximum, rather than by quoting the list back.
//!
//! The pairing is judged BEFORE the model's bound on how many versions the list may carry, so a
//! create that breaks both is answered for the pairing. A request refused for any of them leaves
//! nothing behind: no project is created and no build is started.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state::{
    DUPLICATE_SECONDARY_SOURCE_VERSION_MESSAGE, SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    batch_enabled, call, create_project, create_project_body, emulator, error_type, listed_ids,
    merged,
};

/// The maximum number of secondary sources the model lets a project hold
/// (`smithy_query(query="shape", shape="ProjectSources")`: `@length(0..12)`).
const MAXIMUM_SECONDARY_SOURCES: usize = 12;

/// One secondary source of a project, checked out under `identifier`.
fn source(identifier: &str) -> Value {
    json!({
        "type": "S3",
        "location": format!("a-bucket/{identifier}.zip"),
        "sourceIdentifier": identifier,
    })
}

/// One secondary source version, pinning the source `identifier` at a revision of its own.
fn version(identifier: &str) -> Value {
    json!({"sourceIdentifier": identifier, "sourceVersion": format!("rev-{identifier}")})
}

/// The sources named `identifiers`, as a request carries them.
fn sources(identifiers: &[&str]) -> Value {
    Value::Array(identifiers.iter().map(|named| source(named)).collect())
}

/// The versions of the sources named `identifiers`, as a request carries them.
fn versions(identifiers: &[&str]) -> Value {
    Value::Array(identifiers.iter().map(|named| version(named)).collect())
}

/// `count` identifiers of the form the rows below name sources by.
fn identifiers(count: usize) -> Vec<String> {
    (1..=count).map(|part| format!("part{part:02}")).collect()
}

/// Call `operation`, assert it was refused with HTTP 400 `InvalidInputException`, and hand back
/// the sentence it stated.
async fn invalid_input(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> String {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    answer["message"].as_str().unwrap_or_default().to_string()
}

/// RULE: a secondary source version is refused unless it names a secondary source the
/// configuration holds, and no two versions may name the same source — on the request that
/// creates a project and on the one that updates it alike.
///
/// The rows differ along what the rule generalises over: how many sources and versions the
/// configuration states, WHICH version is unpaired or repeated, whether any source is named at
/// all, and a count past the bound the model puts on the versions list — which is answered for
/// the pairing rather than for the count.
#[tokio::test]
async fn a_secondary_source_version_names_a_source_the_project_holds() {
    let router = emulator();
    // The project the update rows are sent for: it exists, so an update is refused for the
    // configuration it states rather than for the project being absent.
    let target = "codebuild-source-version-target";
    create_project(&router, target, json!({})).await;

    let held = identifiers(MAXIMUM_SECONDARY_SOURCES);
    let held: Vec<&str> = held.iter().map(String::as_str).collect();
    let over_the_bound: Vec<&str> = held.iter().copied().chain(["part13"]).collect();
    let one_repeated: Vec<&str> = held.iter().copied().chain(["part01"]).collect();

    // (case, the sources the request names, the sources its versions name, the sentence)
    let rows: [(&str, &[&str], &[&str], &str); 5] = [
        (
            "a version of no source at all",
            &[],
            &["part01"],
            SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE,
        ),
        (
            "one version of a source not named",
            &["part01", "part02"],
            &["part01", "part03"],
            SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE,
        ),
        (
            "two versions of one source",
            &["part01", "part02"],
            &["part01", "part02", "part01"],
            DUPLICATE_SECONDARY_SOURCE_VERSION_MESSAGE,
        ),
        // Past the bound the model puts on the versions list: the pairing is what CodeBuild
        // states, so the count is not what the request is answered for.
        (
            "thirteen versions, no sources",
            &[],
            &over_the_bound,
            SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE,
        ),
        (
            "thirteen versions of the twelve sources",
            &held,
            &one_repeated,
            DUPLICATE_SECONDARY_SOURCE_VERSION_MESSAGE,
        ),
    ];

    for (case, declared, named, expected) in rows {
        let project = "codebuild-source-version-pairing";
        let members = json!({
            "secondarySources": sources(declared),
            "secondarySourceVersions": versions(named),
        });
        let stated = invalid_input(
            &router,
            case,
            "CreateProject",
            create_project_body(project, members.clone()),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected CodeBuild's own sentence, got {stated:?}"
        );
        // Nothing was created for a request refused for what it asked for.
        let read = call(&router, "BatchGetProjects", json!({"names": [project]})).await;
        assert_eq!(
            read.1["projectsNotFound"],
            json!([project]),
            "case {case:?}: the project must not exist, got {}",
            read.1
        );
        // The same rule on the operation that UPDATES a project's configuration: the sentence is
        // keyed to the rule, not to the operation. Both members replace the stored ones, so the
        // configuration this update would leave behind is the one the row states. The rows past
        // the model's bound on the list are left out: there the walk answers the bound, which is
        // this suite's third rule rather than the pairing.
        if named.len() <= MAXIMUM_SECONDARY_SOURCES {
            let update = merged(members, json!({"name": target}));
            let stated = invalid_input(&router, case, "UpdateProject", update).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: an update states the same sentence, got {stated:?}"
            );
        }
    }

    // A configuration whose versions all pair is served, and the project reports every one.
    let paired = create_project(
        &router,
        "codebuild-source-version-paired",
        json!({
            "secondarySources": sources(&held),
            "secondarySourceVersions": versions(&held),
        }),
    )
    .await;
    assert_eq!(
        paired["secondarySourceVersions"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        held.len(),
        "a paired configuration is stored whole, got {paired}"
    );
}

/// RULE: a start that overrides a project's secondary sources or their versions is held to the
/// same pairing, and starts no build when the configuration it would run with breaks it.
///
/// The rows differ along which side of the pairing the override states (the versions, the
/// sources), which rule it breaks, and which start carries it.
#[tokio::test]
async fn a_start_is_held_to_the_same_pairing() {
    let router = emulator();
    let project = "codebuild-source-version-start";
    create_project(
        &router,
        project,
        merged(
            json!({
                "secondarySources": sources(&["part01", "part02"]),
                "secondarySourceVersions": versions(&["part01"]),
            }),
            batch_enabled(),
        ),
    )
    .await;

    // (case, the operation, the override the request carries, the sentence expected)
    let rows: [(&str, &str, Value, &str); 3] = [
        (
            "a version of a source the project does not hold",
            "StartBuild",
            json!({"secondarySourcesVersionOverride": versions(&["part09"])}),
            SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE,
        ),
        (
            "two versions of one source",
            "StartBuild",
            json!({"secondarySourcesVersionOverride": versions(&["part01", "part01"])}),
            DUPLICATE_SECONDARY_SOURCE_VERSION_MESSAGE,
        ),
        (
            "a batch start overriding the sources themselves",
            "StartBuildBatch",
            json!({
                "secondarySourcesOverride": sources(&["part03"]),
                "secondarySourcesVersionOverride": versions(&["part01"]),
            }),
            SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE,
        ),
    ];

    for (case, operation, overrides, expected) in rows {
        let body = merged(json!({"projectName": project}), overrides);
        let stated = invalid_input(&router, case, operation, body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected CodeBuild's own sentence, got {stated:?}"
        );
    }

    // No build was started for any of them.
    let listed = call(
        &router,
        "ListBuildsForProject",
        json!({"projectName": project}),
    )
    .await;
    assert!(
        listed_ids(&listed.1).is_empty(),
        "a refused start must start no build, got {}",
        listed.1
    );

    // The control: an override whose versions all pair is served.
    let (status, answer) = call(
        &router,
        "StartBuild",
        json!({
            "projectName": project,
            "secondarySourcesVersionOverride": versions(&["part01", "part02"]),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a paired override must be accepted, got {status} with {answer}"
    );
}

/// RULE: a configuration carrying more secondary SOURCES than the model lets the list hold is
/// refused by naming what the list holds and that maximum — never by quoting the list back.
///
/// The rows differ along the count the request carries: one past the maximum and well past it;
/// the maximum itself is the control that is served.
#[tokio::test]
async fn more_secondary_sources_than_the_maximum_are_refused_naming_it() {
    let router = emulator();
    let named = identifiers(MAXIMUM_SECONDARY_SOURCES + 8);

    for count in [MAXIMUM_SECONDARY_SOURCES + 1, MAXIMUM_SECONDARY_SOURCES + 8] {
        let case = format!("{count} secondary sources");
        let declared: Vec<&str> = named.iter().map(String::as_str).take(count).collect();
        let stated = invalid_input(
            &router,
            &case,
            "CreateProject",
            create_project_body(
                "codebuild-too-many-secondary-sources",
                json!({"secondarySources": sources(&declared)}),
            ),
        )
        .await;
        assert_eq!(
            stated,
            format!(
                "Invalid input: the maximum number of secondary sources is \
                 {MAXIMUM_SECONDARY_SOURCES}"
            ),
            "case {case:?}: expected the maximum stated, got {stated:?}"
        );
        // The sentence states the rule; it quotes neither the list the request sent nor how
        // many of them arrived.
        for leaked in ["constraint", "ProjectSource(", "size"] {
            assert!(
                !stated.contains(leaked),
                "case {case:?}: the sentence must not carry {leaked:?}, got {stated:?}"
            );
        }
    }

    // The control: exactly the maximum is served, and the project reports every source.
    let declared: Vec<&str> = named
        .iter()
        .map(String::as_str)
        .take(MAXIMUM_SECONDARY_SOURCES)
        .collect();
    let stored = create_project(
        &router,
        "codebuild-maximum-secondary-sources",
        json!({"secondarySources": sources(&declared)}),
    )
    .await;
    assert_eq!(
        stored["secondarySources"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        MAXIMUM_SECONDARY_SOURCES,
        "the maximum is served whole, got {stored}"
    );
}
