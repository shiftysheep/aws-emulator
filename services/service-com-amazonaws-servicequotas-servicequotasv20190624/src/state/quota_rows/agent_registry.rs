// SPDX-License-Identifier: CC0-1.0

//! AWS Agent Registry's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudWatch publishes AWS Agent Registry's call counts
/// under, which is the `Service` dimension of every metered row of this catalog.
const AGENT_REGISTRY_USAGE_SERVICE: &str = "Agent Registry";

/// One AWS Agent Registry API REQUEST-RATE quota: `<api> requests per second`, the most
/// requests to that one operation the registry serves per second per account in a
/// Region.
///
/// The registry publishes a rate quota for each of its API operations, and every member
/// of such a row but the operation's own name and the limit is the same across the
/// class: the `QuotaName` is the operation's name followed by `requests per second`, the
/// value is counted in `Count/Second`, the window is one second, the usage metric is
/// that operation's `AWS/Usage` `CallCount` ([`call_count_metric`]), and the
/// `Description` opens on the sentence the class is published with
/// ([`agent_registry_rate_sentence`]), which names the account and the Region the rate is
/// counted on. Those are the quota's PUBLISHED members, so one constructor fills them and
/// two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `agent-registry`, which this catalog's
/// `L-7F384C37` row is cited from — including that row's published sentence, stated
/// verbatim by the evidence behind this catalog — for the class's name form, its unit,
/// its one-second window, its call-count metric and the sentence above.
///
/// The per-second LIMIT and `Adjustable` are NOT facts of the class: each belongs to the
/// one operation the row is published for, so both are stated per row
/// ([`AGENT_REGISTRY_REQUEST_RATE`], [`agent_registry_quotas`]). Neither is the whole
/// `Description`: a row whose own published sentence carries a further clause states it
/// per row ([`agent_registry_carve_out_sentence`]).
fn agent_registry_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} requests per second"),
        requests_per_second,
    )
    .unit("Count/Second")
    .period(1, "SECOND")
    .metric(call_count_metric(AGENT_REGISTRY_USAGE_SERVICE, api_name))
    .describe(&agent_registry_rate_sentence(api_name))
}

/// The sentence the registry publishes for a row of its request-rate class: the operation
/// the rate throttles, and the account-and-Region plane its requests are counted on.
///
/// It is stated here rather than inside [`agent_registry_request_rate`] because two rows of
/// the class publish it followed by a CARVE-OUT sentence naming the requests that are
/// counted against a quota of their own, and those rows word that opening from this one
/// function rather than from a second copy of it.
fn agent_registry_rate_sentence(api_name: &str) -> String {
    format!("The maximum number of {api_name} API requests per second per account per Region")
}

/// The sentence the registry adds to the rate row of an operation whose KEYWORD requests
/// are counted against a quota of their own: the opening sentence of the class, then the
/// clause that carves those requests out.
///
/// SOURCE: the recorded default-quota listing of `agent-registry`, which states exactly
/// this carve-out at the end of the sentences of `L-7F384C37` and `L-255B1802`, each after
/// its own opening sentence, with the requests named as each of the two rows names them.
fn agent_registry_carve_out_sentence(api_name: &str, carved_out: &str) -> String {
    format!(
        "{}. {carved_out} are excluded, as they have their own quota.",
        agent_registry_rate_sentence(api_name)
    )
}

/// The sentence the registry publishes for the row that throttles the KEYWORD searches of
/// its MCP invocation: the operation whose requests are counted, the account-and-Region
/// plane of the class, and which of that operation's requests are counted against the
/// quota — the ones that run a keyword search with the registry's own search tool.
///
/// SOURCE: the recorded default-quota listing of `agent-registry`, which states exactly this
/// sentence under `L-7AB80D39`, naming the tool the carve-out sentences of this catalog name
/// ([`agent_registry_carve_out_sentence`]). It words the counted requests as the operation's
/// own rather than as its `API` requests, which is why it is not the class's sentence
/// ([`agent_registry_rate_sentence`]) with a clause after it.
fn agent_registry_keyword_search_sentence(api_name: &str, search_tool: &str) -> String {
    format!(
        "The maximum number of {api_name} requests per second per account per Region that \
         run a KEYWORD search with the {search_tool} tool"
    )
}

