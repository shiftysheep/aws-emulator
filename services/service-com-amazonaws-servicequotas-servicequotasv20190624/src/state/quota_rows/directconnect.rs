// SPDX-License-Identifier: CC0-1.0

//! AWS Direct Connect's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name AWS Direct Connect publishes its resource counts under,
/// which is the `Service` dimension of every metered `directconnect` quota.
const DIRECT_CONNECT_USAGE_SERVICE: &str = "Direct Connect";

/// The `UsageMetric` of one metered AWS Direct Connect plane: the `AWS/Usage` resource
/// count of the series the plane's count is published under.
///
/// `resource` is the dimension VALUE CloudWatch publishes that count under — the series
/// name, not the resource type — so one constructor keeps the whole block identical
/// across this service's metered rows.
fn directconnect_resource_count(resource: &str) -> MetricInfo {
    usage_metric(
        DIRECT_CONNECT_USAGE_SERVICE,
        &[
            ("Class", "None"),
            ("Resource", resource),
            ("Type", "Resource"),
        ],
    )
}

/// AWS Direct Connect's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `directconnect` service code (the
/// "AWS Direct Connect quotas" page of its User Guide), and the recorded default-quota
/// listing of that code for which `QuotaCode` names which quota, for the value and
/// adjustability each publishes, for the whole `AWS/Usage` `ResourceCount` block a
/// metered plane carries (its `Service` and `Resource` dimensions and the window those
/// counts are published over), for the resource type and scope of a per-resource plane,
/// and for the `Description` the service publishes under a code the listing states one
/// for. The remaining codes that listing reports name quotas whose published value no
/// source available here states, and a code identifies ONE quota, so those rows are left
/// to the default-quota-set gap rather than published under a guessed binding (see
/// [`crate::state::descriptive_quota_code`]).
///
/// Three more of its bindings are published below: the TRANSIT GATEWAYS of one Direct
/// Connect gateway (`L-9BCB4CD9`, at the limit, the resource scope, the resource type and
/// the resource count it states for the code), the LAGs of a Region (`L-42DEC0EF`, at the
/// limit and with the sentence it states, which words the plane as the groups of one AWS
/// REGION) and the sentence it states under `L-53A26B6D`, which names the interface
/// classes that plane covers. It also binds `L-62B7491E` to the Direct Connect GATEWAY plane
/// of the account at the limit it states for it, so that row is published here too.
pub(in crate::state) fn directconnect_quotas() -> Vec<QuotaRow> {
    vec![
        // The virtual-interface plane of one DEDICATED connection, published the way the
        // resource planes below are: counted per resource, with the resource type that
        // plane applies to named and metered with the service's `AWS/Usage` resource count
        // over the window those counts are published over. The recorded listing states the
        // whole metric block, the resource type and the sentence the service publishes for
        // the quota.
        quota(
            "Public or private virtual interfaces per dedicated connection",
            50.0,
        )
        .code("L-0B7EBFD7")
        .fixed()
        .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::Connections")
        .counted_per_resource()
        .metric(directconnect_resource_count(
            "PublicOrPrivateVIFsPerDedicatedConnection",
        ))
        .describe(
            "The maximum number of private, or public interfaces per AWS Direct Connect \
             dedicated connection.",
        ),
        quota(
            "Private or public or transit virtual interfaces per hosted connection",
            1.0,
        )
        // A plane AWS publishes as a hard limit of the hosted connection.
        .code("L-3745876E")
        .fixed()
        .describe(
            "The maximum number of private, public, or transit virtual interfaces per AWS Direct \
             Connect hosted connection.",
        ),
        // The ROUTE plane of one BGP session on a private or a transit virtual interface,
        // published under the code, at the limit, with the whole quota context and with the
        // SENTENCE the recorded listing states for it: the plane is counted on the virtual
        // interfaces themselves, so every record of it reports the `RESOURCE` scope and
        // names that resource type. That listing states no window or usage metric for the
        // row, so it carries neither. Its adjustability is the one this catalog's resource
        // planes are published with.
        quota(
            "Routes per BGP session on private or transit virtual interfaces",
            100.0,
        )
        .code("L-3024BDA6")
        .fixed()
        .adjustable_at(
            LEVEL_ALL,
            "AWS::DirectConnect::PrivateAndTransitVirtualInterfaces",
        )
        .counted_per_resource()
        .describe(
            "The maximum Routes per Border Gateway Protocol (BGP) on a private virtual interface \
             or a transit virtual interface.",
        ),
        // The TRANSIT virtual-interface plane of one DEDICATED connection, beside the
        // public-or-private plane of the same connection above: published under the code, at
        // the limit, with the resource type and under the `AWS/Usage` resource count the
        // recorded listing states for it, which is what sets the five-minute window those
        // counts are published over. The series that count is published under is the one its
        // sibling plane of the same resource carries, spelled for the interfaces this row
        // counts; the sentence AWS publishes for the quota is not among the data available
        // here, so it is worded in the per-connection voice that sibling row is published in
        // rather than cited.
        quota("Transit virtual interfaces per dedicated connection", 4.0)
            .code("L-7B428EA3")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::Connections")
            .counted_per_resource()
            .metric(directconnect_resource_count(
                "TransitVIFsPerDedicatedConnection",
            ))
            .describe(&format!(
                "{}.",
                maximum_number_phrase(
                    "transit virtual interfaces per AWS Direct Connect dedicated connection"
                )
            )),
        // The member plane of a LAG: AWS applies this quota to an individual link
        // aggregation group as well as account-wide, so the row names the resource type
        // its per-resource plane applies to, and publishes the quota as one counted per
        // LAG — the `RESOURCE` scope every record of it reports, including the one that
        // names no resource. It meters the plane with the service's `AWS/Usage` resource
        // count, which is what sets the window the count is published over. Every
        // dimension of that metric is the recorded listing's own, `Resource` included:
        // the recorded row for this code carries the whole `UsageMetric` block, so the
        // series the count is published under is cited rather than named here.
        quota("Members per LAG", 4.0)
            .code("L-5A971579")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::Lags")
            .counted_per_resource()
            .metric(directconnect_resource_count("MembersPerLag"))
            .describe(
                "The maximum number of dedicated connections or interconnects per link \
                 aggregation group (LAG).",
            ),
        // The DIRECT CONNECT GATEWAY plane of one transit gateway: published under this
        // code at the limit, adjustability, resource scope, resource type, `AWS/Usage`
        // resource count and sentence the recorded listing states for it, which is what
        // sets the five-minute window those counts are published over. That sentence states
        // the plane as the gateways ASSOCIATED TO a transit gateway rather than as a
        // per-gateway count.
        quota("Direct Connect gateways per transit gateway", 20.0)
            .code("L-65FD60CB")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::EC2::TransitGateways")
            .counted_per_resource()
            .metric(directconnect_resource_count(
                "DirectConnectGatewaysPerTransitGateway",
            ))
            .describe(&format!(
                "{}.",
                maximum_number_phrase("Direct Connect gateways associated to a transit gateway")
            )),
        // The DEDICATED CONNECTION plane of one Direct Connect location, at the limit, with
        // the adjustability, under the `AWS/Usage` resource count and with the sentence the
        // recorded listing states under this code — the metric being what sets the
        // five-minute window those counts are published over. It is a count of the
        // account's own resources rather than a hard limit of one resource, so it carries
        // neither a resource scope nor a resource type, and its sentence counts the ACTIVE
        // connections of the location.
        quota("Dedicated connections per location", 10.0)
            .code("L-A2659207")
            .fixed()
            .metric(directconnect_resource_count("DedicatedConnectionsPerLocation"))
            .describe(&format!(
                "{}.",
                maximum_number_phrase(
                    "active AWS Direct Connect dedicated connections per location"
                )
            )),
        // The ROUTE plane of one BGP session on a PUBLIC virtual interface, beside the
        // private-and-transit plane above (`L-3024BDA6`): published under the code, at the
        // limit, with the adjustability, with the whole quota context and with the sentence
        // the recorded listing states for it. The plane is counted on the virtual interfaces
        // themselves, so every record of it reports the `RESOURCE` scope and names that
        // resource type; that listing states no window or usage metric for the row, so it
        // carries neither.
        quota("Routes per BGP session on public virtual interfaces", 1000.0)
            .code("L-7F59CBF8")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::PublicVirtualInterfaces")
            .counted_per_resource()
            .describe(
                "The maximum routes per Border Gateway Protocol (BGP) on a public virtual \
                 interface",
            ),
        // The LAGs of a Region, under the code the recorded listing binds that plane to, at
        // the limit and with the adjustability it states for it. It is a count of the
        // account's own resources rather than a hard limit of one resource, so it carries
        // neither a resource scope nor a resource type; it is metered with the service's
        // `AWS/Usage` resource count, which is what sets the five-minute window those counts
        // are published over, and the series that count is published under is this service's
        // per-Region form of the plane's own name. Its SENTENCE is the one that listing
        // states under the code, which words the plane as the groups of one AWS REGION —
        // this service names the Region that way in its own published text, so the sentence
        // is cited rather than worded here.
        quota("LAGs per Region", 10.0)
            .code("L-42DEC0EF")
            .fixed()
            .metric(directconnect_resource_count("LagsPerRegion"))
            .describe(&format!(
                "{}.",
                maximum_number_phrase("link aggregation groups (LAGs) per AWS Region")
            )),
        // The DIRECT CONNECT GATEWAY plane of the ACCOUNT, under the code the recorded
        // listing binds that plane to, at the limit and with the adjustability it states for
        // it — a hard limit, as this service publishes its counted planes: a count of the
        // account's own gateways rather than a hard limit of one resource, so it carries
        // neither a resource scope nor a resource type, and it is metered with the service's
        // `AWS/Usage` resource count, which is what sets the five-minute window those counts
        // are published over. The series that count is published under is the per-account
        // form of the name this service's other metered gateway planes carry (`L-65FD60CB`,
        // `L-9BCB4CD9`), and that listing states no sentence for the code, so the row carries
        // the counted voice this service's sourced per-account rows are published in around
        // this plane's own phrase; both are a form of this catalog rather than published
        // facts, replaced the moment the row's own can be sourced.
        quota("Direct Connect gateways per account", 200.0)
            .code("L-62B7491E")
            .fixed()
            .metric(directconnect_resource_count(
                "DirectConnectGatewaysPerAccount",
            ))
            .describe(&format!(
                "{}.",
                maximum_number_phrase("Direct Connect gateways per account")
            )),
        // The TOTAL virtual-interface plane of one DEDICATED connection — every interface
        // type together, beside the public-or-private (`L-0B7EBFD7`) and transit
        // (`L-7B428EA3`) planes of the same resource: published under the code and with the
        // quota context the recorded listing states for it, which names the connection
        // resource type and the `RESOURCE` scope every record of the plane reports. That
        // listing states neither the limit nor the sentence of this code, so the row carries
        // the limit this service publishes for the TOTAL of the two interface planes of one
        // dedicated connection — their sum — a choice of this catalog rather than a published
        // fact, replaced the moment this code's own figure can be sourced. Its SENTENCE is
        // the one the evidence behind this catalog states under the code, letter for letter:
        // the interface classes the plane covers, named as that evidence names them.
        quota("Total number of virtual interfaces per dedicated connection", 54.0)
            .code("L-53A26B6D")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::Connections")
            .counted_per_resource()
            .describe(&format!(
                "{}.",
                maximum_number_phrase(
                    "private, or public and transit virtual interfaces per AWS Direct Connect \
                     dedicated connection"
                )
            )),
        // The prefix plane of one transit gateway, which AWS publishes as a hard limit of
        // that gateway: a quota counted per resource, whose records name the EC2 transit
        // gateway type the plane applies to. The recorded listing states no window or
        // usage metric for it, so the row carries neither; it does state the sentence the
        // service publishes for the quota, which names the direction the prefixes are
        // advertised in.
        quota("Prefixes per transit gateway", 200.0)
            .code("L-A1004C93")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::EC2::TransitGateways")
            .counted_per_resource()
            .describe(
                "The maximum number of prefixes per AWS Transit Gateway from AWS to on-premises \
                 on a transit virtual interface.",
            ),
        // The VIRTUAL-INTERFACE planes of one LAG and of one Direct Connect gateway, under
        // the codes the recorded listing binds them to and with the value, adjustability,
        // resource type and sentence it reports for each: both are planes AWS publishes as
        // hard limits OF the resource, so each row names that resource type and publishes
        // the `RESOURCE` scope every record of it reports. The gateway plane is metered with
        // the service's `AWS/Usage` resource count, which is what sets the five-minute
        // window those counts are published over; the series that count is published under
        // is the one this service's other metered gateway plane carries for the resources
        // it counts (`L-FDE06981` below), spelled for the resources this one counts.
        quota("Virtual interfaces per LAG", 54.0)
            .code("L-59AD3548")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::Lags")
            .counted_per_resource()
            .describe(
                "The maximum number of virtual interfaces for each Link Aggregation Group (LAG)",
            ),
        quota("Virtual interfaces per Direct Connect gateway", 30.0)
            .code("L-71C3BCCF")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::Gateways")
            .counted_per_resource()
            .metric(directconnect_resource_count(
                "VirtualInterfacesPerDirectConnectGateway",
            ))
            .describe(
                "The maximum number of virtual interfaces per AWS Direct Connect gateway.",
            ),
        // The virtual-private-gateway plane of one Direct Connect gateway, published the
        // same way as the LAG member plane above: a quota counted per resource, whose
        // record names the resource type that plane applies to and which is metered with
        // the service's `AWS/Usage` resource count over the window those counts are
        // published over. AWS publishes it as a hard limit of the gateway.
        quota("Virtual private gateways per Direct Connect gateway", 20.0)
            .code("L-FDE06981")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::Gateways")
            .counted_per_resource()
            .metric(directconnect_resource_count(
                "VirtualPrivateGatewaysPerDirectConnectGateway",
            ))
            .describe(
                "The maximum number of virtual private gateways per AWS Direct Connect gateway.",
            ),
        // The TRANSIT GATEWAYS of one Direct Connect gateway, under the code the recorded
        // listing binds that plane to, at the limit, with the resource scope, the resource
        // type and the `AWS/Usage` resource count it states for it — the metric being what
        // sets the five-minute window those counts are published over. AWS publishes it as a
        // hard limit OF the gateway, which is the `RESOURCE` scope every record of it reports.
        // The series that count is published under is the one this service's other metered
        // gateway planes carry (`L-71C3BCCF`, `L-FDE06981`), spelled for the resources this
        // row counts; that listing states no sentence for the row, so it carries the
        // per-gateway counted voice those rows are published in around this plane's own
        // phrase — a wording of this catalog rather than a published fact, replaced the
        // moment its own text can be sourced.
        quota("Transit gateways per AWS Direct Connect gateway", 6.0)
            .code("L-9BCB4CD9")
            .fixed()
            .adjustable_at(LEVEL_ALL, "AWS::DirectConnect::Gateways")
            .counted_per_resource()
            .metric(directconnect_resource_count(
                "TransitGatewaysPerDirectConnectGateway",
            ))
            .describe(&format!(
                "{}.",
                maximum_number_phrase("transit gateways per AWS Direct Connect gateway")
            )),
    ]
}
