// SPDX-License-Identifier: CC0-1.0

//! The account's API INVENTORY: the APIs discovery finds, which `GetApiInventoryItem`
//! reports one of.
//!
//! An `ApiInventoryItemDetail` is "the full details of an API found by discovery"
//! (`smithy_query(query="doc", shape="ApiInventoryItemDetail")`) and a `DiscoverySource` is
//! "the front-door service type whose resources discovery crawls to find APIs"
//! (`smithy_query(query="shape", shape="DiscoverySource")`), so NOTHING in this API creates
//! an inventory item: an item exists because a front-door resource of the account serves
//! that API. Every item is therefore read from the service that OWNS the resource serving
//! it — API Gateway's REST API stages, Elastic Load Balancing's listeners, CloudFront's
//! distributions — and this module holds the one reading of each: which resource of that
//! plane serves an API, at which host, port, path and method, and what the discovered item
//! reports about it.
//!
//! What is in the inventory at an instant follows from state alone, so nothing is cached
//! here: an API a front-door plane no longer serves is one discovery no longer finds, and a
//! read of the inventory writes nothing anywhere. A read is also BOUNDED: the walk of those
//! planes stops at the API it was asked for and visits at most [`MAX_CRAWLED_ENDPOINTS`]
//! endpoints, so what one request costs does not grow with what the planes hold.
//!
//! LOCK ORDER: each front-door plane's store is locked on its own and released before the
//! next one is taken, and none of those services holds a record of this one. This service's
//! own store must NOT be held while the inventory is read, which is why every caller takes
//! what it needs from the discovery configuration and drops the guard first.

use std::collections::BTreeSet;

use crate::ops::types::ApiInventoryItemDetail;

/// The `ResourceNotFoundException` message for an API inventory item the account's inventory
/// does not hold.
///
/// An item is addressed by the five members that identify it rather than by an id, so the
/// sentence names the API the request asked about: the resource that would serve it
/// (`resourceArn`, "the ARN of the resource that serves the API") and the request that API
/// would answer (`method` and `path`), each taken from the request itself. The shape's own
/// documentation ("The requested resource does not exist, or you do not have access to it.")
/// describes the error CLASS and is not the wire message.
pub fn api_inventory_item_not_found_message(resource_arn: &str, method: &str, path: &str) -> String {
    format!(
        "API inventory item not found for resource {resource_arn} with method {method} and \
         path {path}."
    )
}

/// `API_GATEWAY` — the front-door service whose REST API stages discovery crawls.
pub const DISCOVERY_SOURCE_API_GATEWAY: &str = "API_GATEWAY";

/// `ELB` — the front-door service whose load balancer listeners discovery crawls.
pub const DISCOVERY_SOURCE_ELB: &str = "ELB";

/// `CLOUDFRONT` — the front-door service whose distributions discovery crawls.
pub const DISCOVERY_SOURCE_CLOUDFRONT: &str = "CLOUDFRONT";

/// The port a front door reached over HTTPS listens on, and the port of a published
/// authority that spells none.
///
/// `pub(super)` so the Managed API's own reading of an API signature
/// ([`super::managed_apis`]) builds its invoke URL against the SAME port this service
/// already reads a front door's authority against, rather than a second copy of the
/// convention.
pub(super) const HTTPS_PORT: i32 = 443;

/// `ANY` — the `HttpMethod` value for a front door that serves EVERY method under the path
/// it answers (`smithy_query(query="shape", shape="HttpMethod")`): a load balancer listener
/// and a distribution route a request by host and path, never by verb, so the API they
/// serve is one API for every method rather than one per method.
const METHOD_ANY: &str = "ANY";

/// The request path of a front door that answers at the root of its own host.
const ROOT_PATH: &str = "/";

/// `SHADOW` — "no account has created a ManagedApi for this item"
/// (`smithy_query(query="shape", shape="Classification")`), which is every discovered API
/// until `CreateManagedApi` promotes one.
const CLASSIFICATION_SHADOW: &str = "SHADOW";

/// `PUBLIC` / `PRIVATE` — "whether a discovered API is reachable publicly or only from
/// within a private network" (`smithy_query(query="shape", shape="Visibility")`), which is
/// read from the front-door resource's own reach.
const VISIBILITY_PUBLIC: &str = "PUBLIC";
const VISIBILITY_PRIVATE: &str = "PRIVATE";

