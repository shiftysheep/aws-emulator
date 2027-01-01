// SPDX-License-Identifier: CC0-1.0

//! TRANSACTIONAL calls of an `AMAZON_DYNAMODB` data source, driven over the socket an
//! `AWS_IAM` GraphQL API publishes.
//!
//! The rule these cases assert, one level above the recorded cases (a `TransactWriteItems`
//! resolver whose `ConditionCheck` was not met, and a `TransactGetItems` resolver over three
//! keys):
//!
//! > An `AMAZON_DYNAMODB` data source serves `TransactGetItems` and `TransactWriteItems`
//! > beside its single-item, selection and batch calls: every entry of the request object's
//! > `transactItems` is carried out against the table that entry names, in ONE DynamoDB
//! > transaction, so either all of them are applied or none is. A read answers one slot per
//! > entry in the request's own order — the EMPTY item where the table held none for that
//! > entry's key — and a write answers the `keys` its entries addressed; a transaction DynamoDB
//! > CANCELLED is reported as that service's own `TransactionCanceledException`, whose
//! > sentence lists one reason code per entry in that order and whose reasons carry, per entry,
//! > the code it was cancelled under and the sentence stating it — beside the item it was weighed
//! > against on a WRITE, which holds nothing where the called service answered none, and with no
//! > item member at all on a READ, which answers no item attributes with a cancellation
//! > — with nothing written.
//! > An entry missing what its action takes is
//! > refused BEFORE the call in AppSync's own wording for that fault — which states the member
//! > that was LEFT OUT apart from the one that is there and holds nothing — classified as a
//! > failure of the mapping template where the request object was rendered by one and as a
//! > failure of the resolver's own code otherwise. A data source configured for VERSIONED items
//! > serves only the calls that detection is defined over, and refuses the rest naming the set
//! > it serves.
//!
//! The rows span what the rule generalises over: the action an entry performs (`PutItem`,
//! `UpdateItem`, `DeleteItem`, `ConditionCheck` and the read's own `Get`), how many tables one
//! transaction spans (one and two), which entry of a transaction is at fault (the first and a
//! later one), the field of an entry that is missing, and the runtime the request object was
//! produced by (APPSYNC_JS code and a Velocity mapping template). What the tables hold is read
//! back through DynamoDB's OWN api, so a write that did not reach it — and one a cancelled
//! transaction must not have made — cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::appsync;
use crate::graphql_api_endpoint_dns_records::published_authority;
use crate::graphql_api_iam_realtime_dynamodb_flow::{
    create_role, create_table, dynamodb, emulator, sigv4_material, GRAPHQL_PATH, KEY_ATTRIBUTE,
    REGION, TABLE,
};
use crate::graphql_api_mapping_template_resolvers::{install_schema, try_post_answer};

/// The SECOND table a transaction of this suite spans, beside the one the data source names:
/// a transaction states the table of each entry itself, so what it reaches is not limited to
/// the configured one.
const LEDGER: &str = "appsync-transact-ledger";

/// The name of the `AMAZON_DYNAMODB` data source every resolver of this suite is bound to, and
/// the name of the one configured for VERSIONED items over the same table — "set to TRUE to use
/// Conflict Detection and Resolution with this data source" — which serves a different set of
/// calls.
const DATA_SOURCE: &str = "Items";
const VERSIONED_SOURCE: &str = "VersionedItems";

/// The `runtime` the code-defined resolvers are stored under. Source: `AppSyncRuntime`'s own
/// values (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// How long a poll loop waits for a state the clock owes, and how often it looks again.
/// Generous: what is under test is what the endpoint answers, never how fast the host runs.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);
const POLL_SPACING: std::time::Duration = std::time::Duration::from_millis(25);

/// The schema every API of this suite is created with: one field whose request half returns
/// the request object the caller handed it (so a row IS one request object), one written in a
/// mapping template instead, and one written the way AppSync documents a transactional
/// resolver — building its entries with the `util.dynamodb` helpers.
const SCHEMA: &str = "type Query {\n  \
                      read(request: String!): String\n}\n\
                      \n\
                      type Mutation {\n  \
                      settle(request: String!): String\n  \
                      settleTemplate(request: String!): String\n  \
                      versioned(request: String!): String\n  \
                      versionedDetecting(request: String!): String\n  \
                      store(id: String!, qty: Int!, other: String!): String\n}\n";

/// The response half every resolver of this suite carries: a call the data source refused is
/// reported as the field's own error, carrying the class the refusal is of AND the value the
/// refusal reported beside it — which is where a cancelled transaction's reasons are read —
/// and anything else is the result the call answered, as JSON text so one scalar field can
/// carry the whole document.
const RESPONSE_FUNCTION: &str = "export function response(ctx) {\n  \
                                 if (ctx.error) {\n    \
                                 util.error(ctx.error.message, ctx.error.type, ctx.result);\n  \
                                 }\n  \
                                 return JSON.stringify(ctx.result);\n}\n";

/// The request half of the two fields a row drives: the request object the caller handed the
/// field, which is what makes one field able to drive every row.
const PASS_THROUGH_REQUEST: &str = "export function request(ctx) {\n  \
                                    return JSON.parse(ctx.args.request);\n}\n";

