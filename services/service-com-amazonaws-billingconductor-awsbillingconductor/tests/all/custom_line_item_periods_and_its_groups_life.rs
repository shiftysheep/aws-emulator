// SPDX-License-Identifier: CC0-1.0

//! What a custom line item's own `BillingPeriodRange` and the life of the BILLING GROUP it
//! applies to each decide, end to end over the service's real `restJson1` wire through
//! [`MultiServiceRouter::dispatch`] — the same path the production router serves:
//! `CreatePricingPlan` -> `CreateBillingGroup` -> `CreateCustomLineItem` ->
//! `ListCustomLineItems` / `ListBillingGroups` / `GetBillingGroupCostReport`.
//!
//! RULE: a custom line item is effective in exactly the billing periods its own
//! `BillingPeriodRange` names — a create may name the current or the PREVIOUS billing
//! period ("a one-time fixed charge that can be applied to a single billing group for the
//! current or previous billing period",
//! `smithy_query(query="operation",operation="CreateCustomLineItem")`), whose bill is
//! still open, whatever period the billing group it applies to was created in — while a
//! period-scoped read OF A GROUP reports the group only for the periods the group itself
//! was billing in, from the one it was created in on. The two reads answer about two
//! different resources, so a period before the group's first one reports the item and no
//! group, and the group's own margin summary prices the item's charge only in the periods
//! that are BOTH: a period the group was not billing in is no row of that report and a
//! range covering none of them references a resource that doesn't exist (HTTP 404).
//!
//! `tests/all/create_custom_line_item_billing_period_window.rs` owns WHICH periods a
//! create may name at all and `tests/all/billing_group_cost_report_row_period_scope.rs`
//! which periods one group's summary holds rows for; this suite is about the AGREEMENT of
//! the three readers over one created item — the cross-reference the item's
//! `BillingGroupArn` makes.
//!
//! The rows differ along what the rule generalises over rather than one request: the
//! billing period the group was created in (this one, the previous one, more than a year
//! back), where the item's range starts and ends relative to that period (open-ended from
//! the previous period, the previous period alone, across the group's first period, the
//! current period alone, no range at all), the charge kind (flat / percentage) and how a
//! month is spelled (one-digit / zero-padded).
//!
//! The wire cannot create a group in a PAST billing period — a create happens now — so a
//! row writes through the real wire and then backdates the stored instants, the one thing
//! these reads cannot ask the service for.

use serde_json::{json, Value};

use crate::billing_group_billing_periods::{current_period, primary_account_id, Emulator};
use crate::pricing_rule_association_periods::shift_period;

/// The writes and reads under test, at the routes their modelled HTTP bindings name.
const CREATE_ITEM_PATH: &str = "/create-custom-line-item";
const LIST_ITEMS_PATH: &str = "/list-custom-line-items";
const LIST_GROUPS_PATH: &str = "/list-billing-groups";
const GET_REPORT_PATH: &str = "/get-billing-group-cost-report";

/// The billing periods every row probes, as offsets in months from the current one: two
/// months back (a closed bill no create may name), the previous period, the current one
/// and the one after it.
const PROBES: &[i64] = &[-2, -1, 0, 1];

/// The flat charge value a row's item carries, in the partition's currency. A percentage
/// item carries no charge of its own here — its value is a percentage of the resources it
/// associates, and these rows associate none — so only a flat item puts an amount on a
/// bill.
const CHARGE_VALUE: f64 = 10.0;

/// How far two reported amounts may differ and still be the same amount: the report
/// renders decimals well inside this.
const TOLERANCE: f64 = 1e-6;

/// One row of the table: a billing group created `created` months from the current billing
/// period, and a custom line item of it created over the range `[start, end)` — offsets in
/// months from the current period too, `None` for no range at all and an open end.
struct Row {
    case: &'static str,
    /// Names differ along the characters the modelled `BillingGroupName` and
    /// `CustomLineItemName` patterns `^[a-zA-Z0-9_\+=\.\-@]+$` allow.
    name: &'static str,
    created: i64,
    start: Option<i64>,
    end: Option<i64>,
    /// A flat charge when set, a percentage one when `None`.
    flat: bool,
    /// Whether the range's months are spelled without their leading zero, the other
    /// spelling the modelled `BillingPeriod` pattern `^\d{4}-(0?[1-9]|1[012])$` allows.
    one_digit: bool,
}