/// `ENABLED` / `DISABLED` — "whether a WAF web ACL is attached to the API's front-door
/// service" (`smithy_query(query="shape", shape="WafStatus")`).
const WAF_STATUS_ENABLED: &str = "ENABLED";
const WAF_STATUS_DISABLED: &str = "DISABLED";

/// The `Scheme` of a load balancer whose nodes are reachable only from inside the VPC, as
/// Elastic Load Balancing spells it; the other value, `internet-facing`, is reachable from
/// the internet.
const INTERNAL_SCHEME: &str = "internal";

/// The listener protocols that serve an API: an API is requested over HTTP, so a listener
/// speaking anything else (TCP, UDP, TLS passthrough, GENEVE) serves no API of its own.
const HTTP_LISTENER_PROTOCOLS: &[&str] = &["HTTP", "HTTPS"];

/// The most front-door endpoints ONE crawl walks before it stops.
///
/// How many endpoints the front-door planes serve is the PRODUCT of the records they hold —
/// APIs times stages times resources times methods, load balancers times listeners,
/// distributions — and each of those factors is grown by earlier calls to those services, so
/// the bound is on the product rather than on any one factor: one read walks at most this
/// many endpoints whatever those planes hold. A CHOSEN value, far above the inventory a
/// developer's emulator holds and small enough that one read is bounded work; an account
/// serving more endpoints than this has APIs the crawl does not reach.
pub const MAX_CRAWLED_ENDPOINTS: usize = 10_000;

/// The five members that identify ONE API inventory item.
///
/// `GetApiInventoryItem` takes `host`, `port`, `method`, `path` and `resourceArn`, all
/// required, so those five together ARE an item's identity: the resource that serves the API
/// and the request that API answers.
#[derive(Debug, Clone, Copy)]
pub struct ApiInventoryItemId<'request> {
    pub method: &'request str,
    pub host: &'request str,
    pub port: i32,
    pub path: &'request str,
    pub resource_arn: &'request str,
}

/// The API of the account's inventory `wanted` identifies in `region`, or `None` when no
/// front-door resource of the account serves it.
///
/// `crawled_sources` are the `DiscoverySource` values discovery is crawling for the account
/// (see [`super::DiscoveryConfiguration::crawled_sources`]) and `excluded_resources` the
/// `ResourceArn`s the configuration leaves "out of discovery", so an account that crawls
/// nothing has an empty inventory and a resource the configuration excludes contributes no
/// item however many APIs it serves.
///
/// The crawl is BOUNDED and it stops at the API it was asked for: it visits at most
/// [`MAX_CRAWLED_ENDPOINTS`] endpoints, materialises only the one item it keeps, and walks no
/// further once that item is found, so what one request costs does not grow with what the
/// front-door planes hold.
pub fn api_inventory_item<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    crawled_sources: &BTreeSet<String>,
    excluded_resources: &BTreeSet<String>,
    wanted: ApiInventoryItemId<'_>,
) -> Option<ApiInventoryItemDetail> {
    let mut crawl = Crawl {
        wanted,
        excluded: excluded_resources,
        budget: MAX_CRAWLED_ENDPOINTS,
        found: None,
    };
    for source in crawled_sources {
        if crawl.is_done() {
            break;
        }
        match source.as_str() {
            DISCOVERY_SOURCE_API_GATEWAY => api_gateway_apis(engine, region, &mut crawl),
            DISCOVERY_SOURCE_ELB => load_balancer_apis(engine, region, &mut crawl),
            DISCOVERY_SOURCE_CLOUDFRONT => distribution_apis(engine, region, &mut crawl),
            // A source this emulator crawls no plane for finds nothing; the model warns that
            // "new source services may be added over time".
            _ => {}
        }
    }
    let mut item = crawl.found?;
    // The web ACL is asked for once the plane that owns the resource has been released, so
    // no two stores are ever held at the same time.
    if item.waf_status.is_none() {
        item.waf_status = attached_web_acl_status(engine, &item.resource_arn);
    }
    Some(item)
}

/// One endpoint a crawl VISITS, as the plane that serves it names it, before the item for it
/// is built: the five members that identify the API.
struct Endpoint<'plane> {
    method: &'plane str,
    host: &'plane str,
    port: i32,
    path: &'plane str,
    resource_arn: &'plane str,
}