#[tokio::test]
async fn a_transactional_resolver_applies_every_entry_or_cancels_the_whole_transaction() {
    let router = emulator();
    let table_arn = create_table(&router).await;
    create_ledger(&router).await;
    let role = create_role(&router, "appsync-transact-role", &every_table(&table_arn)).await;
    let api = create_api(&router, &role).await;

    // The documented pattern first: a resolver that BUILDS its entries with the helpers
    // AppSync publishes writes one item into each of the two tables, in one transaction.
    let stored = answered(
        "a write transaction across two tables",
        &api,
        &json!({
            "query": "mutation Store($id: String!, $qty: Int!, $other: String!) { \
                      store(id: $id, qty: $qty, other: $other) }",
            "variables": {"id": "T-1", "qty": 4, "other": "blue"},
        }),
        "store",
    )
    .await;
    assert_eq!(
        stored,
        json!({"keys": [{KEY_ATTRIBUTE: "T-1"}, {KEY_ATTRIBUTE: "T-1"}], "cancellationReasons": Value::Null}),
        "case \"a write transaction across two tables\": expected the keys its entries \
         addressed, got {stored}"
    );
    assert_eq!(
        held(&router, TABLE, "T-1").await,
        Some(json!({KEY_ATTRIBUTE: {"S": "T-1"}, "qty": {"N": "4"}})),
        "case \"a write transaction across two tables\": the first table must hold the item \
         the transaction wrote"
    );
    assert_eq!(
        held(&router, LEDGER, "T-1").await,
        Some(json!({KEY_ATTRIBUTE: {"S": "T-1"}, "other": {"S": "blue"}})),
        "case \"a write transaction across two tables\": the second table must hold the item \
         the same transaction wrote"
    );

    // A read transaction answers one slot per entry, in the request's own order, with the
    // slot of a key the table holds no item for left EMPTY — so a hole keeps its position.
    let read = answered(
        "a read transaction whose middle key holds no item",
        &api,
        &json!({
            "query": "query Read($request: String!) { read(request: $request) }",
            "variables": {"request": json!({
                "operation": "TransactGetItems",
                "transactItems": [
                    {"table": TABLE, "key": {KEY_ATTRIBUTE: {"S": "T-1"}}},
                    {"table": TABLE, "key": {KEY_ATTRIBUTE: {"S": "never-written"}}},
                    {"table": LEDGER, "key": {KEY_ATTRIBUTE: {"S": "T-1"}}},
                ],
            }).to_string()},
        }),
        "read",
    )
    .await;
    assert_eq!(
        read["items"],
        json!([
            {KEY_ATTRIBUTE: "T-1", "qty": 4},
            {},
            {KEY_ATTRIBUTE: "T-1", "other": "blue"},
        ]),
        "case \"a read transaction whose middle key holds no item\": expected one slot per \
         entry in request order, got {read}"
    );

    // A transaction one entry of which is held to a condition that does NOT hold is
    // CANCELLED: the reasons name the entry that stopped it and carry the row it was weighed
    // against, and the entry that would have written is not applied.
    let cancelled = refused(
        "a write transaction whose condition check was not met",
        &api,
        &json!({
            "query": "mutation Settle($request: String!) { settle(request: $request) }",
            "variables": {"request": json!({
                "operation": "TransactWriteItems",
                "transactItems": [
                    {
                        "table": TABLE,
                        "operation": "PutItem",
                        "key": {KEY_ATTRIBUTE: {"S": "T-2"}},
                        "attributeValues": {"qty": {"N": 1}},
                    },
                    {
                        "table": TABLE,
                        "operation": "ConditionCheck",
                        "key": {KEY_ATTRIBUTE: {"S": "T-1"}},
                        "condition": {"expression": "attribute_not_exists(#k)",
                                      "expressionNames": {"#k": KEY_ATTRIBUTE}},
                    },
                ],
            }).to_string()},
        }),
        "settle",
    )
    .await;
    assert_eq!(
        cancelled.0, "DynamoDB:TransactionCanceledException",
        "case \"a write transaction whose condition check was not met\": expected the class \
         DynamoDB cancels a transaction under, got {cancelled:?}"
    );
    assert!(
        cancelled.1.starts_with(
            "Transaction cancelled, please refer cancellation reasons for specific reasons \
             [None, ConditionalCheckFailed]"
        ),
        "case \"a write transaction whose condition check was not met\": expected one reason \
         code per entry in request order, got {:?}",
        cancelled.1
    );
    assert!(
        cancelled.1.contains(" (Service: DynamoDb, Status Code: 400, Request ID: ")
            && cancelled.1.ends_with(") (SDK Attempt Count: 1)"),
        "case \"a write transaction whose condition check was not met\": expected the relayed \
         call's own envelope, got {:?}",
        cancelled.1
    );
    // Each reason carries the code the entry was cancelled under, the sentence stating it and —
    // this being a WRITE — the row it was weighed against: the row where the called service
    // answered one and an explicit nothing where it answered none, so a response half reading
    // `item` on a write's reason is never handed an absent member.
    assert_eq!(
        cancelled.2["cancellationReasons"],
        json!([
            {"type": "None", "message": "None", "item": Value::Null},
            {
                "type": "ConditionalCheckFailed",
                "message": "The conditional request failed",
                "item": {KEY_ATTRIBUTE: "T-1", "qty": 4},
            },
        ]),
        "case \"a write transaction whose condition check was not met\": expected one reason \
         per entry, each carrying the same three members, got {:?}",
        cancelled.2
    );
    assert_eq!(
        cancelled.2["keys"],
        Value::Null,
        "case \"a write transaction whose condition check was not met\": a cancelled \
         transaction addressed nothing, got {:?}",
        cancelled.2
    );
    assert_eq!(
        held(&router, TABLE, "T-2").await,
        None,
        "case \"a write transaction whose condition check was not met\": the put of the same \
         transaction must not have been applied"
    );

    // The same cancellation with the return of the weighed row switched OFF holds NOTHING in the
    // item member rather than leaving it out: `returnValuesOnConditionCheckFailure` governs
    // whether the called service answers that row, and a reason carries the member either way.
    let withheld = refused(
        "a cancelled transaction asking for no returned item",
        &api,
        &json!({
            "query": "mutation Settle($request: String!) { settle(request: $request) }",
            "variables": {"request": json!({
                "operation": "TransactWriteItems",
                "transactItems": [
                    {
                        "table": TABLE,
                        "operation": "PutItem",
                        "key": {KEY_ATTRIBUTE: {"S": "T-1"}},
                        "attributeValues": {"qty": {"N": 9}},
                        "condition": {
                            "expression": "attribute_not_exists(#k)",
                            "expressionNames": {"#k": KEY_ATTRIBUTE},
                            "returnValuesOnConditionCheckFailure": false,
                        },
                    },
                    {
                        "table": LEDGER,
                        "operation": "DeleteItem",
                        "key": {KEY_ATTRIBUTE: {"S": "T-1"}},
                    },
                ],
            }).to_string()},
        }),
        "settle",
    )
    .await;
    assert_eq!(
        withheld.0, "DynamoDB:TransactionCanceledException",
        "case \"a cancelled transaction asking for no returned item\": expected the class \
         DynamoDB cancels a transaction under, got {withheld:?}"
    );
    assert_eq!(
        withheld.2["cancellationReasons"],
        json!([
            {
                "type": "ConditionalCheckFailed",
                "message": "The conditional request failed",
                "item": Value::Null,
            },
            {"type": "None", "message": "None", "item": Value::Null},
        ]),
        "case \"a cancelled transaction asking for no returned item\": expected every reason to \
         carry the same three members, with nothing in the item, got {:?}",
        withheld.2
    );
    assert_eq!(
        held(&router, TABLE, "T-1").await,
        Some(json!({KEY_ATTRIBUTE: {"S": "T-1"}, "qty": {"N": "4"}})),
        "case \"a cancelled transaction asking for no returned item\": a cancelled transaction \
         must have written nothing"
    );

    // A cancelled READ is reported the same way, and NO reason of one carries an item member at
    // all: a transactional read answers no item attributes with a cancellation, so there is
    // nothing for the called service to answer there — the key sent with the wrong datatype
    // cancels the whole read, one reason per entry in request order, each stating its code and its
    // sentence alone.
    let mistyped = refused(
        "a read transaction whose middle key is sent with the wrong datatype",
        &api,
        &json!({
            "query": "query Read($request: String!) { read(request: $request) }",
            "variables": {"request": json!({
                "operation": "TransactGetItems",
                "transactItems": [
                    {"table": TABLE, "key": {KEY_ATTRIBUTE: {"S": "T-1"}}},
                    {"table": TABLE, "key": {KEY_ATTRIBUTE: {"N": "7"}}},
                    {"table": LEDGER, "key": {KEY_ATTRIBUTE: {"S": "T-1"}}},
                ],
            }).to_string()},
        }),
        "read",
    )
    .await;
    assert_eq!(
        mistyped.0, "DynamoDB:TransactionCanceledException",
        "case \"a read transaction whose middle key is sent with the wrong datatype\": expected \
         the class DynamoDB cancels a transaction under, got {mistyped:?}"
    );
    assert!(
        mistyped.1.starts_with(
            "Transaction cancelled, please refer cancellation reasons for specific reasons \
             [None, ValidationError, None]"
        ),
        "case \"a read transaction whose middle key is sent with the wrong datatype\": expected \
         one reason code per entry in request order, got {:?}",
        mistyped.1
    );
    assert_eq!(
        mistyped.2["cancellationReasons"],
        json!([
            {"type": "None", "message": "None"},
            {
                "type": "ValidationError",
                "message": "The provided key element does not match the schema",
            },
            {"type": "None", "message": "None"},
        ]),
        "case \"a read transaction whose middle key is sent with the wrong datatype\": expected \
         one reason per entry carrying its code and its sentence alone, got {:?}",
        mistyped.2
    );
    assert_eq!(
        mistyped.2["items"],
        Value::Null,
        "case \"a read transaction whose middle key is sent with the wrong datatype\": a \
         cancelled transaction read nothing, got {:?}",
        mistyped.2
    );
    // And the same read, well-typed again, still answers its slots: a cancellation changed
    // nothing of what the tables hold.
    let again = answered(
        "a well-typed read after a cancelled one",
        &api,
        &json!({
            "query": "query Read($request: String!) { read(request: $request) }",
            "variables": {"request": json!({
                "operation": "TransactGetItems",
                "transactItems": [
                    {"table": TABLE, "key": {KEY_ATTRIBUTE: {"S": "T-1"}}},
                    {"table": LEDGER, "key": {KEY_ATTRIBUTE: {"S": "T-1"}}},
                ],
            }).to_string()},
        }),
        "read",
    )
    .await;
    assert_eq!(
        again,
        json!({
            "items": [
                {KEY_ATTRIBUTE: "T-1", "qty": 4},
                {KEY_ATTRIBUTE: "T-1", "other": "blue"},
            ],
            "cancellationReasons": Value::Null,
        }),
        "case \"a well-typed read after a cancelled one\": expected the slots the entries asked \
         for and no reasons at all, got {again}"
    );

    // And an unconditioned transaction applies EVERY action it carries: the update, the delete
    // and the put of one transaction all take effect.
    let applied = answered(
        "a write transaction of an update, a delete and a put",
        &api,
        &json!({
            "query": "mutation Settle($request: String!) { settle(request: $request) }",
            "variables": {"request": json!({
                "operation": "TransactWriteItems",
                "transactItems": [
                    {
                        "table": LEDGER,
                        "operation": "UpdateItem",
                        "key": {KEY_ATTRIBUTE: {"S": "T-1"}},
                        "update": {
                            "expression": "SET #o = :o",
                            "expressionNames": {"#o": "other"},
                            "expressionValues": {":o": {"S": "green"}},
                        },
                    },
                    {
                        "table": TABLE,
                        "operation": "DeleteItem",
                        "key": {KEY_ATTRIBUTE: {"S": "T-1"}},
                    },
                    {
                        "table": TABLE,
                        "operation": "PutItem",
                        "key": {KEY_ATTRIBUTE: {"S": "T-3"}},
                    },
                ],
            }).to_string()},
        }),
        "settle",
    )
    .await;
    assert_eq!(
        applied["keys"],
        json!([
            {KEY_ATTRIBUTE: "T-1"},
            {KEY_ATTRIBUTE: "T-1"},
            {KEY_ATTRIBUTE: "T-3"},
        ]),
        "case \"a write transaction of an update, a delete and a put\": expected the keys its \
         entries addressed, got {applied}"
    );
    assert_eq!(
        held(&router, LEDGER, "T-1").await,
        Some(json!({KEY_ATTRIBUTE: {"S": "T-1"}, "other": {"S": "green"}})),
        "case \"a write transaction of an update, a delete and a put\": the update must have \
         been applied"
    );
    assert_eq!(
        held(&router, TABLE, "T-1").await,
        None,
        "case \"a write transaction of an update, a delete and a put\": the delete must have \
         been applied"
    );
    // A put stating only the key it addresses writes the item that key IS, with nothing beside
    // it.
    assert_eq!(
        held(&router, TABLE, "T-3").await,
        Some(json!({KEY_ATTRIBUTE: {"S": "T-3"}})),
        "case \"a write transaction of an update, a delete and a put\": the put of a key alone \
         must have written that item"
    );
}

