// SPDX-License-Identifier: CC0-1.0

//! What ARCHIVING a project does to its TAG set, driven end to end through the same
//! `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! An `archived` project "rejects new inference requests and mutations; its stored data
//! remains readable until it expires"
//! (`smithy_query(query="shape",shape="ProjectStatus")`), and a tagging call that writes is a
//! mutation of the resource its `resourceARN` names. So once a project is archived its tag
//! set stops being WRITABLE and stays READABLE: `TagResource` and `UntagResource` over that
//! project's ARN are refused 400 `ValidationException` — both model it
//! (`smithy_query(query="operation",operation="TagResource,UntagResource")`) — with the fixed
//! sentence "cannot modify tags of an archived project", the refused call leaves the tag set
//! exactly as it was, and `ListTagsForResource` keeps reporting it. Every other taggable
//! resource, and every project still `active`, keeps mutating.
//!
//! # What the tables below generalise over
//!
//! [`an_archived_projects_tags_stop_being_written_and_stay_readable`] crosses the two tag
//! MUTATIONS with the project lifecycle each is sent against (still active, archived), and
//! drives each mutation over several tag sets — a key the resource already carries, a key it
//! does not, several keys at once, and an empty list — so the refusal does not depend on what
//! the call would have changed.
//! [`archiving_one_project_freezes_only_that_projects_tags`] drives the same two mutations
//! against the projects of one account, one archived and the others not, so a freeze that
//! reached the wrong record fails here.

use serde_json::{json, Value};

use crate::support::{emulator, Emulator, Reply};

/// The sentence a tag mutation naming an archived project is refused with. Spelled out here
/// rather than read off the crate, so a re-wording of it fails this suite instead of following
/// it; it carries no key, no ARN and no account.
const ARCHIVED_TAGS_FROZEN: &str = "cannot modify tags of an archived project";

/// `ProjectStatus` — "The project has not been archived".
const STATUS_ACTIVE: &str = "active";

/// `ProjectStatus` — the terminal state an archive moves a project to.
const STATUS_ARCHIVED: &str = "archived";

/// `TagResource` is bound to `POST /tagResource`.
async fn tag(emu: &Emulator, resource_arn: &str, tags: &[(&str, &str)]) -> Reply {
    emu.call(
        "POST",
        "/tagResource",
        Some(json!({ "resourceARN": resource_arn, "tags": tag_list(tags) })),
    )
    .await
}

/// `UntagResource` is bound to `POST /untagResource`.
async fn untag(emu: &Emulator, resource_arn: &str, keys: &[&str]) -> Reply {
    emu.call(
        "POST",
        "/untagResource",
        Some(json!({ "resourceARN": resource_arn, "tagKeys": keys })),
    )
    .await
}

/// `ListTagsForResource` is bound to `POST /listTagsForResource`.
async fn list_tags(emu: &Emulator, resource_arn: &str) -> Reply {
    emu.call(
        "POST",
        "/listTagsForResource",
        Some(json!({ "resourceARN": resource_arn })),
    )
    .await
}

/// A `TagList` out of `(key, value)` pairs.
fn tag_list(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "key": key, "value": value }))
            .collect(),
    )
}

/// `ArchiveProject` is bound to `POST /projects/{projectIdentifier}/archive`.
async fn archive(emu: &Emulator, identifier: &str) -> Reply {
    emu.call("POST", &format!("/projects/{identifier}/archive"), None)
        .await
}

/// `GetProject` is bound to `GET /projects/{projectIdentifier}`.
async fn get_project(emu: &Emulator, identifier: &str) -> Reply {
    emu.call("GET", &format!("/projects/{identifier}"), None).await
}

/// Create a project carrying `tags` and hand back its id and ARN.
async fn given_project(emu: &Emulator, name: &str, tags: &[(&str, &str)]) -> (String, String) {
    let reply = emu
        .call(
            "POST",
            "/projects",
            Some(json!({ "name": name, "tags": tag_list(tags) })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: CreateProject must be accepted, got {} {:?}",
        reply.status, reply.body
    );
    (reply.text("id"), reply.text("arn"))
}

/// The tags a listing reported, sorted by key so two listings of one set compare equal.
async fn tags_of(case: &str, emu: &Emulator, resource_arn: &str) -> Vec<(String, String)> {
    let reply = list_tags(emu, resource_arn).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: an archived project's tags stay readable, so ListTagsForResource must \
         answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let listed = reply.get("tags");
    let rows = listed.as_array().unwrap_or_else(|| {
        panic!(
            "case {case:?}: tags must be a present array, got {:?}",
            reply.body
        )
    });
    let mut pairs: Vec<(String, String)> = rows
        .iter()
        .map(|row| {
            let key = row
                .get("key")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: a tag has no key: {row:?}"))
                .to_string();
            let value = row
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: a tag has no value: {row:?}"))
                .to_string();
            (key, value)
        })
        .collect();
    pairs.sort();
    pairs
}

/// That one answer is the refusal this suite is about.
fn assert_frozen(case: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?} {:?}",
        reply.status,
        reply.error,
        reply.body
    );
    let stated = reply.get("message");
    assert_eq!(
        stated.as_str(),
        Some(ARCHIVED_TAGS_FROZEN),
        "case {case:?}: expected {ARCHIVED_TAGS_FROZEN:?}, got {stated:?}"
    );
}