/// The sentence the registry publishes for the row that throttles the requests of ONE
/// `searchType` of a search operation: the operation whose requests are counted, the search
/// type they carry, and the account-and-Region plane of the class.
///
/// SOURCE: the recorded default-quota listing of `agent-registry`, which states exactly this
/// sentence under `L-181BC0B0`. It names the counted requests as the operation's `API`
/// requests, the way the class's own sentence does ([`agent_registry_rate_sentence`]), with
/// the search type stated between those requests and the plane they are counted on, which is
/// why it is not that sentence with a clause after it.
fn agent_registry_search_type_sentence(api_name: &str, search_type: &str) -> String {
    format!(
        "The maximum number of {api_name} API requests with searchType {search_type} per \
         second per account per Region"
    )
}

/// The requests per second each of the three rows below is published at.
///
/// SOURCE: the recorded default-quota listing of `agent-registry`. It is cited PER ROW,
/// not as a fact of the class: a replay of that listing against this catalog reports no
/// divergence on any of `L-7F384C37`, `L-4BB62FF5`, `L-0CAE3C7F`, the RECORD-reading row
/// `L-67DB47D8` or the APPROVAL-submitting row `L-6E19E834`, and that evidence states this
/// same rate for the record-listing row (`L-2ECDF0F2`), for the rows it states member for
/// member (`L-8164FDE4`, `L-ECDA7BFC`, `L-F9E1296A`) and for `L-67DB47D8`, whose unit,
/// window, metric, rate and adjustability it states member for member too, while the
/// `GetRegistry`, `ListRegistries` and `CreateRegistry` rows below each carry a rate of
/// their own — so the class has no one rate and a further row of it is filled in from here
/// only where that evidence states the row's operation and the replay of the listing
/// reports no divergence on the row (`L-255B1802`, `L-6E19E834`), marked where it is built.
const AGENT_REGISTRY_REQUEST_RATE: f64 = 10.0;

