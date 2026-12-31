// SPDX-License-Identifier: CC0-1.0

//! The CANONICAL form of `User$AccessString`, and the `default` user's ACL membership,
//! end to end over the wire.
//!
//! Every case drives the SAME path a client does: an `awsJson1_1` `POST /` with
//! `X-Amz-Target: AmazonMemoryDB.<Operation>` through the multi-service router (the
//! shared harness in `cluster_lifecycle`), so what is asserted is the emulator's HTTP
//! behaviour and not a handler called directly.
//!
//! The rules under test, each over a SET of inputs rather than one recorded request:
//!
//! * MemoryDB stores the access string in the canonical form of the Redis OSS / Valkey
//!   ACL rule list, which always states BOTH permissions the engine holds a default
//!   for: the pub/sub channel permission (`resetchannels` when the string names none)
//!   and the command permission BASELINE — the command section opens with the full-set
//!   rule (`+@all`/`allcommands` or `-@all`/`nocommands`) that the command and category
//!   rules after it modify, so a string whose command rules do not begin with one gets
//!   the engine's `-@all`. Each RULE is canonical too: a key-permission selector that
//!   grants both read and write (`%RW~<pattern>`) permits exactly what the plain pattern
//!   permits, so it is stored as `~<pattern>`, while a selector that NARROWS the access
//!   (`%R~`, `%W~`) is kept. Every echo path of a stored user reports that one stored
//!   form: `CreateUser`, `DescribeUsers`, `UpdateUser` and `DeleteUser`.
//! * `MinimumEngineVersion` is DERIVED from what a user is: a rule list using a
//!   key-permission selector needs the engine release that introduced them — recorded
//!   from the string the WRITE supplied, since the canonical form may collapse a selector
//!   that permits exactly what a plain pattern does — a user of plain key patterns needs
//!   none, and an ACL reports the greatest requirement among its members, so rewriting a
//!   member's access string moves both.
//! * The canonical form is a FIXED POINT: sending a string that is already canonical
//!   stores it unchanged, so a client that re-applies what it read back sees no drift.
//! * The built-in `default` user is a member of the built-in `open-access` ACL and of no
//!   other, so both write paths of an ACL's membership refuse to put it in another ACL —
//!   and an ACL created without `UserNames` has an EMPTY membership, which is what every
//!   path reporting that ACL says.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_memorydb_amazonmemorydb::state::{
    DEFAULT_CHANNEL_RULE, DEFAULT_COMMAND_RULE, DEFAULT_USER_ACCESS_STRING, DEFAULT_USER_NAME,
    MIN_PASSWORD_LEN, OPEN_ACCESS_ACL_NAME,
};
use smithy_server_runtime::MultiServiceRouter;

// The suite-wide harness: ONE SigV4 request builder, ONE router constructor and ONE
// error-code reader for every suite in this crate.
use crate::cluster_lifecycle::{call, error_code, ok, router};
use crate::user_lifecycle::{create_user, password_mode, password_of_length};

/// Longer than the service's `SETTLE_AFTER`, so a transition the clock owes a user or an
/// ACL is certainly due by the time the test looks again. The emulator stores the due
/// instant and never sleeps; this blocks the test thread rather than awaiting, because
/// the workspace's `tokio` is declared without the `time` feature.
const PAST_SETTLE: Duration = Duration::from_millis(700);

/// The error message AWS answers an attempt to put the built-in user in another ACL
/// with, as the recorded `CreateACL` refusal carries it.
const DEFAULT_USER_MEMBERSHIP_MESSAGE: &str = "default user can't be added to another ACL.";

/// One row of the canonical-form table: the access string as the request sends it, and
/// the form the service stores and reports for it.
struct Canonical {
    sent: &'static str,
    canonical: &'static str,
}