/// RULE: an archived project's tag set stops being written and stays readable, whatever the
/// call would have changed; the same calls on a project still active are served.
#[tokio::test]
async fn an_archived_projects_tags_stop_being_written_and_stay_readable() {
    let emu = emulator();
    // The tags the create carried, which is the set every row below starts from.
    let created = [("owner", "ops"), ("tier", "gold")];

    // (case, the tags a TagResource would associate, the keys an UntagResource would remove)
    let mutations = [
        (
            "a key the project already carries",
            vec![("tier", "silver")],
            vec!["tier"],
        ),
        (
            "a key the project does not carry",
            vec![("team", "platform")],
            vec!["team"],
        ),
        (
            "several keys at once",
            vec![("team", "platform"), ("owner", "sre")],
            vec!["owner", "tier"],
        ),
        ("an empty list", vec![], vec![]),
    ];

    for (mutation_case, applied, removed) in mutations {
        // Each row gets its OWN pair of projects, so one row's accepted mutation is never
        // what the next row's refusal is measured against.
        let (active_id, active_arn) =
            given_project(&emu, &format!("tag freeze active {mutation_case}"), &created).await;
        let (archived_id, archived_arn) =
            given_project(&emu, &format!("tag freeze archived {mutation_case}"), &created).await;
        let archived = archive(&emu, &archived_id).await;
        assert_eq!(
            (archived.status, archived.text("status").as_str()),
            (200, STATUS_ARCHIVED),
            "case {mutation_case:?}: the archive must be accepted, got {} {:?}",
            archived.status,
            archived.body
        );

        let before = tags_of(mutation_case, &emu, &archived_arn).await;

        // The archived project refuses both mutations and keeps its tags.
        let refused_tag = tag(&emu, &archived_arn, &applied).await;
        assert_frozen(
            &format!("TagResource {mutation_case} on an archived project"),
            &refused_tag,
        );
        let refused_untag = untag(&emu, &archived_arn, &removed).await;
        assert_frozen(
            &format!("UntagResource {mutation_case} on an archived project"),
            &refused_untag,
        );
        let after = tags_of(mutation_case, &emu, &archived_arn).await;
        assert_eq!(
            after, before,
            "case {mutation_case:?}: a refused mutation leaves the tag set untouched, expected \
             {before:?}, got {after:?}"
        );

        // The project is still archived: the refusal wrote nothing.
        let read = get_project(&emu, &archived_id).await;
        assert_eq!(
            read.text("status"),
            STATUS_ARCHIVED,
            "case {mutation_case:?}: the project must still read back {STATUS_ARCHIVED:?}, got \
             {:?}",
            read.body
        );

        // The SAME calls on a project still active are served, and the tag set moves.
        let accepted_tag = tag(&emu, &active_arn, &applied).await;
        assert_eq!(
            accepted_tag.status, 200,
            "case {mutation_case:?}: TagResource on an active project is served, got {} {:?}",
            accepted_tag.status, accepted_tag.body
        );
        let accepted_untag = untag(&emu, &active_arn, &removed).await;
        assert_eq!(
            accepted_untag.status, 200,
            "case {mutation_case:?}: UntagResource on an active project is served, got {} {:?}",
            accepted_untag.status, accepted_untag.body
        );
        let live = tags_of(mutation_case, &emu, &active_arn).await;
        let expected: Vec<(String, String)> = {
            let mut pairs: Vec<(String, String)> = created
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            for (key, value) in &applied {
                match pairs.iter_mut().find(|held| held.0 == *key) {
                    Some(held) => held.1 = (*value).to_string(),
                    None => pairs.push(((*key).to_string(), (*value).to_string())),
                }
            }
            pairs.retain(|(key, _)| !removed.contains(&key.as_str()));
            pairs.sort();
            pairs
        };
        assert_eq!(
            live, expected,
            "case {mutation_case:?}: an active project's tags take the mutation, expected \
             {expected:?}, got {live:?}"
        );
        let still_active = get_project(&emu, &active_id).await.text("status");
        assert_eq!(
            still_active, STATUS_ACTIVE,
            "case {mutation_case:?}: the control project must still be {STATUS_ACTIVE:?}, got \
             {still_active:?}"
        );
    }
}

/// RULE: the freeze belongs to the ONE project the archive moved — every other project of the
/// account keeps mutating, whichever of them was archived.
#[tokio::test]
async fn archiving_one_project_freezes_only_that_projects_tags() {
    let emu = emulator();
    let created = [("owner", "ops")];
    // Three projects of one account, so the row that archives the middle one proves the
    // freeze is not keyed by creation order.
    let mut projects = Vec::new();
    for index in 0..3 {
        projects.push(given_project(&emu, &format!("freeze scope {index}"), &created).await);
    }

    // (case, which project this row archives)
    let rows = [
        ("the first project", 0usize),
        ("the middle project", 1usize),
        ("the last project", 2usize),
    ];

    for (case, frozen) in rows {
        let archived = archive(&emu, &projects[frozen].0).await;
        assert_eq!(
            archived.status, 200,
            "case {case:?}: the archive must be accepted, got {} {:?}",
            archived.status, archived.body
        );
        for (index, (identifier, arn)) in projects.iter().enumerate() {
            let row = format!("{case} / project {index}");
            // Every project this loop has already archived stays frozen, so the expectation
            // is read off the project's own reported status rather than off the index.
            let status = get_project(&emu, identifier).await.text("status");
            let reply = tag(&emu, arn, &[("tier", "gold")]).await;
            if status == STATUS_ARCHIVED {
                assert_frozen(&row, &reply);
            } else {
                assert_eq!(
                    reply.status, 200,
                    "case {row:?}: a project that is {status:?} keeps mutating, got {} {:?}",
                    reply.status, reply.body
                );
            }
        }
    }
}