#[tokio::test]
async fn an_entry_missing_what_its_action_takes_is_refused_before_the_transaction() {
    let router = emulator();
    let table_arn = create_table(&router).await;
    create_ledger(&router).await;
    let role = create_role(&router, "appsync-transact-refusal-role", &every_table(&table_arn))
        .await;
    let api = create_api(&router, &role).await;

    /// One row: the request object a field is handed, and the sentence AppSync refuses it
    /// with. The entry at fault sits at a stated position, so the refusal names the entry a
    /// resolver's author has to correct.
    struct Row {
        case: &'static str,
        request: Value,
        message: &'static str,
    }
    let sound = || {
        json!({
            "table": TABLE,
            "operation": "PutItem",
            "key": {KEY_ATTRIBUTE: {"S": "kept"}},
        })
    };
    let rows = vec![
        Row {
            case: "a transaction stating no entry at all",
            request: json!({"operation": "TransactWriteItems", "transactItems": []}),
            message: "TransactWriteItems requires at least one transact write item to be \
                      provided.",
        },
        Row {
            case: "a transaction stating no transactItems field at all",
            request: json!({"operation": "TransactWriteItems"}),
            message: "TransactWriteItems requires a transactItems to be provided.",
        },
        Row {
            case: "a transaction whose transactItems field carries nothing",
            request: json!({"operation": "TransactWriteItems", "transactItems": Value::Null}),
            message: "TransactWriteItems requires a transactItems to be provided.",
        },
        Row {
            case: "a put addressing no item",
            request: json!({"operation": "TransactWriteItems", "transactItems": [
                {"table": TABLE, "operation": "PutItem"},
            ]}),
            message: "TransactPutItem requires a key to be provided",
        },
        Row {
            case: "a later put addressing no item",
            request: json!({"operation": "TransactWriteItems", "transactItems": [
                sound(),
                {"table": TABLE, "operation": "PutItem",
                 "attributeValues": {"qty": {"N": 1}}},
            ]}),
            message: "TransactPutItem requires a key to be provided",
        },
        Row {
            case: "a put naming no table",
            request: json!({"operation": "TransactWriteItems", "transactItems": [
                {"operation": "PutItem", "key": {KEY_ATTRIBUTE: {"S": "nowhere"}}},
            ]}),
            message: "TransactPutItem requires a DynamoDB table to be provided.",
        },
        Row {
            case: "a later entry addressing no item",
            request: json!({"operation": "TransactWriteItems", "transactItems": [
                sound(),
                {"table": TABLE, "operation": "DeleteItem"},
            ]}),
            message: "TransactDeleteItem requires a key to be provided",
        },
        Row {
            case: "an entry naming no operation",
            request: json!({"operation": "TransactWriteItems", "transactItems": [
                {"table": TABLE, "key": {KEY_ATTRIBUTE: {"S": "nowhere"}}},
            ]}),
            message: "TransactWriteItem requires a DynamoDB table to be provided.",
        },
        Row {
            case: "a later entry naming an operation no transaction performs",
            request: json!({"operation": "TransactWriteItems", "transactItems": [
                sound(),
                {"table": TABLE, "operation": "Update",
                 "key": {KEY_ATTRIBUTE: {"S": "nowhere"}}},
            ]}),
            message: "Unsupported element '$[transactItems][1][operation]'.",
        },
        Row {
            case: "an update stating no expression",
            request: json!({"operation": "TransactWriteItems", "transactItems": [
                {"table": TABLE, "operation": "UpdateItem",
                 "key": {KEY_ATTRIBUTE: {"S": "nowhere"}}},
            ]}),
            message: "TransactUpdateItem requires an update expression to be provided.",
        },
        Row {
            case: "a check stating no condition",
            request: json!({"operation": "TransactWriteItems", "transactItems": [
                {"table": TABLE, "operation": "ConditionCheck",
                 "key": {KEY_ATTRIBUTE: {"S": "nowhere"}}},
            ]}),
            message: "TransactConditionCheck requires a condition to be provided.",
        },
        Row {
            case: "a read whose entry names no table",
            request: json!({"operation": "TransactGetItems", "transactItems": [
                {"key": {KEY_ATTRIBUTE: {"S": "nowhere"}}},
            ]}),
            message: "TransactGetItem requires a DynamoDB table to be provided.",
        },
        Row {
            case: "a read stating no entry at all",
            request: json!({"operation": "TransactGetItems", "transactItems": []}),
            message: "TransactGetItems requires at least one transact get item to be provided.",
        },
        Row {
            case: "a read stating no transactItems field at all",
            request: json!({"operation": "TransactGetItems"}),
            message: "TransactGetItems requires a transactItems to be provided.",
        },
    ];
    for row in &rows {
        // The SAME request object through both halves a resolver can be written as: the
        // sentence is one, and the class says which half produced the object.
        for (field, error_type) in [("settle", "Code"), ("settleTemplate", "MappingTemplate")] {
            let case = format!("{} through {field}", row.case);
            let (kind, message, _) = refused(
                &case,
                &api,
                &json!({
                    "query": format!(
                        "mutation Settle($request: String!) {{ {field}(request: $request) }}"
                    ),
                    "variables": {"request": row.request.to_string()},
                }),
                field,
            )
            .await;
            assert_eq!(
                (kind.as_str(), message.as_str()),
                (error_type, row.message),
                "case {case:?}: expected ({error_type:?}, {:?}), got ({kind:?}, {message:?})",
                row.message
            );
        }
    }
    // Nothing of a refused transaction reached either table: the sound entry of a row whose
    // later entry was at fault was not applied either.
    assert_eq!(
        held(&router, TABLE, "kept").await,
        None,
        "a refused transaction must write nothing at all"
    );
    // And a transaction carrying more actions than one such call takes is refused as the
    // CALLED service refuses that bound — its own class and its own constraint sentence,
    // inside the envelope a relayed refusal carries — before any entry is built.
    let entries: Vec<Value> = (0..101)
        .map(|at| {
            json!({
                "table": TABLE,
                "operation": "PutItem",
                "key": {KEY_ATTRIBUTE: {"S": format!("over-{at}")}},
            })
        })
        .collect();
    let (kind, message, _) = refused(
        "a transaction past the actions one call carries",
        &api,
        &json!({
            "query": "mutation Settle($request: String!) { settle(request: $request) }",
            "variables": {"request": json!({
                "operation": "TransactWriteItems",
                "transactItems": entries,
            }).to_string()},
        }),
        "settle",
    )
    .await;
    assert_eq!(
        kind, "DynamoDB:DynamoDbException",
        "case \"a transaction past the actions one call carries\": expected the called \
         service's own class, got {kind:?} and {message:?}"
    );
    assert!(
        message.starts_with(
            "1 validation error detected: Value at 'TransactItems' failed to satisfy \
             constraint: Member must have length less than or equal to 100"
        ) && message.contains(" (Service: DynamoDb, Status Code: 400, Request ID: "),
        "case \"a transaction past the actions one call carries\": expected the constraint \
         sentence and the relayed envelope, got {message:?}"
    );
    assert_eq!(
        held(&router, TABLE, "over-0").await,
        None,
        "a transaction past that bound must write nothing at all"
    );
}

