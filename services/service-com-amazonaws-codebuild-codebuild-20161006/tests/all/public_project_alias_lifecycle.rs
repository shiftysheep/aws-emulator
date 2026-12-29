// SPDX-License-Identifier: CC0-1.0

//! A project's `publicProjectAlias` over its whole life, over the wire the router serves.
//!
//! RULE: `UpdateProjectVisibility` gives the build project it addresses the
//! `publicProjectAlias` — "the project identifier used with the public build APIs" —
//! whichever visibility the call asks for, and that identifier then belongs to the project:
//! that call, every later `UpdateProjectVisibility` and every read of the project report
//! the same alias, and no other change to the project disturbs it. A project whose
//! visibility no call has set carries none. The identifier is written in the form AWS
//! writes a project identifier in: 36 characters, lowercase hex in 8-4-4-4-12 groups.
//!
//! The harness (`call`, `create_project`, `emulator`, `expected_arn`) is the one
//! `project_build_lifecycle` already drives this service with; the refusal and
//! `resourceAccessRole` rules of the same operation are `crate::project_visibility`'s.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::project_build_lifecycle::{call, create_project, emulator, expected_arn};

/// Ask `UpdateProjectVisibility` for `visibility` on `project_arn`, asserting it succeeded,
/// and hand back the alias it reported, if any.
async fn update_visibility(
    router: &MultiServiceRouter,
    project_arn: &str,
    visibility: &str,
) -> Option<String> {
    let (status, body) = call(
        router,
        "UpdateProjectVisibility",
        json!({"projectArn": project_arn, "projectVisibility": visibility}),
    )
    .await;
    assert_eq!(
        status, 200,
        "UpdateProjectVisibility {project_arn:?} -> {visibility}: \
         expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["projectVisibility"].as_str(),
        Some(visibility),
        "UpdateProjectVisibility {project_arn:?}: expected {visibility}, got {body}"
    );
    body["publicProjectAlias"].as_str().map(str::to_string)
}

/// The project `name` as `BatchGetProjects` reports it — the implemented reader every
/// write of the alias has to be visible through.
async fn stored_project(router: &MultiServiceRouter, name: &str) -> Value {
    let (status, body) = call(router, "BatchGetProjects", json!({"names": [name]})).await;
    assert_eq!(
        status, 200,
        "BatchGetProjects {name:?}: expected 200, got {status} with {body}"
    );
    body["projects"][0].clone()
}

/// RULE: the first visibility update gives the project its alias whichever visibility it
/// asks for, every call and read from then on reports that same alias, and a project whose
/// visibility no call has set has none.
///
/// The rows span the sequences of visibilities a project can be put through — the two
/// values of `ProjectVisibilityType`
/// (`smithy_query(query="shape",shape="ProjectVisibilityType")`: PRIVATE, PUBLIC_READ) in
/// every order that differs for this rule: none at all, each value alone, each value
/// repeated, and both orders of the pair with a longer alternation.
#[tokio::test]
async fn the_first_visibility_update_gives_the_project_the_alias_it_then_keeps() {
    let router = emulator();

    let rows: [(&str, &[&str]); 7] = [
        ("no visibility update at all", &[]),
        ("private only", &["PRIVATE"]),
        ("private twice", &["PRIVATE", "PRIVATE"]),
        ("public only", &["PUBLIC_READ"]),
        ("public then private", &["PUBLIC_READ", "PRIVATE"]),
        ("private then public", &["PRIVATE", "PUBLIC_READ"]),
        (
            "alternating, ending private",
            &["PRIVATE", "PUBLIC_READ", "PRIVATE", "PUBLIC_READ", "PRIVATE"],
        ),
    ];

    for (index, (case, sequence)) in rows.iter().enumerate() {
        let name = format!("alias-life-{index}");
        create_project(&router, &name, json!({})).await;
        let arn = expected_arn(&format!("project/{name}"));

        // A project whose visibility nothing has set carries no alias: the member is absent
        // until the first `UpdateProjectVisibility`.
        let created = stored_project(&router, &name).await;
        assert!(
            created["publicProjectAlias"].is_null(),
            "case {case:?}: a project no call has addressed carries no alias, got {created}"
        );

        // The alias the project was given by its first visibility update. It is READ from
        // the service, never recomputed here, so the assertions can fail.
        let mut given: Option<String> = None;
        for (step, visibility) in sequence.iter().enumerate() {
            let reported = update_visibility(&router, &arn, visibility).await;
            if given.is_none() {
                let alias = reported.clone().unwrap_or_default();
                assert!(
                    !alias.is_empty(),
                    "case {case:?} step {step} ({visibility}): the first visibility update \
                     must report an alias, got {reported:?}"
                );
                given = Some(alias);
            }
            assert_eq!(
                reported, given,
                "case {case:?} step {step} ({visibility}): expected the project's alias \
                 {given:?}, got {reported:?}"
            );

            let project = stored_project(&router, &name).await;
            assert_eq!(
                project["publicProjectAlias"].as_str().map(str::to_string),
                given,
                "case {case:?} step {step} ({visibility}): BatchGetProjects must report \
                 the alias {given:?}, got {project}"
            );
            assert_eq!(
                project["projectVisibility"].as_str(),
                Some(*visibility),
                "case {case:?} step {step}: the project must report {visibility}, \
                 got {project}"
            );
        }

        // A row with no update at all ends with no alias anywhere; every other row ends
        // holding exactly the alias its first step gave it.
        assert_eq!(
            given.is_some(),
            !sequence.is_empty(),
            "case {case:?}: expected an alias={} after the sequence, got {given:?}",
            !sequence.is_empty()
        );
        let project = stored_project(&router, &name).await;
        assert_eq!(
            project["publicProjectAlias"].as_str().map(str::to_string),
            given,
            "case {case:?}: the stored project must report {given:?}, got {project}"
        );
    }
}

