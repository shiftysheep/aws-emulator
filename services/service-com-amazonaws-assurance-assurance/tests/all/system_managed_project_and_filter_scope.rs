// SPDX-License-Identifier: CC0-1.0

//! What a caller may do to a project, and with what scope, end to end over this service's own
//! `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: the environment's projects are read back
//! through `GetProject` and `ListProjects` rather than inferred from what a write answered.
//!
//! The rules these cases pin:
//!
//! * the project name every environment manages itself is not a caller's to manage: a create,
//!   an update or a delete addressed at it is the modelled `ValidationException`, whatever case
//!   the name is written in, and the environment holds no project of that name afterwards;
//! * a create addressed at a project the environment already holds creates nothing: it answers
//!   the project's name, reports no scope because it stored none, and leaves the scope the
//!   project was created with — while a name a delete freed is created anew;
//! * a project's scope is a search query: a term naming a property outside the search syntax's
//!   filter names is refused by both writers that take one, and a term under any of those
//!   names — negated or not — and free-form text are stored as given.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateProjectInput, CreateProjectOutput, DeleteProjectInput, GetProjectInput, GetProjectOutput,
    ListProjectsInput, ListProjectsOutput, UpdateProjectInput, UpdateProjectOutput,
    CREATE_PROJECT_INPUT_SCHEMA, DELETE_PROJECT_INPUT_SCHEMA, GET_PROJECT_INPUT_SCHEMA,
    LIST_PROJECTS_INPUT_SCHEMA, UPDATE_PROJECT_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_failure, Answer, Assurance};

/// The error class every refusal in this suite is answered with, at HTTP 400.
const VALIDATION: &str = "ValidationException";

/// The error class a reader answers for a project no create stored, at HTTP 404.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Create one project under `environment`, with the scope `filters`.
async fn create_project(
    emulator: &Assurance,
    environment: &str,
    project: &str,
    filters: Option<Vec<String>>,
) -> Answer {
    emulator
        .call(
            "CreateProject",
            CREATE_PROJECT_INPUT_SCHEMA,
            &CreateProjectInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
                resource_filters: filters,
            },
        )
        .await
}

/// Update one project of `environment`, with the scope `filters`.
async fn update_project(
    emulator: &Assurance,
    environment: &str,
    project: &str,
    filters: Option<Vec<String>>,
) -> Answer {
    emulator
        .call(
            "UpdateProject",
            UPDATE_PROJECT_INPUT_SCHEMA,
            &UpdateProjectInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
                resource_filters: filters,
            },
        )
        .await
}

/// Delete one project of `environment`.
async fn delete_project(emulator: &Assurance, environment: &str, project: &str) -> Answer {
    emulator
        .call(
            "DeleteProject",
            DELETE_PROJECT_INPUT_SCHEMA,
            &DeleteProjectInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
            },
        )
        .await
}

/// Read one project of `environment`.
async fn get_project(emulator: &Assurance, environment: &str, project: &str) -> Answer {
    emulator
        .call(
            "GetProject",
            GET_PROJECT_INPUT_SCHEMA,
            &GetProjectInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
            },
        )
        .await
}

/// The names of every project `environment` holds, in the order the listing reports them.
async fn listed_projects(emulator: &Assurance, environment: &str) -> Vec<String> {
    let listed = emulator
        .call(
            "ListProjects",
            LIST_PROJECTS_INPUT_SCHEMA,
            &ListProjectsInput {
                environment_arn: environment.to_string(),
                max_results: None,
                next_token: None,
            },
        )
        .await;
    assert_eq!(
        listed.status,
        200,
        "listing the environment's projects expected 200, got {} with body {}",
        listed.status,
        listed.render()
    );
    listed
        .decode::<ListProjectsOutput>("the environment's projects")
        .projects
        .unwrap_or_default()
        .into_iter()
        .map(|summary| summary.project)
        .collect()
}

/// The scope `GetProject` reports for `project`, which is what the store holds for it.
async fn stored_scope(emulator: &Assurance, environment: &str, project: &str) -> Option<Vec<String>> {
    let read = get_project(emulator, environment, project).await;
    assert_eq!(
        read.status,
        200,
        "reading {project:?} expected 200, got {} with body {}",
        read.status,
        read.render()
    );
    read.decode::<GetProjectOutput>(project).resource_filters
}