/// RULE: a data source configured for VERSIONED items serves only the calls AppSync's conflict
/// detection is defined over — every read, every selection and every write of ONE item — and
/// refuses the calls that write MANY items at once, naming the set it does serve, with nothing
/// written.
///
/// The rows span what the rule generalises over: the call made (the write transaction of the
/// recorded case, both write batches, and the read transaction, the single-item write and the
/// selection that stay served), whether the resolver asks for the version comparison itself, and
/// — through the same request objects made against an UNVERSIONED data source over the same
/// table — that it is the versioning that decides, not the operation.
#[tokio::test]
async fn a_versioned_data_source_serves_only_the_calls_its_versioning_is_defined_over() {
    let router = emulator();
    let table_arn = create_table(&router).await;
    create_ledger(&router).await;
    let role = create_role(&router, "appsync-versioned-transact-role", &every_table(&table_arn))
        .await;
    let api = create_api(&router, &role).await;

    /// One row: the call a field is handed — built over the key it addresses, so the same row
    /// runs against a key of its own per field — and the operation the refusal names, `None`
    /// for a call a versioned data source does serve.
    struct Row {
        case: &'static str,
        id: &'static str,
        build: fn(&str) -> Value,
        refused_as: Option<&'static str>,
        writes_the_key: bool,
    }
    let rows = vec![
        Row {
            case: "a write transaction",
            id: "V-transact",
            build: |id| {
                json!({
                    "operation": "TransactWriteItems",
                    "transactItems": [{
                        "table": TABLE,
                        "operation": "PutItem",
                        "key": {KEY_ATTRIBUTE: {"S": id}},
                        "attributeValues": {"qty": {"N": 1}},
                    }],
                })
            },
            refused_as: Some("TransactWriteItems"),
            writes_the_key: true,
        },
        Row {
            case: "a put batch",
            id: "V-batch-put",
            build: |id| {
                json!({
                    "operation": "BatchPutItem",
                    "tables": {TABLE: [{KEY_ATTRIBUTE: {"S": id}, "qty": {"N": 1}}]},
                })
            },
            refused_as: Some("BatchPutItem"),
            writes_the_key: true,
        },
        Row {
            case: "a delete batch",
            id: "V-batch-delete",
            build: |id| {
                json!({
                    "operation": "BatchDeleteItem",
                    "tables": {TABLE: [{KEY_ATTRIBUTE: {"S": id}}]},
                })
            },
            refused_as: Some("BatchDeleteItem"),
            writes_the_key: false,
        },
        Row {
            case: "a single-item write",
            id: "V-one",
            build: |id| {
                json!({
                    "operation": "PutItem",
                    "key": {KEY_ATTRIBUTE: {"S": id}},
                    "attributeValues": {"qty": {"N": 1}},
                })
            },
            refused_as: None,
            writes_the_key: true,
        },
        Row {
            case: "a read transaction",
            id: "V-read",
            build: |id| {
                json!({
                    "operation": "TransactGetItems",
                    "transactItems": [{"table": TABLE, "key": {KEY_ATTRIBUTE: {"S": id}}}],
                })
            },
            refused_as: None,
            writes_the_key: false,
        },
        Row {
            case: "a selection",
            id: "V-scan",
            build: |_| json!({"operation": "Scan", "limit": 1}),
            refused_as: None,
            writes_the_key: false,
        },
    ];
    // What such a refusal states beside the operation it names: the set a versioned data source
    // DOES serve, which is one fixed sentence.
    let serves = "Datasource Versioning only supports the following operations \
                  (TransactGetItems,PutItem,BatchGetItem,Scan,Query,GetItem,DeleteItem,\
                  UpdateItem,Sync)";
    for row in &rows {
        // Both halves of the rule's own condition: a resolver that asks for the version
        // comparison and one that does not, through the SAME versioned data source.
        for field in ["versioned", "versionedDetecting"] {
            let case = format!("{} through {field}", row.case);
            let id = format!("{}-{field}", row.id);
            let body = json!({
                "query": format!(
                    "mutation V($request: String!) {{ {field}(request: $request) }}"
                ),
                "variables": {"request": (row.build)(&id).to_string()},
            });
            match row.refused_as {
                Some(operation) => {
                    let expected = format!("Unsupported operation '{operation}'. {serves}");
                    let (kind, message, _) = refused(&case, &api, &body, field).await;
                    assert_eq!(
                        (kind.as_str(), message.as_str()),
                        ("Code", expected.as_str()),
                        "case {case:?}: expected (\"Code\", {expected:?}), got ({kind:?}, \
                         {message:?})"
                    );
                    assert_eq!(
                        held(&router, TABLE, &id).await,
                        None,
                        "case {case:?}: a call a versioned data source does not serve writes \
                         nothing at all"
                    );
                }
                None => {
                    let answered = answered(&case, &api, &body, field).await;
                    assert!(
                        !answered.is_null(),
                        "case {case:?}: a call a versioned data source serves must answer a \
                         result, got {answered}"
                    );
                    assert_eq!(
                        held(&router, TABLE, &id).await.is_some(),
                        row.writes_the_key,
                        "case {case:?}: expected the key to be written {}, got otherwise",
                        row.writes_the_key
                    );
                }
            }
        }
    }
    // And the very request objects refused above are SERVED by a data source over the same
    // table that keeps no versions: what refused them is the versioning, not the operation.
    for row in rows.iter().filter(|row| row.refused_as.is_some()) {
        let case = format!("{} through an unversioned data source", row.case);
        let id = format!("{}-plain", row.id);
        let answered = answered(
            &case,
            &api,
            &json!({
                "query": "mutation Settle($request: String!) { settle(request: $request) }",
                "variables": {"request": (row.build)(&id).to_string()},
            }),
            "settle",
        )
        .await;
        assert!(
            !answered.is_null(),
            "case {case:?}: expected the call to be made, got {answered}"
        );
        assert_eq!(
            held(&router, TABLE, &id).await.is_some(),
            row.writes_the_key,
            "case {case:?}: expected the key to be written {}, got otherwise",
            row.writes_the_key
        );
    }
}