/// The rows span the group's creation period, the item's range and the charge kind.
const ROWS: &[Row] = &[
    Row {
        case: "a group created this month, an item open-ended from the previous period",
        name: "Life_Now_Open",
        created: 0,
        start: Some(-1),
        end: None,
        flat: true,
        one_digit: false,
    },
    Row {
        case: "a group created this month, an item in the previous period alone",
        name: "Life_Now_Closed",
        created: 0,
        start: Some(-1),
        end: Some(0),
        flat: true,
        one_digit: false,
    },
    Row {
        case: "a group created this month, a percentage item from the previous period on",
        name: "Life_Now_Percentage",
        created: 0,
        start: Some(-1),
        end: Some(1),
        flat: false,
        one_digit: false,
    },
    Row {
        case: "a group created this month, an item with no range at all",
        name: "Life_Now_Implicit",
        created: 0,
        start: None,
        end: None,
        flat: true,
        one_digit: false,
    },
    Row {
        case: "a group created this month, a range spelled with one-digit months",
        name: "Life_Now_One@Digit",
        created: 0,
        start: Some(-1),
        end: Some(1),
        flat: true,
        one_digit: true,
    },
    Row {
        case: "a group created last month, an item open-ended from the previous period",
        name: "Life_Last_Open",
        created: -1,
        start: Some(-1),
        end: None,
        flat: true,
        one_digit: false,
    },
    Row {
        case: "a group created last month, an item in the current period alone",
        name: "Life_Last_Current",
        created: -1,
        start: Some(0),
        end: Some(1),
        flat: true,
        one_digit: false,
    },
    Row {
        case: "a group created more than a year back, an item in the previous period alone",
        name: "Life_Year+Back",
        created: -13,
        start: Some(-1),
        end: Some(0),
        flat: true,
        one_digit: false,
    },
];

/// Is `offset` one of the billing periods the row's item is effective in — does its range
/// cover that period? An absent start is the period the create was made in (the current
/// one) and an absent end is open.
fn item_applies_in(row: &Row, offset: i64) -> bool {
    offset >= row.start.unwrap_or(0) && row.end.is_none_or(|end| offset < end)
}

/// Is `offset` one of the billing periods the row's group was billing in — a period from
/// the one it was created in on?
fn group_billing_in(row: &Row, offset: i64) -> bool {
    offset >= row.created
}

/// The same billing period with its month spelled without a leading zero, the other
/// spelling the modelled `BillingPeriod` pattern allows. A month from October on has only
/// the one spelling, so for those this is the value it was given.
fn one_digit_month(billing_period: &str) -> String {
    let (year, month) = billing_period
        .split_once('-')
        .expect("a billing period is spelled YYYY-MM");
    format!("{year}-{}", month.trim_start_matches('0'))
}

/// The billing period `offset` months from the current one, in the spelling the row uses.
fn period_of(row: &Row, now: &str, offset: i64) -> String {
    let period = shift_period(now, offset);
    if row.one_digit {
        one_digit_month(&period)
    } else {
        period
    }
}

/// The `CreateCustomLineItem` body a row asks for.
fn create_body(row: &Row, now: &str, group: &str) -> Value {
    let charge = if row.flat {
        json!({ "Type": "FEE", "Flat": { "ChargeValue": CHARGE_VALUE } })
    } else {
        json!({ "Type": "CREDIT", "Percentage": { "PercentageValue": 12.5 } })
    };
    let mut body = json!({
        "Name": row.name,
        "Description": format!("the {} custom line item", row.name),
        "BillingGroupArn": group,
        "ChargeDetails": charge,
    });
    if let Some(start) = row.start {
        let mut range = json!({ "InclusiveStartBillingPeriod": period_of(row, now, start) });
        if let Some(end) = row.end {
            range["ExclusiveEndBillingPeriod"] = json!(period_of(row, now, end));
        }
        body["BillingPeriodRange"] = range;
    }
    body
}