/// RULE: the project name an environment manages itself is reserved — a create, an update or a
/// delete addressed at it is refused with the modelled `ValidationException`, and the
/// environment holds no project of that name afterwards.
///
/// The rows differ along the case the reserved name is written in, which is what the reservation
/// generalises over: AWS holds the name itself, not one spelling of it.
#[tokio::test]
async fn the_reserved_project_name_is_refused_by_every_writer_in_any_case() {
    let emulator = Assurance::new();
    let environment = emulator.environment("reserved-project-name").await;
    let expected = state::system_managed_project_message();

    for name in [
        state::SYSTEM_MANAGED_PROJECT_NAME,
        "Default",
        "default",
        "DeFaUlT",
        "dEFAULT",
    ] {
        for (operation, answer) in [
            (
                "CreateProject",
                create_project(
                    &emulator,
                    &environment,
                    name,
                    Some(vec!["service:s3".to_string()]),
                )
                .await,
            ),
            (
                "UpdateProject",
                update_project(
                    &emulator,
                    &environment,
                    name,
                    Some(vec!["service:s3".to_string()]),
                )
                .await,
            ),
            ("DeleteProject", delete_project(&emulator, &environment, name).await),
        ] {
            assert_failure(
                &format!("{operation} addressed at {name:?}"),
                &answer,
                400,
                VALIDATION,
                &expected,
            );
        }

        // The refused create stored nothing: neither reader resolves the name.
        let read = get_project(&emulator, &environment, name).await;
        assert_failure(
            &format!("GetProject for the reserved name {name:?}"),
            &read,
            404,
            NOT_FOUND,
            &state::project_not_found_message(name),
        );
    }
    let listed = listed_projects(&emulator, &environment).await;
    assert!(
        listed.is_empty(),
        "case \"the environment after every refused write\": expected no projects at all, got \
         {listed:?}"
    );

    // The reservation is the NAME, not a prefix of it: a name that merely starts with it, or
    // extends it, is a caller's to create.
    for name in ["DEFAULTS", "DEFAULT-2", "default.project", "my-DEFAULT"] {
        let created = create_project(&emulator, &environment, name, None).await;
        assert_eq!(
            created.status,
            200,
            "case {name:?}: a name outside the reservation expected 200, got {} with body {}",
            created.status,
            created.render()
        );
    }
    let listed = listed_projects(&emulator, &environment).await;
    assert_eq!(
        listed,
        vec![
            "DEFAULT-2".to_string(),
            "DEFAULTS".to_string(),
            "default.project".to_string(),
            "my-DEFAULT".to_string(),
        ],
        "case \"the names outside the reservation\": expected every one of them stored, got \
         {listed:?}"
    );
}

/// RULE: a create addressed at a project the environment already holds creates nothing — it
/// answers the project it was addressed at, reports no scope because it stored none, and leaves
/// the scope the project already had; the name is the project's identity, so the environment
/// does not grow either.
///
/// The rows differ along what the second create asks for — no scope, a different scope, a wider
/// one — which is what the rule generalises over: none of them is written.
#[tokio::test]
async fn a_create_of_a_project_the_environment_holds_leaves_it_exactly_as_it_was() {
    let created_with = vec!["tag:tier=gold region:us-west-2".to_string()];

    for (case, asked_for) in [
        ("a second create that asks for no scope", None),
        (
            "a second create that asks for another scope",
            Some(vec!["service:dynamodb".to_string()]),
        ),
        (
            "a second create that asks for a wider scope",
            Some(vec![
                "tag:tier=gold region:us-west-2".to_string(),
                "service:s3,lambda".to_string(),
            ]),
        ),
    ] {
        let emulator = Assurance::new();
        let environment = emulator.environment("idempotent-project-create").await;
        let created = create_project(
            &emulator,
            &environment,
            "proj-a",
            Some(created_with.clone()),
        )
        .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: the first create expected 200, got {} with body {}",
            created.status,
            created.render()
        );

        let again = create_project(&emulator, &environment, "proj-a", asked_for).await;
        assert_eq!(
            again.status,
            200,
            "case {case:?}: expected 200, got {} with body {}",
            again.status,
            again.render()
        );
        let answered = again.decode::<CreateProjectOutput>(case);
        assert_eq!(
            answered.project.as_deref(),
            Some("proj-a"),
            "case {case:?}: expected the project it was addressed at, got {:?}",
            answered.project
        );
        assert_eq!(
            answered.resource_filters, None,
            "case {case:?}: a create that stored no scope reports none, got {:?}",
            answered.resource_filters
        );

        // What the store holds is still the scope the FIRST create wrote.
        let held = stored_scope(&emulator, &environment, "proj-a").await;
        assert_eq!(
            held,
            Some(created_with.clone()),
            "case {case:?}: expected the scope the project was created with, got {held:?}"
        );
        let listed = listed_projects(&emulator, &environment).await;
        assert_eq!(
            listed,
            vec!["proj-a".to_string()],
            "case {case:?}: expected the one project the environment holds, got {listed:?}"
        );
    }
}