/// One walk of the front-door planes, looking for one API.
struct Crawl<'request> {
    /// The API this crawl is looking for.
    wanted: ApiInventoryItemId<'request>,
    /// The resources the configuration leaves out of discovery.
    excluded: &'request std::collections::BTreeSet<String>,
    /// How many more endpoints this walk may visit ([`MAX_CRAWLED_ENDPOINTS`]).
    budget: usize,
    /// The item for the API, once an endpoint of it has been visited.
    found: Option<ApiInventoryItemDetail>,
}

impl Crawl<'_> {
    /// Whether the walk has stopped: the API was found, or its budget is spent. Every loop of
    /// every plane's crawl reads this, so a spent budget ends the walk rather than only the
    /// visits it would have made.
    fn is_done(&self) -> bool {
        self.found.is_some() || self.budget == 0
    }

    /// Whether `resource_arn` is one the configuration leaves out of discovery, which is
    /// asked once per RESOURCE rather than per endpoint: an excluded resource's endpoints are
    /// not walked at all.
    fn excludes(&self, resource_arn: &str) -> bool {
        self.excluded.contains(resource_arn)
    }

    /// Visit one endpoint, building its item only when it is the API the crawl is looking for.
    /// Costs one unit of the walk's budget.
    fn visit(&mut self, endpoint: Endpoint<'_>, item: impl FnOnce() -> ApiInventoryItemDetail) {
        if self.is_done() {
            return;
        }
        self.budget -= 1;
        if self.wanted.method == endpoint.method
            && self.wanted.host == endpoint.host
            && self.wanted.port == endpoint.port
            && self.wanted.path == endpoint.path
            && self.wanted.resource_arn == endpoint.resource_arn
        {
            self.found = Some(item());
        }
    }
}

/// The members every API discovered from `source` in `region` carries, whichever front-door
/// resource serves it.
///
/// `accountId` is "the AWS account ID that owns the API", which is the one account this
/// emulator presents, and `region` is "the AWS Region the API was discovered in" — the
/// Region the crawl ran in. `classification` is [`CLASSIFICATION_SHADOW`] because nothing
/// has promoted a discovered API into a Managed API, and `managedBy` is documented "absent
/// when the item is SHADOW"; `workloads` are "AI protocols seen in this API's traffic",
/// reported by the front door, and `managedApiId` names the Managed API a promotion minted,
/// so a discovered API carries neither.
fn discovered_in(region: &str, source: &str) -> ApiInventoryItemDetail {
    ApiInventoryItemDetail {
        account_id: ::engine::emulator_account_id().to_string(),
        region: region.to_string(),
        discovery_source: source.to_string(),
        classification: Some(CLASSIFICATION_SHADOW.to_string()),
        ..ApiInventoryItemDetail::default()
    }
}

/// Whether a WAF web ACL is attached to the front door `resource_arn` names, as WAFv2 — the
/// service that owns the association — holds it.
///
/// `AssociateWebACL` binds a web ACL to the ARN of the resource it protects, so the
/// association is READ from there rather than copied anywhere: a discovered API cannot then
/// report a web ACL WAF no longer holds. `None` when there is no WAFv2 in this process to
/// ask, where whether a web ACL is attached is simply not known — and the member is
/// documented as optional, so nothing is claimed instead.
fn attached_web_acl_status<Eng: Send + Sync + 'static>(
    engine: &Eng,
    resource_arn: &str,
) -> Option<String> {
    let state = ::service_com_amazonaws_wafv2_awswaf_20190729::state::service_state(engine)?;
    let attached = state.lock().web_acl_association(resource_arn).is_some();
    Some(
        if attached {
            WAF_STATUS_ENABLED
        } else {
            WAF_STATUS_DISABLED
        }
        .to_string(),
    )
}

