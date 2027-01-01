// SPDX-License-Identifier: CC0-1.0

//! Updating an `AppInstance`, an `AppInstanceUser` and an `AppInstanceBot`, end to end
//! over HTTP.
//!
//! The RULE pinned here: an update REPLACES the stored `Name` and `Metadata` and stamps
//! the resource's last-updated instant at or after its created instant, which never
//! moves; and each resource reports a last-updated instant exactly where AWS reports one
//! — an `AppInstance` only once it has actually been updated, an `AppInstanceUser` and an
//! `AppInstanceBot` from the moment they are created.
//!
//! The table spans what the rule generalises over: EVERY resource kind of this service an
//! update writes that required pair to, the value and size of the pair being written
//! (short text, an emptied metadata, each kind's OWN modelled length bounds — its maximum
//! name, and an emptied name where its minimum allows one — and non-ASCII text), and HOW
//! MANY updates a resource has had (never, once, three times).
//!
//! The model binds a fourth `Update*` operation, `UpdateAppInstanceUserEndpoint`
//! (`smithy_query(query="digest")`), which is not a row here because it writes a
//! different pair — an OPTIONAL `Name` and `AllowMessages`, keyed by a user ARN and an
//! endpoint id rather than by one resource ARN — and is pinned in
//! `tests/all/user_endpoint_registration.rs`.

use serde_json::{json, Value};

use crate::app_instance_bots::bot;
use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The resources of this service an update operation writes the required `Name`/`Metadata`
/// pair to, each with the URI space, the response member and the describe path the model
/// binds for it.
///
/// Source: `smithy_query(query="operation",operation="UpdateAppInstance,UpdateAppInstanceUser,UpdateAppInstanceBot")`
/// — `PUT /app-instances/{AppInstanceArn}`, `PUT /app-instance-users/{AppInstanceUserArn}`
/// and `PUT /app-instance-bots/{AppInstanceBotArn}`, each carrying `Name` and `Metadata`
/// as `@required` members and each answering 200 with the updated resource's ARN.
// Every variant is named for the modelled SHAPE it stands for, and every shape of this
// service's resources is spelled `AppInstance…`, so the shared prefix is the model's and
// not a naming slip: a case label printed from this enum has to be the shape name a reader
// can look up.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    AppInstance,
    AppInstanceUser,
    AppInstanceBot,
}

/// Every kind above, so a table over them cannot silently leave one out.
const KINDS: [Kind; 3] = [Kind::AppInstance, Kind::AppInstanceUser, Kind::AppInstanceBot];

impl Kind {
    /// The collection segment both the update and the describe route hang off.
    fn space(self) -> &'static str {
        match self {
            Self::AppInstance => "app-instances",
            Self::AppInstanceUser => "app-instance-users",
            Self::AppInstanceBot => "app-instance-bots",
        }
    }

    /// The ARN member the update's response and the describe's body carry.
    fn arn_member(self) -> &'static str {
        match self {
            Self::AppInstance => "AppInstanceArn",
            Self::AppInstanceUser => "AppInstanceUserArn",
            Self::AppInstanceBot => "AppInstanceBotArn",
        }
    }

    /// The member the describe response wraps the resource in.
    fn described_member(self) -> &'static str {
        match self {
            Self::AppInstance => "AppInstance",
            Self::AppInstanceUser => "AppInstanceUser",
            Self::AppInstanceBot => "AppInstanceBot",
        }
    }

    /// The longest `Name` an update of this kind accepts, read off that member's own
    /// modelled length bound.
    ///
    /// Source: `smithy_query(query="operation",operation="UpdateAppInstance,UpdateAppInstanceUser,UpdateAppInstanceBot")`
    /// — `NonEmptyResourceName` (len 1..256) on an `AppInstance`, `UserName` (len 1..100,
    /// pattern `\S`) on an `AppInstanceUser` and `ResourceName` (len 0..256) on an
    /// `AppInstanceBot`.
    fn max_name_len(self) -> usize {
        match self {
            Self::AppInstance | Self::AppInstanceBot => 256,
            Self::AppInstanceUser => 100,
        }
    }

    /// Whether an update of this kind accepts an EMPTY `Name`, from that member's own
    /// modelled minimum length: only `ResourceName` on an `AppInstanceBot` has a minimum
    /// of 0, while an `AppInstance`'s `NonEmptyResourceName` and an `AppInstanceUser`'s
    /// `UserName` both start at 1 (the same source as [`Kind::max_name_len`]).
    fn allows_empty_name(self) -> bool {
        match self {
            Self::AppInstance | Self::AppInstanceUser => false,
            Self::AppInstanceBot => true,
        }
    }

    /// Whether a resource of this kind already carries a last-updated instant before
    /// anything has updated it: an `AppInstanceUser` and an `AppInstanceBot` are stamped
    /// when they are created, an `AppInstance` only when it is updated.
    fn stamped_at_creation(self) -> bool {
        match self {
            Self::AppInstance => false,
            Self::AppInstanceUser | Self::AppInstanceBot => true,
        }
    }
}