/// RULE: a name a delete freed is a name a create may use again, and the create that uses it
/// stores the scope it carries — the re-created project is a new one, not the old record.
#[tokio::test]
async fn a_name_a_delete_freed_is_created_anew_with_the_scope_that_create_carries() {
    let emulator = Assurance::new();
    let environment = emulator.environment("recreated-project").await;
    let created = create_project(
        &emulator,
        &environment,
        "proj-a",
        Some(vec!["service:s3".to_string()]),
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "the first create expected 200, got {} with body {}",
        created.status,
        created.render()
    );

    let deleted = delete_project(&emulator, &environment, "proj-a").await;
    assert_eq!(
        deleted.status,
        200,
        "the delete expected 200, got {} with body {}",
        deleted.status,
        deleted.render()
    );

    let scope = vec!["tag:tier=silver -region:global".to_string()];
    let again = create_project(&emulator, &environment, "proj-a", Some(scope.clone())).await;
    assert_eq!(
        again.status,
        200,
        "the re-create of the freed name expected 200, got {} with body {}",
        again.status,
        again.render()
    );
    let answered = again.decode::<CreateProjectOutput>("the re-create");
    assert_eq!(
        (answered.project.as_deref(), answered.resource_filters),
        (Some("proj-a"), Some(scope.clone())),
        "expected the re-created project with the scope this create stored"
    );
    let held = stored_scope(&emulator, &environment, "proj-a").await;
    assert_eq!(
        held,
        Some(scope),
        "expected the re-created project's own scope to be what a later read reports, got \
         {held:?}"
    );
}

/// RULE: an update rewrites the scope it carries onto a project the environment holds, an
/// update that carries none leaves the scope unchanged, and an update addressed at a project or
/// an environment no create minted reports the modelled not-found.
#[tokio::test]
async fn an_update_rewrites_the_scope_it_carries_and_omitting_it_leaves_the_scope_alone() {
    let emulator = Assurance::new();
    let environment = emulator.environment("project-scope-updates").await;
    let created = create_project(
        &emulator,
        &environment,
        "proj-a",
        Some(vec!["service:s3".to_string()]),
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "the create expected 200, got {} with body {}",
        created.status,
        created.render()
    );

    // (case, the scope the update carries, what the store holds afterwards)
    for (case, carried, expected) in [
        (
            "a scope that replaces the one the create wrote",
            Some(vec!["tag:tier=gold".to_string(), "region:eu-west-1".to_string()]),
            Some(vec!["tag:tier=gold".to_string(), "region:eu-west-1".to_string()]),
        ),
        (
            "an omitted scope, which leaves the project as it is",
            None,
            Some(vec!["tag:tier=gold".to_string(), "region:eu-west-1".to_string()]),
        ),
        (
            "a scope narrowed to one term",
            Some(vec!["id:i-0123456789abcdef0".to_string()]),
            Some(vec!["id:i-0123456789abcdef0".to_string()]),
        ),
        (
            "an empty scope, which is a scope of no filters",
            Some(Vec::new()),
            Some(Vec::new()),
        ),
    ] {
        let updated = update_project(&emulator, &environment, "proj-a", carried).await;
        assert_eq!(
            updated.status,
            200,
            "case {case:?}: expected 200, got {} with body {}",
            updated.status,
            updated.render()
        );
        let answered = updated.decode::<UpdateProjectOutput>(case);
        assert_eq!(
            (answered.project.as_deref(), &answered.resource_filters),
            (Some("proj-a"), &expected),
            "case {case:?}: expected the project as this call left it"
        );
        let held = stored_scope(&emulator, &environment, "proj-a").await;
        assert_eq!(
            held, expected,
            "case {case:?}: expected the store to hold what the update left, got {held:?}"
        );
    }

    // An update is not a create: a name the environment does not hold is reported, not minted.
    let refused = update_project(&emulator, &environment, "proj-b", None).await;
    assert_failure(
        "an update of a project no create minted",
        &refused,
        404,
        NOT_FOUND,
        &state::project_not_found_message("proj-b"),
    );
    let listed = listed_projects(&emulator, &environment).await;
    assert_eq!(
        listed,
        vec!["proj-a".to_string()],
        "the refused update must not have minted a project, got {listed:?}"
    );

    // And an environment no create minted is reported as the missing resource it is.
    let unknown = state::environment_arn("eu-west-1", "a0000009-0000-4000-8000-000000000009");
    let refused = update_project(&emulator, &unknown, "proj-a", None).await;
    assert_failure(
        "an update under an environment no create minted",
        &refused,
        404,
        NOT_FOUND,
        &state::environment_not_found_message(&unknown),
    );
}