/// Visit the endpoints the account's REST API stages serve in `region`, read from the API
/// Gateway plane's own store.
///
/// A stage is what a client invokes — "clients can invoke your API with the default
/// `https://{api_id}.execute-api.{region}.amazonaws.com` endpoint" — so the front-door host
/// is the API's own `execute-api` endpoint host, taken from the API Gateway plane's own
/// reading of that host
/// (`service::invoke::execute_api_host`), and the request path is the stage's own path
/// space: `/{stageName}` followed by the resource's path. One item per METHOD of each
/// resource, because API Gateway routes an invoke by verb as well as by path, and the
/// resource that serves the API is the STAGE (`ApiInventoryItem$resourceArn`: "the ARN of
/// the resource that serves the API, such as an API Gateway stage or a load balancer").
///
/// An API whose default endpoint is turned off (`RestApi$disableExecuteApiEndpoint`) is
/// reached at no `execute-api` host at all, so that front door serves none of its APIs. A
/// PRIVATE API keeps its own endpoint host, reached from inside the VPC its interface
/// endpoints live in, which is what `visibility` reports.
fn api_gateway_apis<Eng: Send + Sync + 'static>(engine: &Eng, region: &str, crawl: &mut Crawl<'_>) {
    use ::service_com_amazonaws_apigateway_backplanecontrolservice::state as apigateway;

    let Some(state) = apigateway::service_state(engine) else {
        return;
    };
    let store = state.lock();
    for (api_id, api) in &store.rest_apis {
        if crawl.is_done() {
            return;
        }
        if !api.arn_region().eq_ignore_ascii_case(region) || api.disable_execute_api_endpoint {
            continue;
        }
        let host = ::service_com_amazonaws_apigateway_backplanecontrolservice::service::invoke::execute_api_host(
            api_id, region,
        );
        let visibility = if apigateway::is_private_api(api) {
            VISIBILITY_PRIVATE
        } else {
            VISIBILITY_PUBLIC
        };
        for stage_name in api.stages.keys() {
            if crawl.is_done() {
                return;
            }
            let resource_arn = apigateway::stage_arn(region, api_id, stage_name);
            if crawl.excludes(&resource_arn) {
                continue;
            }
            for resource in api.resources.values() {
                let path = if resource.path == ROOT_PATH {
                    format!("/{stage_name}")
                } else {
                    format!("/{stage_name}{}", resource.path)
                };
                for method in resource.methods.keys() {
                    crawl.visit(
                        Endpoint {
                            method,
                            host: &host,
                            // The `execute-api` endpoint serves HTTPS and nothing else.
                            port: HTTPS_PORT,
                            path: &path,
                            resource_arn: &resource_arn,
                        },
                        || ApiInventoryItemDetail {
                            method: method.clone(),
                            host: host.clone(),
                            port: HTTPS_PORT,
                            path: path.clone(),
                            resource_arn: resource_arn.clone(),
                            visibility: Some(visibility.to_string()),
                            ..discovered_in(region, DISCOVERY_SOURCE_API_GATEWAY)
                        },
                    );
                }
            }
        }
    }
}

/// Visit the endpoints the account's load balancers serve in `region`, read from the Elastic
/// Load Balancing plane's own store.
///
/// A load balancer answers requests on its LISTENERS, so one item per listener that speaks
/// HTTP or HTTPS: the host is the name the load balancer publishes to be reached by, the
/// port is the listener's own port, and the listener routes every method under its whole
/// path space, which is [`METHOD_ANY`] at [`ROOT_PATH`]. The resource that serves the API is
/// the load balancer, and its `Scheme` is what `visibility` reports: an `internal` load
/// balancer is reachable only from inside its VPC.
fn load_balancer_apis<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    crawl: &mut Crawl<'_>,
) {
    let Some(state) =
        ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::service_state(
            engine,
        )
    else {
        return;
    };
    let store = state.lock();
    for listener in store.listeners.values() {
        if crawl.is_done() {
            return;
        }
        let Some(load_balancer) = store
            .load_balancers
            .get(&listener.load_balancer_arn)
            .filter(|record| record.region.eq_ignore_ascii_case(region))
        else {
            continue;
        };
        let serves_http = listener
            .protocol
            .as_ref()
            .is_some_and(|protocol| HTTP_LISTENER_PROTOCOLS.contains(&protocol.as_str()));
        let Some(port) = listener.port.filter(|_| serves_http) else {
            continue;
        };
        if crawl.excludes(&load_balancer.arn) {
            continue;
        }
        // A family that carries no scheme at all says nothing about where it is reachable
        // from, and the member is optional, so nothing is claimed for it.
        let visibility = load_balancer.scheme.as_ref().map(|scheme| {
            if scheme == INTERNAL_SCHEME {
                VISIBILITY_PRIVATE.to_string()
            } else {
                VISIBILITY_PUBLIC.to_string()
            }
        });
        crawl.visit(
            Endpoint {
                method: METHOD_ANY,
                host: &load_balancer.published_host,
                port,
                path: ROOT_PATH,
                resource_arn: &load_balancer.arn,
            },
            || ApiInventoryItemDetail {
                method: METHOD_ANY.to_string(),
                host: load_balancer.published_host.clone(),
                port,
                path: ROOT_PATH.to_string(),
                resource_arn: load_balancer.arn.clone(),
                visibility,
                ..discovered_in(region, DISCOVERY_SOURCE_ELB)
            },
        );
    }
}