/// `PUT` the resource's update route with the required `Name`/`Metadata` pair.
async fn update(
    emulator: &Emulator,
    kind: Kind,
    arn: &str,
    name: &str,
    metadata: &str,
) -> (u16, Value) {
    emulator
        .call(
            "PUT",
            &format!("/{}/{}", kind.space(), uri_encode(arn)),
            Some(json!({ "Name": name, "Metadata": metadata })),
        )
        .await
}

/// `GET` the resource and return the resource object the response wraps.
async fn describe(emulator: &Emulator, kind: Kind, arn: &str) -> (u16, Value) {
    let (status, body) = emulator
        .call("GET", &format!("/{}/{}", kind.space(), uri_encode(arn)), None)
        .await;
    let resource = body
        .get(kind.described_member())
        .cloned()
        .unwrap_or(Value::Null);
    (status, resource)
}

/// One row: the pair written by each successive update of one resource.
struct UpdateCase {
    label: &'static str,
    /// `(Name, Metadata)` per update, in order; an empty slice is a resource nobody
    /// updates.
    writes: Vec<(String, String)>,
}

fn cases(kind: Kind) -> Vec<UpdateCase> {
    // The bounds come from the model, each kind at its OWN `Name` bounds
    // ([`Kind::max_name_len`], [`Kind::allows_empty_name`]); `Metadata` is len 0..1024 on
    // all three updates. Source: `smithy_query(query="operation",
    // operation="UpdateAppInstance,UpdateAppInstanceUser,UpdateAppInstanceBot")`.
    let mut cases = vec![
        UpdateCase {
            label: "never updated",
            writes: Vec::new(),
        },
        UpdateCase {
            label: "one short update",
            writes: vec![("renamed".to_string(), "m1".to_string())],
        },
        UpdateCase {
            label: "metadata emptied",
            writes: vec![("still-named".to_string(), String::new())],
        },
        UpdateCase {
            label: "at the length bounds",
            writes: vec![("n".repeat(kind.max_name_len()), "d".repeat(1024))],
        },
        UpdateCase {
            label: "non-ASCII text, three times over",
            writes: vec![
                ("café-一".to_string(), "métadonnées".to_string()),
                ("café-二".to_string(), "メタデータ".to_string()),
                ("café-三".to_string(), "m3".to_string()),
            ],
        },
    ];
    // The bottom of the kind's own `Name` bound, for the one kind whose `Name` may be
    // empty: an update writes the empty name just as it writes any other.
    if kind.allows_empty_name() {
        cases.push(UpdateCase {
            label: "name emptied",
            writes: vec![(String::new(), "m-empty-name".to_string())],
        });
    }
    cases
}