/// RULE: every reason a cancelled transaction hands the response half states the code its entry
/// was cancelled under and the sentence stating it, and carries the per-entry `item` payload only
/// for the kind of transaction that HAS one — a WRITE, whose action asks for the row its condition
/// was weighed against, where the member stands even when the called service answered no row. A
/// READ returns no item attributes with a cancellation, so each of its reasons is its code and its
/// sentence alone. The shape is the transaction KIND's, not the resolver's: the half that produced
/// the request object reads the same reasons.
///
/// The rows span what the rule generalises over: EACH kind of transaction (a read and a write)
/// through EACH half the request object can come from (APPSYNC_JS code and a Velocity mapping
/// template), where in the transaction the cancelled entry stands (a later entry and the first),
/// the code it was cancelled under (a mistyped key and a refused condition, beside the entries
/// nothing was wrong with), and whether the called service answered a row for it (a refused
/// condition that did, and entries weighed against none).
#[tokio::test]
async fn a_cancelled_transaction_reason_carries_the_members_its_kind_has() {
    let router = emulator();
    let table_arn = create_table(&router).await;
    create_ledger(&router).await;
    let role = create_role(&router, "appsync-reason-members-role", &every_table(&table_arn)).await;
    let api = create_api(&router, &role).await;
    // One row to weigh a condition against, written through the transactional resolver itself.
    answered(
        "the row a condition is weighed against",
        &api,
        &json!({
            "query": "mutation Store($id: String!, $qty: Int!, $other: String!) { \
                      store(id: $id, qty: $qty, other: $other) }",
            "variables": {"id": "R-1", "qty": 2, "other": "green"},
        }),
        "store",
    )
    .await;

    // The READ a row is driven with: a key sent with the wrong datatype cancels the whole
    // transaction, so the entry nothing was wrong with is reported too.
    let cancelled_read = json!({
        "operation": "TransactGetItems",
        "transactItems": [
            {"table": TABLE, "key": {KEY_ATTRIBUTE: {"S": "R-1"}}},
            {"table": LEDGER, "key": {KEY_ATTRIBUTE: {"N": "7"}}},
        ],
    });
    // The WRITE a row is driven with: its FIRST entry is held to a condition the stored row does
    // not meet, and the called service answers that row beside the reason.
    let cancelled_write = json!({
        "operation": "TransactWriteItems",
        "transactItems": [
            {
                "table": TABLE,
                "operation": "ConditionCheck",
                "key": {KEY_ATTRIBUTE: {"S": "R-1"}},
                "condition": {"expression": "attribute_not_exists(#k)",
                              "expressionNames": {"#k": KEY_ATTRIBUTE}},
            },
            {
                "table": LEDGER,
                "operation": "PutItem",
                "key": {KEY_ATTRIBUTE: {"S": "R-2"}},
                "attributeValues": {"other": {"S": "red"}},
            },
        ],
    });

    // One row per KIND of transaction and per half the request object came from: the reason shape
    // follows the kind alone, so the read's reasons are two members through either half and the
    // write's are three through either half.
    struct Shape<'a> {
        case: &'a str,
        /// The field the row is driven through, which is what picks the half: `read` and `settle`
        /// are written in APPSYNC_JS code, `settleTemplate` in mapping templates.
        field: &'a str,
        request: &'a Value,
        /// Exactly the members every reason of this kind carries.
        members: &'a [&'a str],
        /// The code each entry was cancelled under, in the request's own order.
        codes: &'a [&'a str],
        /// The row the first entry's condition was weighed against, where this kind reports one
        /// at all.
        weighed: Option<Value>,
    }
    let rows = [
        Shape {
            case: "a cancelled read, through an APPSYNC_JS resolver",
            field: "read",
            request: &cancelled_read,
            members: &["message", "type"],
            codes: &["None", "ValidationError"],
            weighed: None,
        },
        Shape {
            case: "a cancelled read, through a mapping template",
            field: "settleTemplate",
            request: &cancelled_read,
            members: &["message", "type"],
            codes: &["None", "ValidationError"],
            weighed: None,
        },
        Shape {
            case: "a cancelled write, through an APPSYNC_JS resolver",
            field: "settle",
            request: &cancelled_write,
            members: &["item", "message", "type"],
            codes: &["ConditionalCheckFailed", "None"],
            weighed: Some(json!({KEY_ATTRIBUTE: "R-1", "qty": 2})),
        },
        Shape {
            case: "a cancelled write, through a mapping template",
            field: "settleTemplate",
            request: &cancelled_write,
            members: &["item", "message", "type"],
            codes: &["ConditionalCheckFailed", "None"],
            weighed: Some(json!({KEY_ATTRIBUTE: "R-1", "qty": 2})),
        },
    ];
    for row in &rows {
        let Shape {
            case,
            field,
            request,
            members,
            codes,
            weighed,
        } = row;
        let query = if *field == "read" {
            "query Read($request: String!) { read(request: $request) }".to_string()
        } else {
            format!("mutation Settle($request: String!) {{ {field}(request: $request) }}")
        };
        let carried = refused(
            case,
            &api,
            &json!({
                "query": query,
                "variables": {"request": request.to_string()},
            }),
            field,
        )
        .await;
        assert_eq!(
            carried.0, "DynamoDB:TransactionCanceledException",
            "case {case:?}: expected the class DynamoDB cancels a transaction under, got \
             {carried:?}"
        );
        assert_reason_members(case, &carried.2, codes.len(), members);
        for (at, code) in codes.iter().enumerate() {
            assert_eq!(
                carried.2["cancellationReasons"][at]["type"],
                json!(code),
                "case {case:?}: expected reason {at} to state the code its entry was cancelled \
                 under, got {:?}",
                carried.2
            );
        }
        if let Some(weighed) = weighed {
            // The row where the called service answered one, and an explicit nothing on the entry
            // nothing was wrong with — the member stands on every reason of a write either way.
            assert_eq!(
                carried.2["cancellationReasons"][0]["item"],
                *weighed,
                "case {case:?}: expected the row the condition was weighed against, got {:?}",
                carried.2
            );
            assert_eq!(
                carried.2["cancellationReasons"][1]["item"],
                Value::Null,
                "case {case:?}: expected an explicit nothing on the entry nothing was wrong with, \
                 got {:?}",
                carried.2
            );
        }
    }
    // And a cancelled transaction of either kind wrote nothing, whichever half asked for it.
    assert_eq!(
        held(&router, LEDGER, "R-2").await,
        None,
        "case \"a cancelled write\": the put of a cancelled transaction must not have been applied"
    );
}