/// The table: the rows differ in whether the string states its channel permission, in
/// which keyword it states it with, in whether its command section opens with a full-set
/// rule and in which spelling of one, in how many command rules follow it, in how many
/// key patterns precede it, in whether the string carries any command rule at all, and
/// in how it is spaced. Every rule named here is of the Redis OSS / Valkey ACL syntax
/// `User$AccessString` carries (`smithy_query(query="doc",shape="com.amazonaws.memorydb#User",member="AccessString")`
/// types it as a plain string: the syntax is the engine's).
fn canonical_forms() -> Vec<Canonical> {
    vec![
        // A granted category with no baseline stated: the engine's `-@all` opens the
        // command section.
        Canonical {
            sent: "on ~app:* resetchannels +@read",
            canonical: "on ~app:* resetchannels -@all +@read",
        },
        // Neither default stated, and the key pattern spelled with a second colon.
        Canonical {
            sent: "on ~app::* +@read",
            canonical: "on ~app::* resetchannels -@all +@read",
        },
        // The command section opens with a full-set rule already: only the channel
        // default is missing.
        Canonical {
            sent: "on ~* +@all",
            canonical: "on ~* resetchannels +@all",
        },
        // Both permissions stated: returned exactly as sent.
        Canonical {
            sent: "on ~* &* +@all",
            canonical: "on ~* &* +@all",
        },
        // Several key patterns and several granted commands: ONE baseline, in front of
        // the first command rule.
        Canonical {
            sent: "off ~key1 ~key2 +get +set",
            canonical: "off ~key1 ~key2 resetchannels -@all +get +set",
        },
        // A denied category is a modification of the baseline too, not a baseline.
        Canonical {
            sent: "on ~* &news:* -@admin",
            canonical: "on ~* &news:* -@all -@admin",
        },
        // No command rule at all: both defaults go at the end, in the canonical order.
        Canonical {
            sent: "on ~*",
            canonical: "on ~* resetchannels -@all",
        },
        // The keyword spellings of the two defaults are the defaults: nothing is added.
        Canonical {
            sent: "on ~* allchannels nocommands",
            canonical: "on ~* allchannels nocommands",
        },
        // `allcommands` is the keyword spelling of `+@all`, so it is a baseline as well.
        Canonical {
            sent: "off ~app:* resetchannels allcommands",
            canonical: "off ~app:* resetchannels allcommands",
        },
        // A baseline the caller stated itself, with the grant it modifies after it.
        Canonical {
            sent: "on ~* &* -@all +@write",
            canonical: "on ~* &* -@all +@write",
        },
        // Extra whitespace is not part of a rule list.
        Canonical {
            sent: "on   ~metrics:*    +@read   +mget",
            canonical: "on ~metrics:* resetchannels -@all +@read +mget",
        },
        // A key-permission selector granting BOTH read and write permits exactly what the
        // plain pattern permits, so the canonical form is the plain pattern.
        Canonical {
            sent: "on %RW~cart:* +@all",
            canonical: "on ~cart:* resetchannels +@all",
        },
        // The same selector written the other way round, lower case, beside a plain
        // pattern and a channel rule of its own.
        Canonical {
            sent: "on %wr~orders:* ~cart:* &* +@all",
            canonical: "on ~orders:* ~cart:* &* +@all",
        },
        // Several selectors in one string, each collapsed where it stands.
        Canonical {
            sent: "on %RW~a:* %rw~b:* +@read",
            canonical: "on ~a:* ~b:* resetchannels -@all +@read",
        },
        // A selector that NARROWS the access grants less than the plain pattern, so it is
        // kept exactly as the caller wrote it.
        Canonical {
            sent: "on %R~orders:* &* +@read",
            canonical: "on %R~orders:* &* -@all +@read",
        },
        Canonical {
            sent: "on %W~orders:* %R~audit:* +@all",
            canonical: "on %W~orders:* %R~audit:* resetchannels +@all",
        },
    ]
}

/// `CreateUser` with `name`, one password and `access_string`.
fn create_user_body(name: &str, access_string: &str) -> Value {
    json!({
        "UserName": name,
        "AccessString": access_string,
        "AuthenticationMode": password_mode(&[&password_of_length(MIN_PASSWORD_LEN)]),
    })
}

/// The single user `DescribeUsers` reports for `name`.
async fn described_user(router: &MultiServiceRouter, name: &str, case: &str) -> Value {
    let body = ok(router, "DescribeUsers", &json!({ "UserName": name }), case).await;
    body["Users"][0].clone()
}