/// AWS Agent Registry's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `agent-registry` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// agent-registry` reports), and the recorded default-quota listing of that code for
/// which `QuotaCode` names which operation's rate, what that rate is, and the registry
/// plane's own published name, default and window.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest
/// of that listing's codes name no operation this catalog can cite, or state no default
/// value for the quota they publish, so they are left to the default-quota-set gap
/// rather than published under a guessed fact.
pub(in crate::state) fn agent_registry_quotas() -> Vec<QuotaRow> {
    vec![
        agent_registry_request_rate(
            "BatchGetDiscoverableRegistryRecord",
            AGENT_REGISTRY_REQUEST_RATE,
        )
        .code("L-0CAE3C7F"),
        // The one rate row of this class the evidence states a rate of its own for, and
        // the one beside `L-4BB62FF5` the registry publishes as NOT adjustable.
        // The DISCOVERABLE-RECORD listing, published under the code the recorded listing
        // states the operation, the rate and the adjustability of — one of the few rate rows
        // this registry publishes as ADJUSTABLE.
        agent_registry_request_rate(
            "ListDiscoverableRegistryRecords",
            AGENT_REGISTRY_REQUEST_RATE,
        )
        .code("L-1538F37F"),
        agent_registry_request_rate("GetRegistry", 5.0)
            .code("L-160B222D")
            .fixed(),
        // The KEYWORD share of the DISCOVERABLE-RECORD search rate: the quota the carve-out
        // sentence of `L-255B1802` names as the one those requests are counted against,
        // published under the code the recorded listing states its name, its unit, its
        // window, its rate, its adjustability and its own sentence under — the sentence that
        // names the search type the counted requests carry
        // ([`agent_registry_search_type_sentence`]) rather than reading the class's wording
        // off the row's own name.
        agent_registry_request_rate("SearchDiscoverableRegistryRecords KEYWORD", 50.0)
            .code("L-181BC0B0")
            .describe(&agent_registry_search_type_sentence(
                "SearchDiscoverableRegistryRecords",
                "KEYWORD",
            )),
        // The REGISTRY plane of an account: a count of resources rather than a call
        // rate, so it is metered by that plane's `AWS/Usage` resource count and carries
        // the five-minute window those counts are published over instead of the class's
        // one-second rate window. `Resource` is the series CloudWatch publishes the
        // count under, which is the RESOURCE TYPE the plane counts (the form the
        // resource planes of `appconfig` carry), not the plane's own name. Its published
        // sentence is the one the recorded listing states for this code, worded around
        // the registries an account may create rather than around a call rate.
        quota("Registries per Account", 10.0)
            .code("L-197AC8CB")
            .describe(
                "The maximum number of registries that can be created per account per Region",
            )
            .metric(usage_metric(
                AGENT_REGISTRY_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "Registry"),
                    ("Type", "Resource"),
                ],
            )),
        // The DISCOVERABLE-RECORD search, which the recorded listing publishes as
        // ADJUSTABLE against most of this catalog's rate rows. That listing states the
        // operation its code publishes and that adjustability but not the row's own
        // figure, so it carries the rate of its own CLASS
        // ([`AGENT_REGISTRY_REQUEST_RATE`], the figure every sourced row of the class but
        // the two registry reads below publishes) and that figure is replaced the moment
        // the row's own is stated.
        agent_registry_request_rate(
            "SearchDiscoverableRegistryRecords",
            AGENT_REGISTRY_REQUEST_RATE,
        )
        .code("L-255B1802")
        // The KEYWORD searches of this operation are counted against the quota the
        // `InvokeRegistryMcp` keyword-search row below publishes, so the row's published
        // sentence carves them out — the recorded listing states that carve-out under this
        // code, worded for the requests this operation names them by.
        .describe(&agent_registry_carve_out_sentence(
            "SearchDiscoverableRegistryRecords",
            "Requests with searchType KEYWORD",
        )),
        agent_registry_request_rate("ListRegistryRecords", AGENT_REGISTRY_REQUEST_RATE)
            .code("L-2ECDF0F2")
            // One of the rate rows this registry publishes as NOT adjustable, as the
            // recorded listing states for this code.
            .fixed(),
        // The registry DELETE, published under the code the recorded listing states the
        // operation and the adjustability of. That listing states no figure of its own for
        // the row, so it carries the rate this registry publishes for the other operations
        // of the REGISTRY itself (`L-160B222D`, `GetRegistry`, `L-54A26A66`,
        // `ListRegistries`, and `L-81AC7820`, `CreateRegistry`, all stated at this figure)
        // rather than the figure of its RECORD operations, and is replaced the moment this
        // code's own figure can be sourced.
        agent_registry_request_rate("DeleteRegistry", 5.0)
            .code("L-46414A87")
            .fixed(),
        agent_registry_request_rate("DeleteRegistryRecord", AGENT_REGISTRY_REQUEST_RATE)
            .code("L-4BB62FF5")
            // The one row of this class the recorded listing publishes as NOT
            // adjustable, against the registry's other rate rows.
            .fixed(),
        // The TAG-writing rate, published under the code the recorded listing states the
        // operation, the unit, the rate, the call count and the adjustability of.
        agent_registry_request_rate("TagResource", AGENT_REGISTRY_REQUEST_RATE)
            .code("L-51701B73")
            .fixed(),
        // The registry-LISTING row, published at a rate of its own like `GetRegistry`
        // above rather than at the class's, as the evidence behind this catalog states
        // for this code.
        agent_registry_request_rate("ListRegistries", 5.0)
            .code("L-54A26A66")
            .fixed(),
        // The RECORD read, the row of this catalog whose unit, window, call count, rate and
        // adjustability the evidence behind this catalog states member for member.
        agent_registry_request_rate("GetRegistryRecord", AGENT_REGISTRY_REQUEST_RATE)
            .code("L-67DB47D8")
            .fixed(),
        // The record APPROVAL submission, published under the code that evidence states the
        // operation of. It states neither the row's own figure nor its adjustability, so the
        // row carries the rate of its own CLASS and the adjustability the registry publishes
        // its rate rows with — not adjustable, as every sourced rate row of this catalog but
        // `L-0CAE3C7F`, `L-255B1802` and `L-7F384C37` — and a replay of the recorded listing
        // against this catalog reports no divergence on the row, which is what corroborates
        // both.
        agent_registry_request_rate(
            "SubmitRegistryRecordForApproval",
            AGENT_REGISTRY_REQUEST_RATE,
        )
        .code("L-6E19E834")
        .fixed(),
        // The KEYWORD-SEARCH share of the registry's MCP invocation rate: the quota the two
        // carve-out sentences of this catalog name as the one those searches are counted
        // against, published under the code the recorded listing states its name, its unit,
        // its rate and its own sentence under — the sentence that names the search tool the
        // counted requests are made with ([`agent_registry_keyword_search_sentence`]) rather
        // than reading the class's wording off the row's own name.
        agent_registry_request_rate("InvokeRegistryMcp KEYWORD search", 50.0)
            .code("L-7AB80D39")
            .describe(&agent_registry_keyword_search_sentence(
                "InvokeRegistryMcp",
                "search_discoverable_registry_records_paginated",
            )),
        agent_registry_request_rate("InvokeRegistryMcp", AGENT_REGISTRY_REQUEST_RATE)
            .code("L-7F384C37")
            // The KEYWORD searches made through the registry's own search tool are counted
            // against the keyword-search quota above, so this row's published sentence
            // carves them out — the recorded listing states that carve-out under this code,
            // naming the tool those searches are made with.
            .describe(&agent_registry_carve_out_sentence(
                "InvokeRegistryMcp",
                "KEYWORD searches using the search_discoverable_registry_records_paginated \
                 tool",
            )),
        // The TAG-reading rate, published under the code the recorded listing states the
        // operation, the rate and the adjustability of.
        agent_registry_request_rate("ListTagsForResource", AGENT_REGISTRY_REQUEST_RATE)
            .code("L-8164FDE4")
            .fixed(),
        // The registry CREATION, published under the code that evidence states the operation
        // of. That evidence states neither the row's own figure nor its adjustability, so the
        // row carries the rate this registry publishes for the other operations of the
        // REGISTRY itself (`L-160B222D`, `GetRegistry`, and `L-54A26A66`, `ListRegistries`,
        // both stated at this figure) rather than the figure of its RECORD operations, and
        // the adjustability its rate rows carry; a replay of the recorded listing against
        // this catalog reports no divergence on the row, which is what corroborates both.
        agent_registry_request_rate("CreateRegistry", 5.0)
            .code("L-81AC7820")
            .fixed(),
        // The RECORD creation, published under the code the recorded listing states the
        // operation, the rate and the adjustability of — a rate of its own, the figure this
        // registry publishes for the operations of the registry itself.
        agent_registry_request_rate("CreateRegistryRecord", 5.0)
            .code("L-85B05706")
            .fixed(),
        // The RECORD update, published under the code the recorded listing states the
        // operation, the rate and the adjustability of — a rate of its own, the figure this
        // registry publishes for the operations of the registry itself.
        agent_registry_request_rate("UpdateRegistryRecord", 5.0)
            .code("L-98282C16")
            .fixed(),
        // The registry-record UNQUARANTINE, published under the code the recorded listing
        // states the operation, the unit, the window, the call count, the rate and the
        // adjustability of — one of the few rate rows this registry publishes as ADJUSTABLE,
        // at the rate the workload rows of this catalog carry.
        agent_registry_request_rate("UnquarantineRegisteredWorkload", 1.0).code("L-BDB6B2DC"),
        // The registry-record QUARANTINE, published under the code that listing states the
        // operation, the rate and the adjustability of.
        agent_registry_request_rate("QuarantineRegisteredWorkload", 1.0).code("L-C39ACAB3"),
        // The two rows below are published at the class's rate and, like the registry's
        // record and tag operations above, as NOT adjustable.
        agent_registry_request_rate("UpdateRegistryRecordStatus", AGENT_REGISTRY_REQUEST_RATE)
            .code("L-ECDA7BFC")
            .fixed(),
        agent_registry_request_rate("UntagResource", AGENT_REGISTRY_REQUEST_RATE)
            .code("L-F9E1296A")
            .fixed(),
        // The REGISTRY update, published under the code the recorded listing states the
        // operation and the adjustability of. That listing states no figure of its own for
        // the row, so it carries the rate this registry publishes for the other operations
        // of the REGISTRY itself (`L-160B222D`, `GetRegistry`, `L-54A26A66`,
        // `ListRegistries`, `L-46414A87`, `DeleteRegistry`, and `L-81AC7820`,
        // `CreateRegistry`, all published at this figure) rather than the figure of its
        // RECORD operations, and is replaced the moment this code's own figure can be
        // sourced.
        agent_registry_request_rate("UpdateRegistry", 5.0)
            .code("L-FA4ADD41")
            .fixed(),
    ]
}