/// Assert that the value a cancelled transaction carried holds one reason per entry and that
/// EVERY one of them carries exactly `members` — a member the service does not send is absent and
/// one it does is present, whatever was answered for that entry. Which members, never their order:
/// `members` is read as a set.
fn assert_reason_members(case: &str, carried: &Value, entries: usize, members: &[&str]) {
    let expected: std::collections::BTreeSet<&str> = members.iter().copied().collect();
    let reasons = carried["cancellationReasons"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of reasons, got {carried}"));
    assert_eq!(
        reasons.len(),
        entries,
        "case {case:?}: expected one reason per entry, got {carried}"
    );
    for (at, reason) in reasons.iter().enumerate() {
        let carries: std::collections::BTreeSet<&str> = reason
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected reason {at} to be an object"))
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            carries, expected,
            "case {case:?}: expected reason {at} to carry exactly {expected:?}, got {reason}"
        );
    }
}

/// The `data` one field of a served request answered, parsed back out of the JSON text the
/// response half rendered it as — asserting the request was answered 200 and carried no
/// errors.
async fn answered(case: &str, api: &str, body: &Value, field: &str) -> Value {
    let (status, _, document) = try_post_answer(
        case,
        api,
        GRAPHQL_PATH,
        "POST",
        body,
        &[("authorization", &sigv4_material())],
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: the published endpoint {api:?} must answer"));
    assert_eq!(
        status, 200,
        "case {case:?}: a GraphQL request is answered 200, got {status} and {document}"
    );
    assert_eq!(
        document.get("errors"),
        None,
        "case {case:?}: expected no errors, got {document}"
    );
    let text = document["data"][field]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the result as text, got {document}"));
    serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case:?}: {text:?} must be JSON: {error}"))
}