/// Every echo path of a stored user reports the one canonical access string: the create
/// that stored it, the describe that reads it, the update that replaced it and the
/// delete that answers with the user as it last was.
#[tokio::test]
async fn every_user_echo_path_reports_the_canonical_access_string() {
    let router = router();
    let rows = canonical_forms();

    // Create one user per row, and read it straight back.
    for (index, row) in rows.iter().enumerate() {
        let case = row.sent;
        let name = format!("canonical-{index}");
        let created = ok(&router, "CreateUser", &create_user_body(&name, case), case).await;
        assert_eq!(
            created["User"]["AccessString"],
            json!(row.canonical),
            "case {case:?}: expected CreateUser to store {:?}, got {created}",
            row.canonical
        );
        let described = described_user(&router, &name, case).await;
        assert_eq!(
            described["AccessString"],
            json!(row.canonical),
            "case {case:?}: expected DescribeUsers to report {:?}, got {described}",
            row.canonical
        );
    }

    // Update each user to the NEXT row's string, so the canonicalisation runs on the
    // update path over the whole table too, and read it back again.
    for (index, row) in rows.iter().enumerate() {
        let next = &rows[(index + 1) % rows.len()];
        let case = format!("{} -> {}", row.sent, next.sent);
        let name = format!("canonical-{index}");
        let updated = ok(
            &router,
            "UpdateUser",
            &json!({ "UserName": name, "AccessString": next.sent }),
            &case,
        )
        .await;
        assert_eq!(
            updated["User"]["AccessString"],
            json!(next.canonical),
            "case {case:?}: expected UpdateUser to store {:?}, got {updated}",
            next.canonical
        );
        let described = described_user(&router, &name, &case).await;
        assert_eq!(
            described["AccessString"],
            json!(next.canonical),
            "case {case:?}: expected DescribeUsers to report {:?}, got {described}",
            next.canonical
        );
    }

    // The clock owes every updated user `active` again; once it is due, the delete
    // answers with the user as it last was — carrying the same stored form.
    std::thread::sleep(PAST_SETTLE);
    for (index, row) in rows.iter().enumerate() {
        let next = &rows[(index + 1) % rows.len()];
        let case = format!("delete {}", row.sent);
        let name = format!("canonical-{index}");
        let deleted = ok(&router, "DeleteUser", &json!({ "UserName": name }), &case).await;
        assert_eq!(
            deleted["User"]["AccessString"],
            json!(next.canonical),
            "case {case:?}: expected DeleteUser to answer with {:?}, got {deleted}",
            next.canonical
        );
    }
}

/// The canonical form is a FIXED POINT: a request sending a string the service itself
/// reported stores it unchanged, so a client re-applying what it read sees no drift —
/// and the access string of the built-in user is already canonical.
#[tokio::test]
async fn the_canonical_form_is_a_fixed_point() {
    let router = router();
    for (index, row) in canonical_forms().iter().enumerate() {
        let case = row.canonical;
        let name = format!("fixed-point-{index}");
        let created = ok(&router, "CreateUser", &create_user_body(&name, case), case).await;
        assert_eq!(
            created["User"]["AccessString"],
            json!(row.canonical),
            "case {case:?}: an already canonical string must be stored unchanged, got \
             {created}"
        );
        // And the canonical form states both defaults, whichever rules it states them
        // with: a form carrying neither keyword could not be a fixed point.
        let rules: Vec<&str> = row.canonical.split(' ').collect();
        assert!(
            rules
                .iter()
                .any(|rule| rule.starts_with('&') || *rule == DEFAULT_CHANNEL_RULE
                    || *rule == "allchannels"),
            "case {case:?}: the canonical form states the channel permission, got {rules:?}"
        );
        assert!(
            rules.iter().any(|rule| *rule == DEFAULT_COMMAND_RULE
                || *rule == "+@all"
                || *rule == "allcommands"
                || *rule == "nocommands"),
            "case {case:?}: the canonical form states the command baseline, got {rules:?}"
        );
    }

    let case = DEFAULT_USER_NAME;
    let builtin = described_user(&router, DEFAULT_USER_NAME, case).await;
    assert_eq!(
        builtin["AccessString"],
        json!(DEFAULT_USER_ACCESS_STRING),
        "case {case:?}: the built-in user's access string is already canonical, got \
         {builtin}"
    );
}