/// RULE: a project's scope is a search query, so every `name:value` term of it must name one of
/// the search syntax's filter names; a term under any other name is refused with the modelled
/// `ValidationException`, by both writers that take a scope, and the refused write changes
/// nothing.
///
/// The accepted rows are built from [`state::RESOURCE_FILTER_NAMES`], the filter names of the
/// query syntax `ResourceFilter` is documented in
/// (`smithy_query(query="shape",shape="ResourceFilter")`), so each one is exercised — including
/// the ones no recording uses — together with the syntax's exclusion operator and the free-form
/// text a query may also carry.
#[tokio::test]
async fn a_scope_term_outside_the_query_syntax_is_refused_by_both_project_writers() {
    let emulator = Assurance::new();
    let environment = emulator.environment("project-scope-syntax").await;
    let created = create_project(&emulator, &environment, "proj-a", None).await;
    assert_eq!(
        created.status,
        200,
        "the project every row updates expected 200, got {} with body {}",
        created.status,
        created.render()
    );

    // Every filter name the syntax defines, each with a value, then the same name negated.
    for name in state::RESOURCE_FILTER_NAMES {
        for term in [format!("{name}:value"), format!("-{name}:value")] {
            let scope = Some(vec![format!("{term} free-form-text")]);
            let updated = update_project(&emulator, &environment, "proj-a", scope.clone()).await;
            assert_eq!(
                updated.status,
                200,
                "case {term:?}: a term of the query syntax expected 200, got {} with body {}",
                updated.status,
                updated.render()
            );
            let held = stored_scope(&emulator, &environment, "proj-a").await;
            assert_eq!(
                held,
                scope.clone(),
                "case {term:?}: expected the term stored exactly as it was written, got {held:?}"
            );
        }
    }

    // A term under any other name names a property nothing can be searched by. The rows differ
    // along where in the scope the term sits and how it is written.
    for (case, filters, token) in [
        (
            "a term alone in the only filter",
            vec!["application:payments".to_string()],
            "application:payments",
        ),
        (
            "a term beside terms the syntax defines",
            vec!["tag:tier=gold owner:team-a region:us-west-2".to_string()],
            "owner:team-a",
        ),
        (
            "a term in the second filter of the scope",
            vec![
                "service:s3".to_string(),
                "costcenter:4711 region:eu-west-1".to_string(),
            ],
            "costcenter:4711",
        ),
        (
            "a negated term under a name the syntax does not define",
            vec!["-application:payments".to_string()],
            "-application:payments",
        ),
        (
            "a term under a name that merely extends one the syntax defines",
            vec!["tag.owner:team-a".to_string()],
            "tag.owner:team-a",
        ),
    ] {
        let expected = state::forbidden_filter_prefix_message(token);
        let refused = create_project(
            &emulator,
            &environment,
            "proj-refused",
            Some(filters.clone()),
        )
        .await;
        assert_failure(
            &format!("CreateProject with {case}"),
            &refused,
            400,
            VALIDATION,
            &expected,
        );
        let refused = update_project(&emulator, &environment, "proj-a", Some(filters)).await;
        assert_failure(
            &format!("UpdateProject with {case}"),
            &refused,
            400,
            VALIDATION,
            &expected,
        );
    }

    // Neither refused write changed anything: no project was minted, and the scope the last
    // accepted update left is still what the store holds.
    let listed = listed_projects(&emulator, &environment).await;
    assert_eq!(
        listed,
        vec!["proj-a".to_string()],
        "a refused create must not mint a project, got {listed:?}"
    );
    let held = stored_scope(&emulator, &environment, "proj-a").await;
    assert_eq!(
        held,
        Some(vec!["-tag.value:value free-form-text".to_string()]),
        "a refused update must leave the scope the last accepted one wrote, got {held:?}"
    );
}