/// Visit the endpoints the account's CloudFront distributions serve, read from the CloudFront
/// plane's own store.
///
/// A distribution answers viewer requests at the domain name it publishes, for every method
/// and path its behaviours route, which is [`METHOD_ANY`] at [`ROOT_PATH`]; the resource
/// that serves the API is the distribution. CloudFront is a global service, so a
/// distribution is discovered in whichever Region the crawl ran in. A distribution that is
/// not `Enabled` serves no viewer request at all, so it serves no API either, and the web
/// ACL in front of one is the `WebACLId` its own configuration names rather than an
/// association WAF holds.
fn distribution_apis<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    crawl: &mut Crawl<'_>,
) {
    let Some(state) =
        ::service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::service_state(engine)
    else {
        return;
    };
    let store = state.lock();
    for distribution in store.distributions.values() {
        if crawl.is_done() {
            return;
        }
        if !distribution.config.enabled || crawl.excludes(&distribution.arn) {
            continue;
        }
        let (host, port) = authority_parts(&distribution.domain_name);
        let attached = distribution
            .config
            .web_acl_id
            .as_ref()
            .is_some_and(|web_acl| !web_acl.is_empty());
        crawl.visit(
            Endpoint {
                method: METHOD_ANY,
                host: &host,
                port,
                path: ROOT_PATH,
                resource_arn: &distribution.arn,
            },
            || ApiInventoryItemDetail {
                method: METHOD_ANY.to_string(),
                host: host.clone(),
                port,
                path: ROOT_PATH.to_string(),
                resource_arn: distribution.arn.clone(),
                // A distribution's edge answers viewers on the public internet.
                visibility: Some(VISIBILITY_PUBLIC.to_string()),
                waf_status: Some(
                    if attached {
                        WAF_STATUS_ENABLED
                    } else {
                        WAF_STATUS_DISABLED
                    }
                    .to_string(),
                ),
                ..discovered_in(region, DISCOVERY_SOURCE_CLOUDFRONT)
            },
        );
    }
}