/// The engine release that introduced the ACL key-permission selectors (`%R~`, `%W~`):
/// MemoryDB's RBAC gained them with the 7.0 engine line, so a user whose rule list uses
/// one cannot be applied by an older engine. Spelled out here rather than read from the
/// crate under test, and checked below against the catalog `DescribeEngineVersions`
/// publishes.
const KEY_PERMISSION_ENGINE_VERSION: &str = "7.0";

/// The requirement a user of PLAIN key patterns carries: MemoryDB has supported ACL users
/// since its earliest engine line, which is the one this service's catalog opens with.
const BASELINE_ENGINE_VERSION: &str = "6.2";

/// One row of the minimum-engine-version table: the access string a user is given, and
/// the version that user — and any ACL holding it — must then report.
struct Requirement {
    case: &'static str,
    access_string: &'static str,
    minimum: &'static str,
}

/// The table: the rows differ in which key-permission selector the string uses, whether
/// the selector is the one the canonical form collapses, how many key rules there are,
/// and where in the string they sit.
const REQUIREMENTS: &[Requirement] = &[
    Requirement {
        case: "a read-only key selector",
        access_string: "on %R~orders:* &* +@read",
        minimum: KEY_PERMISSION_ENGINE_VERSION,
    },
    Requirement {
        case: "a write-only key selector",
        access_string: "on %W~orders:* &* +@all",
        minimum: KEY_PERMISSION_ENGINE_VERSION,
    },
    Requirement {
        case: "a narrowing selector beside a plain pattern",
        access_string: "on ~cart:* %R~audit:* &* +@all",
        minimum: KEY_PERMISSION_ENGINE_VERSION,
    },
    Requirement {
        case: "plain key patterns only",
        access_string: "on ~orders:* &* +@read",
        minimum: BASELINE_ENGINE_VERSION,
    },
    Requirement {
        case: "every key",
        access_string: "on ~* &* +@all",
        minimum: BASELINE_ENGINE_VERSION,
    },
    Requirement {
        // The read-and-write selector permits exactly what the plain pattern does, so the
        // canonical form stores the plain pattern — but the rule list the user was GIVEN
        // still needed the release that can read a selector.
        case: "a read-and-write selector the canonical form collapses",
        access_string: "on %RW~cart:* &* +@all",
        minimum: KEY_PERMISSION_ENGINE_VERSION,
    },
];