/// Does `ListCustomLineItems` report the item `arn` for `billing_period`?
async fn item_reported_in(em: &Emulator, case: &str, arn: &str, billing_period: &str) -> bool {
    let (status, body) = em
        .post(
            LIST_ITEMS_PATH,
            &json!({ "BillingPeriod": billing_period, "Filters": { "Arns": [arn] } }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: ListCustomLineItems for {billing_period} expected 200, got {status} \
         with {body:?}"
    );
    body["CustomLineItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .any(|element| element["Arn"].as_str() == Some(arn))
}

/// Does `ListBillingGroups` report the group `arn` for `billing_period`?
async fn group_reported_in(em: &Emulator, case: &str, arn: &str, billing_period: &str) -> bool {
    let (status, body) = em
        .post(
            LIST_GROUPS_PATH,
            &json!({ "BillingPeriod": billing_period, "Filters": { "Arns": [arn] } }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: ListBillingGroups for {billing_period} expected 200, got {status} with \
         {body:?}"
    );
    body["BillingGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .any(|element| element["Arn"].as_str() == Some(arn))
}

/// The value a report names a billing period by in a breakdown attribute.
fn reported_period(billing_period: &str) -> String {
    service_com_amazonaws_billingconductor_awsbillingconductor::state::reported_billing_period(
        billing_period,
    )
}

/// The wire error code of a failure response (`__type`), without any namespace.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// `GetBillingGroupCostReport` over `[start, end)`, broken down by billing period.
async fn period_breakdown(
    em: &Emulator,
    group: &str,
    start: &str,
    end: &str,
) -> (u16, Vec<(String, f64)>) {
    let (status, body) = em
        .post(
            GET_REPORT_PATH,
            &json!({
                "Arn": group,
                "BillingPeriodRange": {
                    "InclusiveStartBillingPeriod": start,
                    "ExclusiveEndBillingPeriod": end,
                },
                "GroupBy": ["BILLING_PERIOD"],
            }),
        )
        .await;
    let rows = body["BillingGroupCostReportResults"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| {
            let period = row["Attributes"][0]["Value"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let amount = row["ProformaCost"]
                .as_str()
                .unwrap_or_default()
                .parse::<f64>()
                .unwrap_or_default();
            (period, amount)
        })
        .collect();
    (status, rows)
}

/// THE RULE: the periods a created item is effective in are the ones its own range names,
/// whatever period its billing group was created in; the periods a read reports that GROUP
/// for are the group's own life; and the group's margin summary prices the item's charge
/// in the periods that are both.
#[tokio::test]
async fn an_item_applies_where_its_range_says_and_is_priced_where_its_group_was_billing() {
    let em = Emulator::new();
    let plan = em.create_plan("ItemGroupLifePlan").await;
    let now = current_period();

    for (index, row) in ROWS.iter().enumerate() {
        let group = em
            .create_group(row.name, &plan, &primary_account_id(index), &json!({}))
            .await;
        em.created_in(&group, &shift_period(&now, row.created));

        // A create may name the current or the previous billing period, so every row's
        // range is served whether or not its group was billing that early.
        let (status, answer) = em.post(CREATE_ITEM_PATH, &create_body(row, &now, &group)).await;
        assert_eq!(
            status, 200,
            "case {}: expected the create to answer HTTP 200, got {status} with {answer:?}",
            row.case
        );
        let item = answer["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected an Arn, got {answer:?}", row.case))
            .to_string();

        for offset in PROBES {
            let period = shift_period(&now, *offset);
            // The item read answers about the ITEM: its range decides, and nothing else.
            let due = item_applies_in(row, *offset);
            let reported = item_reported_in(&em, row.case, &item, &period).await;
            assert_eq!(
                reported, due,
                "case {}: the item's range covers {period} = {due}, but the period-scoped \
                 item read reports it = {reported}",
                row.case
            );
            // The group read answers about the GROUP: its own life decides, so the two
            // reads of one period may disagree about the cross-reference between them.
            let group_due = group_billing_in(row, *offset);
            let group_reported = group_reported_in(&em, row.case, &group, &period).await;
            assert_eq!(
                group_reported, group_due,
                "case {}: the group was billing in {period} = {group_due}, but the \
                 period-scoped group read reports it = {group_reported}",
                row.case
            );
        }

        // The summary of the group over the previous period through the next one: a row
        // for each of those periods the GROUP was billing in, carrying the item's charge
        // only where the ITEM applies too.
        let due: Vec<(String, f64)> = (-1..2)
            .filter(|offset| group_billing_in(row, *offset))
            .map(|offset| {
                let amount = if row.flat && item_applies_in(row, offset) {
                    CHARGE_VALUE
                } else {
                    0.0
                };
                (reported_period(&shift_period(&now, offset)), amount)
            })
            .collect();
        let (status, rows) =
            period_breakdown(&em, &group, &shift_period(&now, -1), &shift_period(&now, 2)).await;
        assert_eq!(
            status, 200,
            "case {}: the range covers a period the group was billing in, so HTTP 200 is \
             due; got {status} with {rows:?}",
            row.case
        );
        assert_eq!(
            rows.len(),
            due.len(),
            "case {}: expected rows for {due:?}, got {rows:?}",
            row.case
        );
        for ((period, amount), (due_period, due_amount)) in rows.iter().zip(&due) {
            assert_eq!(
                period, due_period,
                "case {}: expected the rows {due:?}, got {rows:?}",
                row.case
            );
            assert!(
                (amount - due_amount).abs() < TOLERANCE,
                "case {}: expected {due_amount} for {due_period}, got {amount}",
                row.case
            );
        }
    }
}

/// THE RULE where the two answers pull hardest apart: an item whose range names ONLY a
/// billing period its group was not billing in is created and is reported by the
/// period-scoped item read for that period, while the group's own summary of exactly that
/// period references a resource that doesn't exist — the same range over a group that WAS
/// billing then prices the charge instead.
#[tokio::test]
async fn a_summary_of_a_period_the_group_was_not_billing_in_is_a_resource_that_does_not_exist() {
    let em = Emulator::new();
    let plan = em.create_plan("ItemBeforeGroupPlan").await;
    let now = current_period();
    let previous = shift_period(&now, -1);

    // (case, the period the group was created in, the amount the summary of the previous
    // period is due — `None` for a group that was not billing then at all)
    let rows: Vec<(&str, i64, Option<f64>)> = vec![
        ("a group created this month", 0, None),
        ("a group created last month", -1, Some(CHARGE_VALUE)),
        ("a group created a year back", -12, Some(CHARGE_VALUE)),
    ];

    for (index, (case, created, due)) in rows.into_iter().enumerate() {
        let name = format!("Before_{index}");
        let group = em
            .create_group(&name, &plan, &primary_account_id(index), &json!({}))
            .await;
        em.created_in(&group, &shift_period(&now, created));

        let (status, answer) = em
            .post(
                CREATE_ITEM_PATH,
                &json!({
                    "Name": name,
                    "Description": "an item of the previous billing period alone",
                    "BillingGroupArn": group,
                    "ChargeDetails": { "Type": "FEE", "Flat": { "ChargeValue": CHARGE_VALUE } },
                    "BillingPeriodRange": {
                        "InclusiveStartBillingPeriod": previous,
                        "ExclusiveEndBillingPeriod": now,
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the create to answer HTTP 200, got {status} with {answer:?}"
        );
        let item = answer["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected an Arn, got {answer:?}"))
            .to_string();

        // The item applies in the previous period, whichever period its group was created
        // in, so the period-scoped item read reports it there and nowhere else.
        assert!(
            item_reported_in(&em, case, &item, &previous).await,
            "case {case}: the item's range names the previous billing period, so the \
             period-scoped item read must report it there"
        );
        assert!(
            !item_reported_in(&em, case, &item, &now).await,
            "case {case}: the item's range ends at the current billing period, so the \
             period-scoped item read must not report it there"
        );

        let (status, rows) = period_breakdown(&em, &group, &previous, &now).await;
        let Some(amount) = due else {
            assert_eq!(
                status, 404,
                "case {case}: the previous billing period held no such group, so the \
                 summary of it alone is HTTP 404; got {status} with {rows:?}"
            );
            let (_, body) = em
                .post(
                    GET_REPORT_PATH,
                    &json!({
                        "Arn": group,
                        "BillingPeriodRange": {
                            "InclusiveStartBillingPeriod": previous,
                            "ExclusiveEndBillingPeriod": now,
                        },
                    }),
                )
                .await;
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case}: expected the modelled ResourceNotFoundException, got {body:?}"
            );
            continue;
        };
        assert_eq!(
            status, 200,
            "case {case}: the group was billing in the previous billing period, so its \
             summary is served; got {status} with {rows:?}"
        );
        assert_eq!(
            rows.len(),
            1,
            "case {case}: expected the one period of the range to be the one row, got {rows:?}"
        );
        assert_eq!(
            rows[0].0,
            reported_period(&previous),
            "case {case}: expected the row to be for {previous}, got {rows:?}"
        );
        assert!(
            (rows[0].1 - amount).abs() < TOLERANCE,
            "case {case}: expected the item's charge {amount} on that bill, got {rows:?}"
        );
    }
}