/// RULE: an update replaces the stored `Name`/`Metadata` and stamps a last-updated
/// instant at or after the created instant, which no update ever moves; before any
/// update, a last-updated instant is reported exactly for the kinds AWS stamps at
/// creation.
#[tokio::test]
async fn an_update_replaces_the_stored_pair_and_stamps_a_last_updated_instant() {
    let emulator = Emulator::new();

    for kind in KINDS {
        for (index, case) in cases(kind).into_iter().enumerate() {
            let label = case.label;
            let token = format!("tok-upd-{kind:?}-{index}");
            let instance = emulator.app_instance("update-parent", &token).await;
            let arn = match kind {
                Kind::AppInstance => instance,
                Kind::AppInstanceUser => {
                    emulator
                        .user(&instance, &format!("u{index}"), &format!("{token}-user"))
                        .await
                }
                Kind::AppInstanceBot => {
                    bot(
                        &emulator,
                        &instance,
                        &format!("{token}-bot"),
                        &format!("b{index}"),
                    )
                    .await
                }
            };

            let (status, before) = describe(&emulator, kind, &arn).await;
            assert_eq!(
                status, 200,
                "case {kind:?}/{label:?}: expected the fresh resource to describe, got \
                 {status} {before:?}"
            );
            let created = before["CreatedTimestamp"].as_f64();
            assert!(
                created.is_some(),
                "case {kind:?}/{label:?}: expected a created instant, got {before:?}"
            );
            let stamped_before = before["LastUpdatedTimestamp"].as_f64();
            assert_eq!(
                stamped_before.is_some(),
                kind.stamped_at_creation(),
                "case {kind:?}/{label:?}: expected a last-updated instant before any update \
                 = {}, got {stamped_before:?}",
                kind.stamped_at_creation()
            );

            let mut previous_update: Option<f64> = stamped_before;
            for (name, metadata) in &case.writes {
                let (status, body) = update(&emulator, kind, &arn, name, metadata).await;
                assert_eq!(
                    status, 200,
                    "case {kind:?}/{label:?}: expected the update to answer 200, got \
                     {status} {body:?}"
                );
                assert_eq!(
                    body[kind.arn_member()].as_str(),
                    Some(arn.as_str()),
                    "case {kind:?}/{label:?}: expected the update to answer with {arn:?}, \
                     got {body:?}"
                );

                let (status, after) = describe(&emulator, kind, &arn).await;
                assert_eq!(
                    status, 200,
                    "case {kind:?}/{label:?}: expected the updated resource to describe, \
                     got {status} {after:?}"
                );
                assert_eq!(
                    after["Name"].as_str(),
                    Some(name.as_str()),
                    "case {kind:?}/{label:?}: expected Name {name:?} after the update, got {:?}",
                    after["Name"]
                );
                assert_eq!(
                    after["Metadata"].as_str(),
                    Some(metadata.as_str()),
                    "case {kind:?}/{label:?}: expected Metadata {metadata:?} after the \
                     update, got {:?}",
                    after["Metadata"]
                );
                assert_eq!(
                    after["CreatedTimestamp"].as_f64(),
                    created,
                    "case {kind:?}/{label:?}: an update must not move the created instant \
                     {created:?}, got {:?}",
                    after["CreatedTimestamp"]
                );

                let updated = after["LastUpdatedTimestamp"].as_f64();
                assert!(
                    updated.is_some_and(|at| created.is_some_and(|born| at >= born)),
                    "case {kind:?}/{label:?}: expected a last-updated instant at or after \
                     the created instant {created:?}, got {updated:?}"
                );
                assert!(
                    previous_update.is_none_or(|before| {
                        updated.is_some_and(|after| after >= before)
                    }),
                    "case {kind:?}/{label:?}: expected the last-updated instant to never \
                     move backwards from {previous_update:?}, got {updated:?}"
                );
                previous_update = updated;
            }

            // A resource nobody wrote to still reports a last-updated instant only
            // where its kind is stamped at creation; one that was written to carries the
            // stamp of its last write.
            let (status, finally) = describe(&emulator, kind, &arn).await;
            let expected_stamp = kind.stamped_at_creation() || !case.writes.is_empty();
            assert_eq!(
                (status, finally["LastUpdatedTimestamp"].as_f64().is_some()),
                (200, expected_stamp),
                "case {kind:?}/{label:?}: expected a last-updated instant = \
                 {expected_stamp} after {} write(s), got {finally:?}",
                case.writes.len()
            );
        }
    }
}