/// The `MinimumEngineVersion` of the single user `DescribeUsers` reports for `name`.
async fn user_minimum(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    described_user(router, name, case).await["MinimumEngineVersion"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a MinimumEngineVersion for {name}"))
        .to_string()
}

/// The `MinimumEngineVersion` the ACL `name` reports.
async fn acl_minimum(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let body = ok(router, "DescribeACLs", &json!({ "ACLName": name }), case).await;
    body["ACLs"][0]["MinimumEngineVersion"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a MinimumEngineVersion in {body}"))
        .to_string()
}

/// `User$MinimumEngineVersion` is DERIVED from the user's stored access string — a
/// key-permission selector needs the engine release that introduced them, plain key
/// patterns need only the earliest — and `ACL$MinimumEngineVersion` is the GREATEST
/// requirement among the ACL's members, so rewriting a member's string moves both.
#[tokio::test]
async fn the_minimum_engine_version_follows_the_access_string() {
    let router = router();

    // Both versions the rows name are releases this service actually publishes, so the
    // table cannot pin a version the catalog does not offer.
    let case = "the published catalog";
    let catalog = ok(&router, "DescribeEngineVersions", &json!({}), case).await;
    let published: Vec<String> = catalog["EngineVersions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected EngineVersions in {catalog}"))
        .iter()
        .map(|entry| entry["EngineVersion"].as_str().unwrap_or_default().to_string())
        .collect();
    for version in [KEY_PERMISSION_ENGINE_VERSION, BASELINE_ENGINE_VERSION] {
        assert!(
            published.iter().any(|offered| offered == version),
            "case {case:?}: {version:?} must be a version the service offers, got \
             {published:?}"
        );
    }

    for (index, row) in REQUIREMENTS.iter().enumerate() {
        let case = row.case;
        let name = format!("requires-{index}");
        let created = ok(
            &router,
            "CreateUser",
            &create_user_body(&name, row.access_string),
            case,
        )
        .await;
        assert_eq!(
            created["User"]["MinimumEngineVersion"],
            json!(row.minimum),
            "case {case:?}: expected the create to report {:?}, got {created}",
            row.minimum
        );
        assert_eq!(
            user_minimum(&router, &name, case).await,
            row.minimum,
            "case {case:?}: expected the describe to report {:?}",
            row.minimum
        );

        // An ACL holding exactly this user reports the same requirement: the greatest
        // among its members, of which there is one.
        let acl = format!("acl-requires-{index}");
        let created = ok(
            &router,
            "CreateACL",
            &json!({ "ACLName": acl, "UserNames": [&name] }),
            case,
        )
        .await;
        assert_eq!(
            created["ACL"]["MinimumEngineVersion"],
            json!(row.minimum),
            "case {case:?}: expected the ACL to report its member's requirement, got \
             {created}"
        );
        assert_eq!(
            acl_minimum(&router, &acl, case).await,
            row.minimum,
            "case {case:?}: expected the ACL describe to report {:?}",
            row.minimum
        );
    }

    // An ACL over SEVERAL members reports the greatest of their requirements, and
    // rewriting the demanding member's access string lowers the user and the ACL
    // together.
    let case = "a mixed membership";
    let acl = "mixed-membership";
    let created = ok(
        &router,
        "CreateACL",
        &json!({ "ACLName": acl, "UserNames": ["requires-0", "requires-3"] }),
        case,
    )
    .await;
    assert_eq!(
        created["ACL"]["MinimumEngineVersion"],
        json!(KEY_PERMISSION_ENGINE_VERSION),
        "case {case:?}: expected the greatest requirement of the membership, got {created}"
    );

    let case = "the keyed member rewritten to plain patterns";
    let updated = ok(
        &router,
        "UpdateUser",
        &json!({ "UserName": "requires-0", "AccessString": "on ~orders:* &* +@read" }),
        case,
    )
    .await;
    assert_eq!(
        updated["User"]["MinimumEngineVersion"],
        json!(BASELINE_ENGINE_VERSION),
        "case {case:?}: expected the rewritten user to need no newer engine, got {updated}"
    );
    assert_eq!(
        user_minimum(&router, "requires-0", case).await,
        BASELINE_ENGINE_VERSION,
        "case {case:?}: expected the describe to report the rewritten requirement"
    );
    assert_eq!(
        acl_minimum(&router, acl, case).await,
        BASELINE_ENGINE_VERSION,
        "case {case:?}: expected the ACL to follow its member down"
    );
    assert_eq!(
        acl_minimum(&router, "acl-requires-0", case).await,
        BASELINE_ENGINE_VERSION,
        "case {case:?}: every ACL holding the member must follow it down"
    );
}

/// An ACL created without `UserNames` has an EMPTY membership, and every path reporting
/// that ACL says so — the built-in `default` user is a member of the built-in
/// `open-access` ACL alone.
#[tokio::test]
async fn an_acl_created_without_members_has_an_empty_membership() {
    let router = router();
    // One row per way of asking for an ACL with no members of its own: the member is
    // absent entirely, and (the same request again under another name) absent beside
    // the tags a create may carry.
    let cases: &[(&str, Value)] = &[
        ("no UserNames", json!({ "ACLName": "empty-acl" })),
        (
            "no UserNames, with tags",
            json!({
                "ACLName": "tagged-empty-acl",
                "Tags": [{ "Key": "team", "Value": "platform" }],
            }),
        ),
    ];
    for (case, body) in cases {
        let created = ok(&router, "CreateACL", body, case).await;
        assert_eq!(
            created["ACL"]["UserNames"],
            json!([]),
            "case {case:?}: a create naming no member has an empty membership, got \
             {created}"
        );
        let name = body["ACLName"].as_str().expect("the row names its ACL");
        let described = ok(&router, "DescribeACLs", &json!({ "ACLName": name }), case).await;
        assert_eq!(
            described["ACLs"][0]["UserNames"],
            json!([]),
            "case {case:?}: the describe must report the stored membership, got {described}"
        );
    }

    // The built-in ACL is the one that holds the built-in user, and it keeps it.
    let builtin = ok(
        &router,
        "DescribeACLs",
        &json!({ "ACLName": OPEN_ACCESS_ACL_NAME }),
        OPEN_ACCESS_ACL_NAME,
    )
    .await;
    assert_eq!(
        builtin["ACLs"][0]["UserNames"],
        json!([DEFAULT_USER_NAME]),
        "case {OPEN_ACCESS_ACL_NAME:?}: the built-in ACL holds the built-in user, got \
         {builtin}"
    );

    // Once the clock owes each ACL `active`, the delete answers with the ACL as it last
    // was — the same empty membership.
    std::thread::sleep(PAST_SETTLE);
    for (case, body) in cases {
        let name = body["ACLName"].as_str().expect("the row names its ACL");
        let deleted = ok(&router, "DeleteACL", &json!({ "ACLName": name }), case).await;
        assert_eq!(
            deleted["ACL"]["UserNames"],
            json!([]),
            "case {case:?}: the delete must answer with the stored membership, got \
             {deleted}"
        );
    }
}

/// Neither write path of an ACL's membership may put the built-in `default` user in an
/// ACL other than the built-in one: each is refused with the modelled
/// `InvalidParameterValueException`, and nothing is written.
#[tokio::test]
async fn the_builtin_user_cannot_be_made_a_member_of_another_acl() {
    let router = router();
    create_user(&router, "acl-member").await;

    // One row per membership naming the built-in user: alone, beside another member,
    // and in each spelling a folded user name takes (a MemoryDB name is a
    // case-insensitive identifier, so a differently spelled `default` is the same user).
    let memberships: &[(&str, Value)] = &[
        ("the built-in user alone", json!([DEFAULT_USER_NAME])),
        ("beside another member", json!(["acl-member", "default"])),
        ("before another member", json!(["default", "acl-member"])),
        ("spelled in title case", json!(["Default"])),
        ("spelled in upper case", json!(["DEFAULT"])),
    ];
    for (index, (case, user_names)) in memberships.iter().enumerate() {
        let name = format!("holds-default-{index}");
        let (status, body) = call(
            &router,
            "CreateACL",
            &json!({ "ACLName": name, "UserNames": user_names }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: expected the modelled invalid-value error, got {status} with \
             {body}"
        );
        assert_eq!(
            body["message"],
            json!(DEFAULT_USER_MEMBERSHIP_MESSAGE),
            "case {case:?}: expected the message {DEFAULT_USER_MEMBERSHIP_MESSAGE:?}, got \
             {body}"
        );
        // Nothing was written: the ACL the refused create named is in no state at all.
        // (The HTTP status a not-found fault answers with is its own issue's rule; what
        // this row asserts is that the refused create persisted nothing.)
        let (status, body) = call(&router, "DescribeACLs", &json!({ "ACLName": name })).await;
        assert_eq!(
            error_code(&body),
            "ACLNotFoundFault",
            "case {case:?}: a refused create must persist nothing, got {status} with {body}"
        );
    }

    // The same rule on the update path, against an ACL that does exist.
    let acl = "adds-default";
    ok(
        &router,
        "CreateACL",
        &json!({ "ACLName": acl, "UserNames": ["acl-member"] }),
        acl,
    )
    .await;
    for (case, user_names) in memberships {
        let (status, body) = call(
            &router,
            "UpdateACL",
            &json!({ "ACLName": acl, "UserNamesToAdd": user_names }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: expected the modelled invalid-value error, got {status} with \
             {body}"
        );
        assert_eq!(
            body["message"],
            json!(DEFAULT_USER_MEMBERSHIP_MESSAGE),
            "case {case:?}: expected the message {DEFAULT_USER_MEMBERSHIP_MESSAGE:?}, got \
             {body}"
        );
    }
    let described = ok(
        &router,
        "DescribeACLs",
        &json!({ "ACLName": acl }),
        "after the refusals",
    )
    .await;
    assert_eq!(
        described["ACLs"][0]["UserNames"],
        json!(["acl-member"]),
        "case {:?}: a refused change must leave the membership alone, got {described}",
        "after the refusals"
    );
}
