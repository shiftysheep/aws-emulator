// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW `DeleteUserGroup` refuses a user group still in use.
//!
//! RULE: a user group a resource still grants access through cannot be deleted
//! (`InvalidUserGroupStateFault`, HTTP 400), and the sentence states that an attachment
//! REMAINS: its one variable part is the `UserGroupId` the request named, the attachments are
//! counted rather than named, and no replication group or serverless cache appears in it. The
//! group is left exactly as it was, so the identical call is refused the same way, and the
//! delete is served once nothing is attached.
//!
//! The rows span what the rule generalises over: how many replication groups hold the user
//! group — the count phrase does not change with the count — and the delete that follows a
//! refused one.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts. Nothing sleeps for a span: a group is waited for by LOOKING AGAIN at its status.
//! The expected sentence is written out here on purpose: a test that built it from the same
//! constant the handler reads would pass whatever that constant said.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{
    assert_refusal, params, poll_replication_group_available, poll_until, Emulator, REGION,
};

/// How ElastiCache refuses the delete of a user group that is still attached.
fn still_in_use(user_group_id: &str) -> String {
    format!(
        "User group {user_group_id} can't be deleted because it is still associated with at \
         least 1 replication group or serverless cache."
    )
}

/// Create the user group `id` holding the account's built-in user, and look again until it
/// reports `active` — the status a delete is admitted from.
async fn create_user_group(emulator: &Emulator, id: &str) {
    let created = emulator
        .call(
            "CreateUserGroup",
            &params(&[
                ("UserGroupId", id),
                ("Engine", "redis"),
                ("UserIds.member.1", state::DEFAULT_USER_ID),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the user group {id} must be created, got {} {}",
        created.status, created.body
    );
    poll_until(
        emulator,
        REGION,
        id,
        "the user group settling at active",
        "DescribeUserGroups",
        &params(&[("UserGroupId", id)]),
        |reply| reply.text("member/Status") == Some(state::USER_STATUS_ACTIVE),
    )
    .await;
}

/// Create the replication group `id` attached to `user_group`, and wait for it to settle.
async fn attached_group(emulator: &Emulator, case: &str, id: &str, user_group: &str) {
    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", id),
                ("ReplicationGroupDescription", "an RBAC-attached group"),
                ("Engine", "redis"),
                ("CacheNodeType", "cache.t3.micro"),
                // RBAC replaces the password a client would otherwise authenticate with, so
                // such a group carries encryption in transit.
                ("TransitEncryptionEnabled", "true"),
                ("NumCacheClusters", "1"),
                ("UserGroupIds.member.1", user_group),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the replication group {id} must be created, got {} {}",
        created.status, created.body
    );
    poll_replication_group_available(emulator, case, id).await;
}

#[tokio::test]
async fn a_user_group_in_use_is_refused_with_the_count_rather_than_the_resource() {
    let emulator = Emulator::new();

    // The axis: how many replication groups hold the user group.
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "a user group one replication group holds",
            "in-use-one",
            &["in-use-rg-one"],
        ),
        (
            "a user group two replication groups hold",
            "in-use-two",
            &["in-use-rg-two-a", "in-use-rg-two-b"],
        ),
        (
            "a user group three replication groups hold",
            "in-use-three",
            &[
                "in-use-rg-three-a",
                "in-use-rg-three-b",
                "in-use-rg-three-c",
            ],
        ),
    ];

    for (case, user_group, holders) in rows {
        create_user_group(&emulator, user_group).await;
        for holder in *holders {
            attached_group(&emulator, case, holder, user_group).await;
        }

        let refused = emulator
            .call("DeleteUserGroup", &params(&[("UserGroupId", user_group)]))
            .await;
        assert_refusal(
            case,
            &refused,
            400,
            "InvalidUserGroupState",
            &still_in_use(user_group),
        );
        // The refused delete changed nothing: the group is still active and the identical
        // call is refused the same way.
        let read = emulator
            .call("DescribeUserGroups", &params(&[("UserGroupId", user_group)]))
            .await;
        assert_eq!(
            read.text("member/Status"),
            Some(state::USER_STATUS_ACTIVE),
            "case {case:?}: a refused delete must leave the user group active, got {}",
            read.body
        );
        let again = emulator
            .call("DeleteUserGroup", &params(&[("UserGroupId", user_group)]))
            .await;
        assert_refusal(
            case,
            &again,
            400,
            "InvalidUserGroupState",
            &still_in_use(user_group),
        );
    }
}

#[tokio::test]
async fn a_user_group_nothing_holds_is_deleted() {
    // The control: the refusal above is the ATTACHMENT speaking, so a group of the same
    // shape that nothing holds is deleted rather than refused. (A group whose holder is
    // taken away is `user_group_associations_end_with_the_resource`'s own subject.)
    let emulator = Emulator::new();
    create_user_group(&emulator, "in-use-free").await;
    let deleted = emulator
        .call("DeleteUserGroup", &params(&[("UserGroupId", "in-use-free")]))
        .await;
    assert_eq!(
        (deleted.status, deleted.text("Status")),
        (200, Some(state::STATUS_DELETING)),
        "a user group nothing holds must be deletable, got {} {}",
        deleted.status,
        deleted.body
    );
}