/// RULE: an update keyed by an ARN this service does not hold changes nothing and is
/// refused — with the `NotFound` absence, or, where the ARN is spelled in an app instance's
/// IDENTITY space, with the one permanent refusal that says nothing about what is there.
#[tokio::test]
async fn updating_an_arn_the_service_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("update-absent", "tok-upd-absent").await;
    let user = emulator.user(&instance, "present", "tok-upd-absent-user").await;
    let live_bot = bot(&emulator, &instance, "tok-upd-absent-bot", "present-bot").await;

    // Rows: each kind addressed with an ARN of the right shape that names nothing, and
    // with ANOTHER kind's live ARN — neither is a resource of the addressed space. Each
    // carries the `(status, Code)` its addressed resource earns: an ARN spelled in one of
    // the two IDENTITY spaces (a user's, a bot's) earns the permanent refusal whatever is
    // there, every other unresolvable ARN the reported absence.
    let rows: Vec<(&str, Kind, String, (u16, &str))> = vec![
        (
            "an app instance that never existed",
            Kind::AppInstance,
            format!("{instance}x"),
            (400, "NotFound"),
        ),
        (
            "a user that never existed",
            Kind::AppInstanceUser,
            format!("{user}x"),
            (403, "Forbidden"),
        ),
        (
            "a user ARN in the app-instance space",
            Kind::AppInstance,
            user.clone(),
            (400, "NotFound"),
        ),
        (
            "an app instance ARN in the user space",
            Kind::AppInstanceUser,
            instance.clone(),
            (400, "NotFound"),
        ),
        (
            "a bot that never existed",
            Kind::AppInstanceBot,
            format!("{live_bot}x"),
            (403, "Forbidden"),
        ),
        (
            "a bot ARN in the app-instance space",
            Kind::AppInstance,
            live_bot.clone(),
            (400, "NotFound"),
        ),
        (
            "an app instance ARN in the bot space",
            Kind::AppInstanceBot,
            instance.clone(),
            (400, "NotFound"),
        ),
    ];

    for (label, kind, arn, expected) in rows {
        let (status, body) = update(&emulator, kind, &arn, "rename", "md").await;
        assert_eq!(
            (status, body["Code"].as_str()),
            (expected.0, Some(expected.1)),
            "case {label:?}: expected {expected:?} for {arn:?}, got {status} {body:?}"
        );
    }

    // Nothing was renamed by the refusals: every live resource still carries what created
    // it, and none has gained a last-updated instant it should not have.
    for (kind, arn, name) in [
        (Kind::AppInstance, instance.as_str(), "update-absent"),
        (Kind::AppInstanceUser, user.as_str(), "present"),
        (Kind::AppInstanceBot, live_bot.as_str(), "present-bot"),
    ] {
        let (status, described) = describe(&emulator, kind, arn).await;
        assert_eq!(
            (status, described["Name"].as_str()),
            (200, Some(name)),
            "case {kind:?}: expected {arn:?} untouched by the refusals, got {described:?}"
        );
        assert_eq!(
            described["LastUpdatedTimestamp"].as_f64().is_some(),
            kind.stamped_at_creation(),
            "case {kind:?}: a refused update must leave the last-updated instant as \
             creation left it, got {described:?}"
        );
    }
}