/// The `(host, port)` a published authority names: the port it spells, or [`HTTPS_PORT`]
/// when it spells none.
///
/// A front door publishes ONE value for a client to reach it by, which is a bare
/// `host[:port]`, while an inventory item reports the host and the port apart — `Host` is
/// "a discovered API's front-door hostname ... or an IP-literal host", whose modelled
/// pattern admits no port at all.
fn authority_parts(authority: &str) -> (String, i32) {
    match authority.rsplit_once(':') {
        Some((host, port)) => match port.parse::<i32>() {
            Ok(port) => (host.to_string(), port),
            Err(_) => (authority.to_string(), HTTPS_PORT),
        },
        None => (authority.to_string(), HTTPS_PORT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: one walk of the front-door planes visits at most its budget of endpoints — so
    /// what a read costs does not grow with what those planes hold — and it stops as soon as
    /// the API it was asked for is found.
    #[test]
    fn a_crawl_visits_at_most_its_budget_of_endpoints() {
        let excluded = BTreeSet::new();
        let wanted = ApiInventoryItemId {
            method: "GET",
            host: "example.com",
            port: 443,
            path: "/none",
            resource_arn: "arn:aws:apigateway:us-west-2::/restapis/a/stages/s",
            };
        for (case, budget, offered) in [
            ("fewer endpoints than the budget", 4_usize, 2_usize),
            ("exactly the budget", 3, 3),
            ("more endpoints than the budget", 2, 50),
            ("no budget at all", 0, 7),
        ] {
            let mut crawl = Crawl {
                wanted,
                excluded: &excluded,
                budget,
                found: None,
            };
            for index in 0..offered {
                if crawl.is_done() {
                    break;
                }
                let path = format!("/{index}");
                crawl.visit(
                    Endpoint {
                        method: "GET",
                        host: "example.com",
                        port: 443,
                        path: &path,
                        resource_arn: wanted.resource_arn,
                    },
                    || unreachable!("no endpoint offered here is the one asked for"),
                );
            }
            let spent = budget - crawl.budget;
            assert_eq!(
                spent,
                offered.min(budget),
                "case {case:?}: a walk of budget {budget} offered {offered} endpoints must \
                 visit {} of them, visited {spent}",
                offered.min(budget)
            );
            assert!(
                crawl.found.is_none(),
                "case {case:?}: no endpoint offered was the API asked for, got {:?}",
                crawl.found
            );
        }
    }

    /// RULE: the walk keeps the one endpoint whose five members are the identity asked for,
    /// and stops there.
    #[test]
    fn a_crawl_keeps_the_endpoint_whose_identity_was_asked_for() {
        let excluded = BTreeSet::new();
        let arn = "arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/app/lb/0";
        let wanted = ApiInventoryItemId {
            method: "ANY",
            host: "lb.us-west-2.elb.amazonaws.com",
            port: 8080,
            path: "/",
            resource_arn: arn,
        };
        // Rows that differ from the identity in exactly one member, then the identity itself.
        let rows = [
            ("another method", "GET", wanted.host, 8080, "/", arn),
            ("another host", "ANY", "other.example.com", 8080, "/", arn),
            ("another port", "ANY", wanted.host, 80, "/", arn),
            ("another path", "ANY", wanted.host, 8080, "/orders", arn),
            (
                "another resource",
                "ANY",
                wanted.host,
                8080,
                "/",
                "arn:aws:cloudfront::000000000000:distribution/E1",
            ),
            ("the identity asked for", "ANY", wanted.host, 8080, "/", arn),
        ];
        let mut crawl = Crawl {
            wanted,
            excluded: &excluded,
            budget: MAX_CRAWLED_ENDPOINTS,
            found: None,
        };
        for (case, method, host, port, path, resource_arn) in rows {
            let before = crawl.found.is_some();
            crawl.visit(
                Endpoint {
                    method,
                    host,
                    port,
                    path,
                    resource_arn,
                },
                || ApiInventoryItemDetail {
                    method: method.to_string(),
                    host: host.to_string(),
                    port,
                    path: path.to_string(),
                    resource_arn: resource_arn.to_string(),
                    ..discovered_in("us-west-2", DISCOVERY_SOURCE_ELB)
                },
            );
            assert_eq!(
                crawl.found.is_some(),
                before || case == "the identity asked for",
                "case {case:?}: only the identity asked for is kept, got {:?}",
                crawl.found
            );
        }
        let found = crawl.found.expect("the identity asked for was visited");
        assert_eq!(
            (found.port, found.path.as_str(), found.resource_arn.as_str()),
            (8080, "/", arn),
            "the kept item must be the endpoint asked for, got {found:?}"
        );
    }

    /// RULE: a published authority is reported as the host and the port apart, and an
    /// authority that spells no port is reached on the HTTPS port.
    #[test]
    fn an_authority_is_split_into_a_host_and_a_port() {
        let rows = [
            ("a name with no port", "d111111abcdef8.cloudfront.net", ("d111111abcdef8.cloudfront.net", 443)),
            ("a name with a port", "d111111abcdef8.cloudfront.net:8443", ("d111111abcdef8.cloudfront.net", 8443)),
            ("an IPv4 literal with a port", "127.0.0.1:34567", ("127.0.0.1", 34567)),
            ("an IPv4 literal with no port", "127.0.0.1", ("127.0.0.1", 443)),
            ("a trailing colon with no digits", "localhost:", ("localhost:", 443)),
        ];
        for (case, authority, (host, port)) in rows {
            let actual = authority_parts(authority);
            assert_eq!(
                actual,
                (host.to_string(), port),
                "case {case:?}: expected {host:?}:{port}, got {actual:?}"
            );
        }
    }
}