/// The ONE error a refused request reported: its class, its sentence and the value it carried
/// beside them — and the assertion that the field itself resolved to nothing.
async fn refused(case: &str, api: &str, body: &Value, field: &str) -> (String, String, Value) {
    let (status, _, document) = try_post_answer(
        case,
        api,
        GRAPHQL_PATH,
        "POST",
        body,
        &[("authorization", &sigv4_material())],
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: the published endpoint {api:?} must answer"));
    assert_eq!(
        status, 200,
        "case {case:?}: a refused GraphQL request is answered 200, got {status} and {document}"
    );
    let errors = document["errors"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        errors.len(),
        1,
        "case {case:?}: expected one error, got {document}"
    );
    assert_eq!(
        document["data"][field],
        Value::Null,
        "case {case:?}: a refused field resolves to nothing, got {document}"
    );
    let error = &errors[0];
    (
        error["errorType"].as_str().unwrap_or_default().to_string(),
        error["message"].as_str().unwrap_or_default().to_string(),
        error.get("data").cloned().unwrap_or(Value::Null),
    )
}

/// What `table` holds for `id`, read through DynamoDB's OWN api — so it says what that service
/// holds rather than what the endpoint answered. `None` for a key holding no item.
async fn held(router: &MultiServiceRouter, table: &str, id: &str) -> Option<Value> {
    let read = dynamodb(
        router,
        "GetItem",
        json!({"TableName": table, "Key": {KEY_ATTRIBUTE: {"S": id}}}),
    )
    .await;
    read.get("Item").filter(|item| !item.is_null()).cloned()
}

/// Create the SECOND table a transaction of this suite spans, and wait until DynamoDB first
/// reports it `ACTIVE` — a table that is not is one no call lands on. The wait is on the
/// CONDITION that service reports, so nothing here depends on how fast the host runs.
async fn create_ledger(router: &MultiServiceRouter) {
    dynamodb(
        router,
        "CreateTable",
        json!({
            "TableName": LEDGER,
            "KeySchema": [{"AttributeName": KEY_ATTRIBUTE, "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": KEY_ATTRIBUTE, "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = dynamodb(router, "DescribeTable", json!({"TableName": LEDGER})).await;
        if described["Table"]["TableStatus"].as_str() == Some("ACTIVE") {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "setup: the second table must become ACTIVE, last read {described}"
        );
        tokio::time::sleep(POLL_SPACING).await;
    }
}

/// EVERY table of the account the role's policy admits the call on: a transaction states the
/// table of each entry itself, so the permissions weighed cover more than the one table the
/// data source names.
fn every_table(table_arn: &str) -> String {
    let (prefix, _) = table_arn
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("setup: {table_arn:?} must name a table"));
    format!("{prefix}/*")
}

/// Create the `AWS_IAM` API with [`SCHEMA`], the `AMAZON_DYNAMODB` data source reached under
/// `role_arn`, and one resolver per field — two written in APPSYNC_JS code and one in mapping
/// templates — and answer the authority its GraphQL endpoint is published on.
async fn create_api(router: &MultiServiceRouter, role_arn: &str) -> String {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": "transactional-items", "authenticationType": "AWS_IAM"})),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = published_authority(api, "GRAPHQL");
    install_schema(router, &api_id, SCHEMA).await;
    // Two data sources over the SAME table, differing only in whether they keep versions: what
    // one of them serves and the other refuses is therefore the versioning rather than the
    // table, the role or the operation.
    for (name, versioned) in [(DATA_SOURCE, false), (VERSIONED_SOURCE, true)] {
        let mut config = json!({"tableName": TABLE, "awsRegion": REGION});
        if versioned {
            config["versioned"] = json!(true);
        }
        let (status, source) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/datasources"),
            Some(json!({
                "name": name,
                "type": "AMAZON_DYNAMODB",
                "serviceRoleArn": role_arn,
                "dynamodbConfig": config,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateDataSource({name}) must answer 200, got {source}"
        );
    }
    // The field that BUILDS its entries the way AppSync documents a transactional resolver:
    // the plain values of each entry are marshalled by the helpers the runtime publishes.
    let store = format!(
        "import {{ util }} from '@aws-appsync/utils';\n\
         export function request(ctx) {{\n  \
         return {{operation: 'TransactWriteItems', transactItems: [\n    \
         {{table: '{TABLE}', operation: 'PutItem', \
         key: util.dynamodb.toMapValues({{{KEY_ATTRIBUTE}: ctx.args.id}}), \
         attributeValues: util.dynamodb.toMapValues({{qty: ctx.args.qty}})}},\n    \
         {{table: '{LEDGER}', operation: 'PutItem', \
         key: util.dynamodb.toMapValues({{{KEY_ATTRIBUTE}: ctx.args.id}}), \
         attributeValues: util.dynamodb.toMapValues({{other: ctx.args.other}})}}\n  \
         ]}};\n}}\n{RESPONSE_FUNCTION}"
    );
    let pass_through =
        format!("import {{ util }} from '@aws-appsync/utils';\n{PASS_THROUGH_REQUEST}\n{RESPONSE_FUNCTION}");
    for (type_name, field, code, source, detects_conflicts) in [
        ("Query", "read", pass_through.clone(), DATA_SOURCE, false),
        ("Mutation", "settle", pass_through.clone(), DATA_SOURCE, false),
        ("Mutation", "store", store, DATA_SOURCE, false),
        (
            "Mutation",
            "versioned",
            pass_through.clone(),
            VERSIONED_SOURCE,
            false,
        ),
        (
            "Mutation",
            "versionedDetecting",
            pass_through,
            VERSIONED_SOURCE,
            true,
        ),
    ] {
        let mut definition = json!({
            "fieldName": field,
            "kind": "UNIT",
            "dataSourceName": source,
            "code": code,
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
        });
        // The resolver that asks for the version comparison names it itself: what a versioned
        // data source serves is asserted both with such a configuration and without one.
        if detects_conflicts {
            definition["syncConfig"] = json!({
                "conflictDetection": "VERSION",
                "conflictHandler": "OPTIMISTIC_CONCURRENCY",
            });
        }
        let (status, resolver) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/{type_name}/resolvers"),
            Some(definition),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateResolver for {type_name}.{field} must answer 200, got {resolver}"
        );
    }
    // And the same request object rendered by a MAPPING TEMPLATE instead, which is the other
    // half a resolver can be written as: the template renders the very text the caller handed
    // the field, so the only difference from the field above is which half produced it.
    let (status, resolver) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Mutation/resolvers"),
        Some(json!({
            "fieldName": "settleTemplate",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "requestMappingTemplate": "$ctx.args.request",
            "responseMappingTemplate":
                "#if($ctx.error)$util.error($ctx.error.message, $ctx.error.type, $ctx.result)\
                 #end$util.toJson($util.toJson($ctx.result))",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver for Mutation.settleTemplate must answer 200, got {resolver}"
    );
    graphql
}
