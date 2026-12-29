// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE Route 53 words a refusal with, for the refusal classes this suite covers.
//!
//! The rule under test: the message of a refusal is part of its contract, so the emulator
//! states the sentence the service words that error class with — its fixed text exactly,
//! and only the parts the service varies (a name, an id, a type, a stored comment) taken
//! from the request and from the store. No refusal is worded in the emulator's own prose,
//! and none carries a prefix the service does not state.
//!
//! Six classes are pinned here, one test each, every one over a TABLE spanning what the
//! rule generalises over rather than the single request that exposed it:
//!
//! * the limit a PUBLIC hosted zone has no quota for (the zone id is the only variable
//!   part, however the request spelled it);
//! * the expression a `@pattern` requirement QUOTES — the whole-value form for the shape
//!   this service publishes that way, and the inside of the pair for every other, so both
//!   halves of that rendering are held at once;
//! * the member a health-check configuration's `Type` requires, or takes no value for,
//!   over the types and members the gate covers and over BOTH operations that persist a
//!   configuration;
//! * the ORDER a refused enum value lists the accepted set in, for the hosted zone's tier;
//! * the three sentences the record-set protection listing words its own refusals with;
//! * the change refused by a PROTECTION, over the three change actions and over a
//!   protection with and without a comment.
//!
//! Every test drives the service through the real router, using the same harness the
//! sibling suites use, so what is asserted is the HTTP/restXml behaviour a client sees.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, change_batch_body, create_zone_ok, router, Reply};

/// The one input error this service's model declares for an input it cannot use
/// (`smithy_query(query="shape",shape="InvalidInput")`).
const INVALID_INPUT: &str = "InvalidInput";

/// The `Error/Message` of a reply, or the whole body when it carries none.
fn message_of(reply: &Reply, case: &str) -> String {
    reply
        .first("Error/Message")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the refusal must carry an Error/Message; body {}",
                reply.body
            )
        })
        .to_string()
}

/// Assert the status and the wire error code of a refusal.
fn assert_refused(reply: &Reply, case: &str, status: u16, code: &str) {
    assert_eq!(
        (reply.status, reply.error_code()),
        (status, code),
        "case {case:?}: expected {status} {code}, got {} {:?}; body {}",
        reply.status,
        reply.error_code(),
        reply.body
    );
}

// ---------------------------------------------------------------------------
// GetHostedZoneLimit: the limit a public hosted zone has no quota for
// ---------------------------------------------------------------------------

/// The limit type only a PRIVATE hosted zone has a quota for: "the maximum number of Amazon
/// VPCs that you can associate with the specified private hosted zone"
/// (`smithy_query(query="doc",shape="GetHostedZoneLimitRequest",member="Type")`).
const MAX_VPCS_ASSOCIATED_BY_ZONE: &str = "MAX_VPCS_ASSOCIATED_BY_ZONE";

/// The other member of `HostedZoneLimitType`, which every zone has a quota for.
const MAX_RRSETS_BY_ZONE: &str = "MAX_RRSETS_BY_ZONE";

#[tokio::test]
async fn a_public_zone_asked_for_a_private_zone_limit_is_refused_by_its_id() {
    // The rows differ in the zone's name shape and in how the request spells its id (bare,
    // or the `/hostedzone/`-prefixed form a `HostedZone` hands back): the sentence is fixed
    // text and the id is its ONE variable part, reported in the bare form whichever
    // spelling arrived.
    let router = router();
    let rows = [
        ("public-apex.example.com", "worded-public-one", false),
        ("deep.sub.public.example.org", "worded-public-two", false),
        ("prefixed.example.net.", "worded-public-three", true),
    ];

    for (name, caller_reference, prefixed) in rows {
        let zone = create_zone_ok(&router, name, caller_reference).await;
        let addressed = if prefixed {
            format!("%2Fhostedzone%2F{zone}")
        } else {
            zone.clone()
        };
        let case = format!("{name} asked for its VPC limit as {addressed}");

        let refused = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzonelimit/{addressed}/{MAX_VPCS_ASSOCIATED_BY_ZONE}"),
            "",
        )
        .await;
        assert_refused(&refused, &case, 400, "HostedZoneNotPrivate");
        let expected = format!("{zone} is not a private hosted zone");
        let got = message_of(&refused, &case);
        assert_eq!(
            got, expected,
            "case {case:?}: expected the message {expected:?}, got {got:?}"
        );

        // The control that makes this a refusal of the LIMIT and not of the zone: the quota
        // every zone has is still reported for the very same zone.
        let served = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzonelimit/{addressed}/{MAX_RRSETS_BY_ZONE}"),
            "",
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the record-set quota is reported for a public zone, got {} with \
             body {}",
            served.status, served.body
        );
    }
}