/// Why `alias` is not written in the form AWS writes a project identifier in — a
/// 36-character 8-4-4-4-12 lowercase-hex identifier — or `None` when it is.
///
/// The group widths are the ones AWS's own `update-project-visibility` response examples
/// show (`a1b2c3d4-5678-90ab-cdef-EXAMPLE11111`); the member itself targets
/// `NonEmptyString`
/// (`smithy_query(operation="UpdateProjectVisibility")`), which constrains only its
/// length, so this check is the test's own and not the boundary validator's.
fn alias_shape_violation(alias: &str) -> Option<String> {
    const WIDTHS: [usize; 5] = [8, 4, 4, 4, 12];
    let groups: Vec<&str> = alias.split('-').collect();
    if groups.len() != WIDTHS.len() {
        return Some(format!(
            "expected {} hyphen-separated groups, got {}",
            WIDTHS.len(),
            groups.len()
        ));
    }
    for (group, width) in groups.iter().zip(WIDTHS) {
        if group.len() != width {
            return Some(format!("expected a group of {width} characters, got {group:?}"));
        }
        if let Some(character) = group.chars().find(|c| !matches!(c, '0'..='9' | 'a'..='f')) {
            return Some(format!(
                "expected lowercase hex in every group, got {character:?} in {group:?}"
            ));
        }
    }
    None
}

/// RULE: the alias the service mints is written in the form AWS writes a project
/// identifier in — 36 characters, lowercase hex in 8-4-4-4-12 groups — which is the form
/// a client composing the public build URL out of it, or validating it, expects.
///
/// The rows span what the alias is derived from: the project it belongs to (names
/// differing in length, and in each character a project name may carry) and the
/// visibility the call that minted it asked for (both values of `ProjectVisibilityType`,
/// `smithy_query(query="shape",shape="ProjectVisibilityType")`). The alias is read back
/// through `BatchGetProjects` as well, since one derived value feeds both.
#[tokio::test]
async fn the_minted_alias_has_the_shape_of_an_aws_project_identifier() {
    let router = emulator();

    // `ProjectName`'s @pattern (`^[A-Za-z0-9][A-Za-z0-9\-_]{1,149}$`) admits a leading
    // alphanumeric character plus 1..=149 more, so this is the longest name a project
    // may carry.
    let longest = format!("Z{}", "a".repeat(149));
    let rows: [(&str, &str, &str); 6] = [
        ("shortest name, private", "ab", "PRIVATE"),
        ("shortest name, public", "ac", "PUBLIC_READ"),
        (
            "name with dash and underscore, public",
            "alias_shape-project_1",
            "PUBLIC_READ",
        ),
        ("digits only, private", "01234567890", "PRIVATE"),
        (
            "mixed case name, public",
            "AliasShapeProjectMixedCase",
            "PUBLIC_READ",
        ),
        (
            "longest name a project may carry, private",
            longest.as_str(),
            "PRIVATE",
        ),
    ];

    for (case, name, visibility) in rows {
        create_project(&router, name, json!({})).await;
        let arn = expected_arn(&format!("project/{name}"));

        let reported = update_visibility(&router, &arn, visibility).await;
        let alias = reported
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: expected an alias, got {reported:?}"));
        assert_eq!(
            alias.chars().count(),
            36,
            "case {case:?}: expected a 36-character identifier, got {alias:?}"
        );
        assert!(
            alias_shape_violation(&alias).is_none(),
            "case {case:?}: {} in the alias {alias:?}",
            alias_shape_violation(&alias).unwrap_or_default()
        );

        let project = stored_project(&router, name).await;
        assert_eq!(
            project["publicProjectAlias"].as_str(),
            Some(alias.as_str()),
            "case {case:?}: BatchGetProjects must report the same alias {alias:?}, \
             got {project}"
        );
    }
}

/// RULE: the alias belongs to the project, so a change to the project that is not about
/// its visibility leaves it exactly as it was — and two projects never share one.
#[tokio::test]
async fn the_alias_survives_other_updates_and_identifies_one_project() {
    let router = emulator();

    let mut aliases: Vec<(String, String)> = Vec::new();
    for name in ["alias-owner-one", "alias-owner-two"] {
        create_project(&router, name, json!({})).await;
        let arn = expected_arn(&format!("project/{name}"));
        let alias = update_visibility(&router, &arn, "PUBLIC_READ")
            .await
            .unwrap_or_else(|| panic!("{name}: a published project reports an alias"));

        // An UpdateProject that rewrites other members of the project: the alias is no
        // member of its input, so the project keeps the one it holds.
        let (status, updated) = call(
            &router,
            "UpdateProject",
            json!({"name": name, "description": "rewritten", "timeoutInMinutes": 20}),
        )
        .await;
        assert_eq!(
            status, 200,
            "UpdateProject {name:?}: expected 200, got {status} with {updated}"
        );
        assert_eq!(
            updated["project"]["publicProjectAlias"].as_str(),
            Some(alias.as_str()),
            "{name}: UpdateProject must report the project's alias {alias:?}, got {updated}"
        );
        let project = stored_project(&router, name).await;
        assert_eq!(
            project["publicProjectAlias"].as_str(),
            Some(alias.as_str()),
            "{name}: the project must still report {alias:?} after an unrelated update, \
             got {project}"
        );

        aliases.push((name.to_string(), alias));
    }

    let [(left_name, left), (right_name, right)] = &aliases[..] else {
        panic!("two projects were published, got {aliases:?}");
    };
    assert_ne!(
        left, right,
        "{left_name} and {right_name}: distinct projects must not share one alias"
    );
}
