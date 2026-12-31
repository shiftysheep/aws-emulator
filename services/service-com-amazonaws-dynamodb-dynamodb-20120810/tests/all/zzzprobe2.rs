// SPDX-License-Identifier: CC0-1.0

//! A probe of ONE interaction: which member the keyed UPDATE reports when the request carries a
//! bad value for its capacity report AND for the action of one legacy update entry.
//!
//! The order a keyed update reads the members whose value SET this service checks is driven in
//! `crate::value_set_reading_order` over the two generations of its legacy CONDITION. The legacy
//! map of UPDATES is the other collection that operation applies, and its entries are read where
//! the map is applied — behind the members the call names its report under — so a request that
//! gets both wrong is answered about the REPORT member and states nothing of the action. That is
//! the arm a single clause stated about the action instead would regress, and the suite above has
//! no row carrying an `AttributeUpdates` entry at all.

use serde_json::json;

use crate::emulator::{call, emulator, error_code, message};
use crate::table_items::create_active_table;

/// The table the rows address, so nothing here is answered about the table's existence.
const TABLE: &str = "ReadAfterTheReportMembers";

/// The clause the capacity member earns, which this operation states BARE — outside the counting
/// envelope the walk's own findings are counted in.
const CAPACITY_CLAUSE: &str = "Value 'Y' at 'returnConsumedCapacity' failed to satisfy constraint: \
                               Member must satisfy enum value set: [INDEXES, TOTAL, NONE]";

/// The requirement the ACTION of one legacy update entry states, over the set this service
/// publishes for it.
const ACTION_REQUIREMENT: &str = "Member must satisfy enum value set: [ADD, DELETE, PUT]";

#[tokio::test]
async fn a_keyed_update_reports_its_capacity_member_before_one_updates_action() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    // Each row: the case and the value the legacy entry names its action with. The rows span an
    // action outside its set (reported behind the report member) and one the set admits (nothing
    // of the map to report at all) — the capacity member's clause either way.
    for (case, action) in [
        ("an action outside its set", "SET"),
        ("an action the set admits", "PUT"),
    ] {
        let (status, body) = call(
            &router,
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}},
                   "AttributeUpdates": {"a": {"Action": action, "Value": {"S": "x"}}},
                   "ReturnConsumedCapacity": "Y"}),
        )
        .await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {stated:?}"
        );
        assert_eq!(
            stated.as_str(),
            CAPACITY_CLAUSE,
            "case {case:?}: expected the capacity member's clause alone, got {stated:?}"
        );
        assert!(
            !stated.contains(ACTION_REQUIREMENT),
            "case {case:?}: the action is read behind the report member, so nothing of it is \
             stated, got {stated:?}"
        );
    }

    // THE CONTROL: with a capacity value the set admits, the action outside ITS set is what the
    // same request is refused for — so the rows above are an ORDER and not a clause that never
    // reaches the message.
    let (status, body) = call(
        &router,
        "UpdateItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}},
               "AttributeUpdates": {"a": {"Action": "SET", "Value": {"S": "x"}}},
               "ReturnConsumedCapacity": "TOTAL"}),
    )
    .await;
    let stated = message(&body);
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case \"a capacity value the set admits\": expected 400 ValidationException, got {status} \
         with {stated:?}"
    );
    assert!(
        stated.contains(ACTION_REQUIREMENT),
        "case \"a capacity value the set admits\": expected the action's own clause, got {stated:?}"
    );
}