// ---------------------------------------------------------------------------
// The expression a @pattern requirement quotes
// ---------------------------------------------------------------------------

/// The expression `com.amazonaws.route53#ChangeHistoryTimeBound` declares, which this
/// service publishes exactly as declared — the pair that makes the match account for the
/// whole value included
/// (`smithy_query(query="shape",shape="ChangeHistoryTimeBound")`).
const CHANGE_HISTORY_TIME_BOUND_PATTERN: &str = concat!(
    r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])",
    r"T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]{1,9})?",
    r"(Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])$"
);

/// The expression `com.amazonaws.route53#UUID` declares, as this service publishes it: the
/// model's `^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$`
/// (`smithy_query(query="shape",shape="UUID")`) less that pair.
const UUID_PATTERN: &str = "[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}";

/// The requirement clause a `@pattern` violation states.
fn pattern_clause(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The whole message one violated constraint is stated in.
fn one_violation(value: &str, field: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{field}' failed to satisfy \
         constraint: {requirement}"
    )
}

#[tokio::test]
async fn a_pattern_requirement_quotes_the_expression_this_service_publishes() {
    // The rows span both halves of the rendering and what each generalises over: the two
    // members of the change history that are bounded by an instant (the same shape, so the
    // same published expression), several values that break the expression in different
    // ways — and, as the control, a member of the shape this service publishes WITHOUT the
    // whole-value pair, in two of the bindings it arrives in.
    let router = router();
    let zone = create_zone_ok(&router, "pattern-quote.example.com", "worded-pattern").await;

    let time_bound_values = [
        // A date and time with no zone designator at all.
        "2099-01-01T00:00:00",
        // A month outside the range the expression admits.
        "2099-13-01T00:00:00Z",
        // A time of day that is no time of day.
        "2099-01-01T25:00:00Z",
        // Not an instant at all.
        "yesterday",
    ];
    for member in ["submittedafter", "submittedbefore"] {
        for value in time_bound_values {
            let case = format!("{member}={value}");
            let reply = call(
                &router,
                "GET",
                &format!("/2013-04-01/hostedzone/{zone}/rrsetchanges?{member}={value}"),
                "",
            )
            .await;
            assert_refused(&reply, &case, 400, INVALID_INPUT);
            // The member is reported at the field the API spells it, which is the member
            // name in lowerCamel.
            let field = match member {
                "submittedafter" => "submittedAfter",
                _ => "submittedBefore",
            };
            let expected = one_violation(
                value,
                field,
                &pattern_clause(CHANGE_HISTORY_TIME_BOUND_PATTERN),
            );
            let got = message_of(&reply, &case);
            assert_eq!(
                got, expected,
                "case {case:?}: expected the message {expected:?}, got {got:?}"
            );
        }
    }

    // The other half of the rule: an expression this service publishes without the pair is
    // quoted without it, so one API states both forms.
    for (case, method, uri) in [
        (
            "the collection read",
            "GET",
            "/2013-04-01/cidrcollection/not-a-collection-uuid",
        ),
        (
            "the collection's blocks",
            "GET",
            "/2013-04-01/cidrcollection/not-a-collection-uuid/cidrblocks",
        ),
    ] {
        let reply = call(&router, method, uri, "").await;
        assert_refused(&reply, case, 400, INVALID_INPUT);
        let got = message_of(&reply, case);
        let expected = one_violation(
            "not-a-collection-uuid",
            "id",
            &pattern_clause(UUID_PATTERN),
        );
        assert_eq!(
            got, expected,
            "case {case:?}: expected the message {expected:?}, got {got:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The member a health-check configuration's Type requires
// ---------------------------------------------------------------------------

/// `CreateHealthCheck` for one configuration.
async fn create_health_check(
    router: &MultiServiceRouter,
    caller_reference: &str,
    config: &str,
) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/healthcheck",
        &format!(
            "<CreateHealthCheckRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <CallerReference>{caller_reference}</CallerReference>\
             <HealthCheckConfig>{config}</HealthCheckConfig></CreateHealthCheckRequest>"
        ),
    )
    .await
}

/// One configuration that does not hold together, and the sentence it is refused with.
struct ConfigRow {
    case: &'static str,
    config: &'static str,
    message: &'static str,
}

#[tokio::test]
async fn a_configuration_that_does_not_hold_together_is_refused_in_route_53s_own_words() {
    // The rows span the members a `Type` requires (the alarm an alarm-reading check is
    // defined by, the string a string-match check searches for) and the member a `Type`
    // takes no value for (the port of a check that reaches no endpoint), across the types
    // each rule covers — including the two string-match types, which share ONE sentence
    // because the sentence is about the class of check rather than about either type.
    let rows = [
        ConfigRow {
            case: "a CLOUDWATCH_METRIC check with no AlarmIdentifier",
            config: "<Type>CLOUDWATCH_METRIC</Type>\
                     <InsufficientDataHealthStatus>Healthy</InsufficientDataHealthStatus>",
            message: "Alarm identifier must not be null.",
        },
        ConfigRow {
            case: "an HTTP_STR_MATCH check with no SearchString",
            config: "<Type>HTTP_STR_MATCH</Type><IPAddress>8.8.8.80</IPAddress>",
            message: "String match health checks must have a search string specified.",
        },
        ConfigRow {
            case: "an HTTPS_STR_MATCH check with no SearchString",
            config: "<Type>HTTPS_STR_MATCH</Type>\
                     <FullyQualifiedDomainName>no-string.example.com\
                     </FullyQualifiedDomainName>",
            message: "String match health checks must have a search string specified.",
        },
        ConfigRow {
            case: "a CALCULATED check carrying a Port",
            config: "<Type>CALCULATED</Type><Port>80</Port><HealthThreshold>0</HealthThreshold>",
            message: "Invalid parameter : Calculated health checks must not have a port \
                      specified.",
        },
        ConfigRow {
            case: "a CLOUDWATCH_METRIC check carrying a Port",
            config: "<Type>CLOUDWATCH_METRIC</Type><Port>80</Port>\
                     <AlarmIdentifier><Region>us-east-1</Region><Name>unhealthy</Name>\
                     </AlarmIdentifier>",
            message: "Invalid parameter : CloudWatch metric health checks must not have a port \
                      specified.",
        },
    ];

    let router = router();
    for (index, row) in rows.iter().enumerate() {
        let reply = create_health_check(&router, &format!("worded-config-{index}"), row.config)
            .await;
        assert_refused(&reply, row.case, 400, INVALID_INPUT);
        let got = message_of(&reply, row.case);
        assert_eq!(
            got, row.message,
            "case {:?}: expected the message {:?}, got {got:?}",
            row.case, row.message
        );
    }
}

#[tokio::test]
async fn an_update_states_the_same_sentence_the_create_states() {
    // The gate belongs to the CONFIGURATION rather than to the operation, so the
    // configuration an update would leave behind is refused in the same words — read back
    // through the check the update did not change.
    let router = router();
    let created = create_health_check(
        &router,
        "worded-update-calculated",
        "<Type>CALCULATED</Type><HealthThreshold>0</HealthThreshold>",
    )
    .await;
    assert_eq!(
        created.status, 201,
        "creating the calculated check: expected 201, got {} with body {}",
        created.status, created.body
    );
    let id = created
        .first("HealthCheck/Id")
        .unwrap_or_else(|| {
            panic!(
                "the created check must carry HealthCheck/Id; body {}",
                created.body
            )
        })
        .to_string();

    let case = "updating a calculated check with a port";
    let refused = call(
        &router,
        "POST",
        &format!("/2013-04-01/healthcheck/{id}"),
        "<UpdateHealthCheckRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
         <Port>80</Port></UpdateHealthCheckRequest>",
    )
    .await;
    assert_refused(&refused, case, 400, INVALID_INPUT);
    let got = message_of(&refused, case);
    let expected = "Invalid parameter : Calculated health checks must not have a port specified.";
    assert_eq!(
        got, expected,
        "case {case:?}: expected the message {expected:?}, got {got:?}"
    );

    // The refused update changed nothing: the check still reads back without a port.
    let read = call(&router, "GET", &format!("/2013-04-01/healthcheck/{id}"), "").await;
    assert_eq!(
        (read.status, read.first("HealthCheckConfig/Port")),
        (200, None),
        "a refused update must leave the configuration alone; body {}",
        read.body
    );
}

// ---------------------------------------------------------------------------
// UpdateHostedZoneTier: the order the accepted value set is listed in
// ---------------------------------------------------------------------------

/// `HostedZoneTier`'s value set, in the order this service states it when it refuses a
/// value outside it. NOT the model's declaration order, which is `STANDARD, ADVANCED`
/// (`smithy_query(query="shape",shape="HostedZoneTier")`).
const HOSTED_ZONE_TIER_VALUE_SET: &str = "[ADVANCED, STANDARD]";

#[tokio::test]
async fn a_refused_hosted_zone_tier_lists_the_accepted_set_in_the_order_the_service_states_it() {
    // The rows differ in the value refused — a tier that does not exist, a modelled tier in
    // the wrong case, and the empty value — because the ORDER inside the brackets belongs
    // to the enum shape and not to what the request happened to send.
    let router = router();
    let zone = create_zone_ok(&router, "tier-order.example.com", "worded-tier").await;

    for value in ["PREMIUM", "standard", "Advanced", ""] {
        let case = format!("HostedZoneTier={value:?}");
        let reply = call(
            &router,
            "POST",
            &format!("/2013-04-01/hostedzone/{zone}/tier"),
            &format!(
                "<UpdateHostedZoneTierRequest \
                 xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
                 <HostedZoneTier>{value}</HostedZoneTier></UpdateHostedZoneTierRequest>"
            ),
        )
        .await;
        assert_refused(&reply, &case, 400, INVALID_INPUT);
        let got = message_of(&reply, &case);
        let expected = one_violation(
            value,
            "hostedZoneTier",
            &format!("Member must satisfy enum value set: {HOSTED_ZONE_TIER_VALUE_SET}"),
        );
        assert_eq!(
            got, expected,
            "case {case:?}: expected the message {expected:?}, got {got:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// ListResourceRecordSetProtections: the sentences this listing words
// ---------------------------------------------------------------------------

/// One refused request to the protections listing, and the refusal it earns.
struct ListingRow {
    case: &'static str,
    query: &'static str,
    code: &'static str,
    message: &'static str,
}

#[tokio::test]
async fn the_protection_listing_words_its_own_refusals() {
    // The rows span the three things this listing refuses — a start position that names a
    // type without a name (with no name at all and with an empty one), a page size that is
    // not a positive integer (zero, negative and the smallest integer there is), and a
    // token the listing never minted (several shapes of token) — plus the served controls
    // that bound each rule.
    let rows = [
        ListingRow {
            case: "a start type with no start name",
            query: "?type=A",
            code: INVALID_INPUT,
            message: "StartRecordType requires StartRecordName.",
        },
        ListingRow {
            case: "a start type with an empty start name",
            query: "?type=CNAME&name=",
            code: INVALID_INPUT,
            message: "StartRecordType requires StartRecordName.",
        },
        ListingRow {
            case: "a page size of zero",
            query: "?maxresults=0",
            code: INVALID_INPUT,
            message: "maxresults must be a positive integer.",
        },
        ListingRow {
            case: "a negative page size",
            query: "?maxresults=-1",
            code: INVALID_INPUT,
            message: "maxresults must be a positive integer.",
        },
        ListingRow {
            case: "the smallest page size an Integer admits",
            query: "?maxresults=-2147483648",
            code: INVALID_INPUT,
            message: "maxresults must be a positive integer.",
        },
        ListingRow {
            case: "a garbled token",
            query: "?nexttoken=garbled-token-xyz9",
            code: "InvalidPaginationToken",
            message: "The nextToken provided is invalid.",
        },
        ListingRow {
            case: "a token naming a pair the zone does not protect",
            query: "?nexttoken=absent.worded.example.com.:TXT",
            code: "InvalidPaginationToken",
            message: "The nextToken provided is invalid.",
        },
    ];

    let router = router();
    let zone = create_zone_ok(&router, "worded.example.com", "worded-protections").await;
    let created = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection"),
        "<CreateResourceRecordSetProtectionsRequest \
         xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><Protections>\
         <ResourceRecordSetProtectionConfig><RecordName>www.worded.example.com</RecordName>\
         <RecordType>A</RecordType></ResourceRecordSetProtectionConfig>\
         </Protections></CreateResourceRecordSetProtectionsRequest>",
    )
    .await;
    assert_eq!(
        created.status, 200,
        "seeding a protection: expected 200, got {} with body {}",
        created.status, created.body
    );

    for row in &rows {
        let reply = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection{}", row.query),
            "",
        )
        .await;
        assert_refused(&reply, row.case, 400, row.code);
        let got = message_of(&reply, row.case);
        assert_eq!(
            got, row.message,
            "case {:?}: expected the message {:?}, got {got:?}",
            row.case, row.message
        );
    }

    // The controls: a start position that names both, the smallest page a listing can
    // serve, and the token the listing itself mints are all served.
    for (case, query) in [
        ("a start name with a type", "?name=www.worded.example.com&type=A"),
        ("the smallest page size", "?maxresults=1"),
        ("a token the listing minted", "?nexttoken=www.worded.example.com.:A"),
    ] {
        let reply = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection{query}"),
            "",
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            reply.status, reply.body
        );
    }
}

// ---------------------------------------------------------------------------
// ChangeResourceRecordSets: the change a protection refuses
// ---------------------------------------------------------------------------

/// The zone whose record sets the protections below pin.
const PROTECTED_APEX: &str = "guarded.example.com";

/// One protected pair: the name and type, and the comment the protection carries.
struct ProtectedRow {
    case: &'static str,
    record_name: &'static str,
    record_type: &'static str,
    value: &'static str,
    comment: Option<&'static str>,
}

#[tokio::test]
async fn a_change_to_a_protected_record_set_states_the_protection_and_the_remedy() {
    // The rows span what the sentence varies over — the protected name and type, and
    // whether the protection carries a comment ("If you don't specify a comment, the
    // protection doesn't have a comment") — crossed with the three change actions, since
    // all three write the record sets with that name and type.
    let rows = [
        ProtectedRow {
            case: "a subdomain protected with a comment",
            record_name: "www.guarded.example.com",
            record_type: "A",
            value: "192.0.2.10",
            comment: Some("Serves the storefront; ask the DNS owners before editing."),
        },
        ProtectedRow {
            case: "the apex protected with no comment",
            record_name: PROTECTED_APEX,
            record_type: "TXT",
            value: "\"v=spf1 -all\"",
            comment: None,
        },
    ];

    let router = router();
    let zone = create_zone_ok(&router, PROTECTED_APEX, "worded-protection-gate").await;
    let entries: String = rows
        .iter()
        .map(|row| {
            let comment = row
                .comment
                .map(|text| format!("<Comment>{text}</Comment>"))
                .unwrap_or_default();
            format!(
                "<ResourceRecordSetProtectionConfig><RecordName>{}</RecordName>\
                 <RecordType>{}</RecordType>{comment}</ResourceRecordSetProtectionConfig>",
                row.record_name, row.record_type
            )
        })
        .collect();
    let created = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection"),
        &format!(
            "<CreateResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><Protections>{entries}\
             </Protections></CreateResourceRecordSetProtectionsRequest>"
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "seeding the protections: expected 200, got {} with body {}",
        created.status, created.body
    );

    for row in &rows {
        for action in ["CREATE", "UPSERT", "DELETE"] {
            let case = format!("{} {action}", row.case);
            let reply = call(
                &router,
                "POST",
                &format!("/2013-04-01/hostedzone/{zone}/rrset"),
                &change_batch_body(
                    &format!(
                        "<Change><Action>{action}</Action><ResourceRecordSet>\
                         <Name>{}</Name><Type>{}</Type><TTL>300</TTL><ResourceRecords>\
                         <ResourceRecord><Value>{}</Value></ResourceRecord></ResourceRecords>\
                         </ResourceRecordSet></Change>",
                        row.record_name, row.record_type, row.value
                    ),
                    None,
                ),
            )
            .await;
            assert_refused(&reply, &case, 400, "InvalidChangeBatch");
            let comment = row.comment.map_or_else(String::new, |text| {
                format!(" Protection comment: \"{text}\".")
            });
            let expected = format!(
                "[RRSet with DNS name {}., type {} is protected and cannot be changed.{comment} \
                 Call DeleteResourceRecordSetProtections for this record set before changing \
                 it.]",
                row.record_name, row.record_type
            );
            let got = message_of(&reply, &case);
            assert_eq!(
                got, expected,
                "case {case:?}: expected the message {expected:?}, got {got:?}"
            );
        }
    }

    // The protection is what refuses the change, so lifting it is what lets the change
    // through — the remedy the sentence names.
    let removed = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone}/rrsetprotection/delete"),
        &format!(
            "<DeleteResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><Protections>\
             <ResourceRecordSetProtectionKey><RecordName>{}</RecordName><RecordType>{}\
             </RecordType></ResourceRecordSetProtectionKey></Protections>\
             </DeleteResourceRecordSetProtectionsRequest>",
            rows[0].record_name, rows[0].record_type
        ),
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "lifting the protection: expected 200, got {} with body {}",
        removed.status, removed.body
    );
    let served = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone}/rrset"),
        &change_batch_body(
            &format!(
                "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{}</Name>\
                 <Type>{}</Type><TTL>300</TTL><ResourceRecords><ResourceRecord>\
                 <Value>{}</Value></ResourceRecord></ResourceRecords></ResourceRecordSet>\
                 </Change>",
                rows[0].record_name, rows[0].record_type, rows[0].value
            ),
            None,
        ),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "once the protection is gone the change is served, got {} with body {}",
        served.status, served.body
    );
}
