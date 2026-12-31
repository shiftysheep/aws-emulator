// SPDX-License-Identifier: CC0-1.0

//! The LOCAL HTTP INTERFACE the AWS Cloud Extensions runtime publishes INSIDE an execution
//! environment, and which service of this emulator answers at it.
//!
//! # Why an environment publishes it
//!
//! The Cloud Extensions runtime is delivered to a function as a LAYER — the one advertised
//! under `/aws/service/aws-cloudextensions/lambda-layer-<architecture>`
//! ([`crate::state::published_layers`]) — and the runtime it starts serves the extensions it
//! loads over an HTTP interface on a loopback port of the sandbox, one base path per
//! extension. That is how an extension's own API is reached: the AppConfig extension is
//! documented as "Serves AWS AppConfig configurations and feature flags from a local cache
//! through the AWS Cloud Extensions runtime. By default, send requests to
//! http://localhost:5333/appconfig" (`smithy_query(query="doc",shape="AppConfig")` of
//! `services/service-com-amazonaws-appconfigcloudextension-appconfig`), and that interface is
//! the ONLY address its `GetConfiguration` and `GetFlag` are served at — the service has no
//! regional endpoint.
//!
//! So the interface belongs to the ENVIRONMENT, exactly as the runtime API
//! ([`super::runtime_api`]), the environment's own metadata service
//! ([`super::instance_metadata`]) and the other extension surface a layer brings
//! ([`super::parameters_secrets_extension`]) do: it exists where the runtime RUNS, which is
//! an environment whose mounted layers include a version this endpoint publishes the runtime
//! as ([`crate::state::published_layers::names_the_cloud_extensions_runtime`]). An
//! environment that mounts none runs no such server, so the address is one nothing in the
//! sandbox answers, which is what a handler dialling it is told ([`super::guest_http`]).
//!
//! # What answers there
//!
//! The extension's API itself, served by the service of this emulator that emulates that
//! extension: the request is carried to it over the very seam every other request a handler
//! makes is carried over ([`super::guest_http`]), so what the handler reads back is that
//! service's own answer — its 200, or one of the errors its model declares — rather than
//! anything composed here. This module only says WHERE such a request goes: which base path
//! names which extension, and the signing name of the service that serves it.

use ::service_common::data_plane_addressing::{addressed_port, names_the_loopback_interface};

use super::guest_http::Answered;
use super::runtime_api::{FunctionFacts, Sandbox};

/// The PORT the runtime publishes its local interface on inside the execution environment,
/// which is the port the documented address names (the extension's own documentation, quoted
/// in this module's header).
pub const INTERFACE_PORT: i32 = 5333;

/// The SCHEME that interface is reached over: it serves plaintext HTTP on a loopback port of
/// the sandbox, so a URL naming any other scheme addresses something else.
const INTERFACE_SCHEME: &str = "http";

/// One extension the runtime serves: the base path it is served under, and the SIGNING NAME of
/// the service of this emulator that answers that extension's API.
///
/// The base path is the extension's own name — the name half of its `ExtensionId`, which is
/// the prefix the runtime assigns an extension's interfaces — and the signing name is the one
/// the serving service's requests are routed to it by.
struct ServedExtension {
    /// The first path segment of the interface, which names the extension.
    base_path: &'static str,
    /// The signing name the request is routed to inside this emulator.
    signing_name: &'static str,
}

/// Every extension whose interface this emulator serves inside a sandbox.
///
/// One row: the AppConfig extension, served by
/// `services/service-com-amazonaws-appconfigcloudextension-appconfig`, which claims the
/// `appconfig` signing name at exactly that base path (that crate's `service.rs`). An
/// extension this emulator has no service for is absent, so its base path addresses nothing
/// here rather than reaching a service that does not emulate it.
const SERVED_EXTENSIONS: &[ServedExtension] = &[ServedExtension {
    base_path: "appconfig",
    signing_name: "appconfig",
}];

/// WHERE a request addressed at this interface goes: the signing name of the service that
/// serves the extension it names, and the request target it is sent to.
#[derive(Debug, PartialEq, Eq)]
pub struct ReachedExtension {
    /// The signing name of the serving service.
    pub signing_name: &'static str,
    /// The path and query the request is sent to, as the URL names them — the base path
    /// included, because that is the path the serving service is reached at.
    pub target: String,
}

/// Read `url` as an address of the interface the runtime publishes in the environment
/// `sandbox` describes, or `None` for a URL that addresses something else.
///
/// Three things have to hold, and the first of them is the environment's: the interface is the
/// RUNTIME's, so it exists only where that runtime runs ([`runs_the_runtime`]) — a run given
/// no sandbox of this emulator, and one whose environment mounts that layer nowhere, addresses
/// nothing here. The address itself is then the sandbox's own loopback interface and the port
/// the runtime publishes ([`INTERFACE_PORT`]) over the scheme it serves
/// ([`INTERFACE_SCHEME`]), read with the `http` crate's URI type — the maintained parser this
/// workspace already reads a request line with — so a value that is no URL addresses nothing
/// and every spelling of the loopback interface names the one interface
/// (`::service_common::data_plane_addressing::names_the_loopback_interface`), which is what a
/// handler writing `localhost` rather than an address literal wrote. Last, the first path
/// segment has to name an extension this emulator serves ([`SERVED_EXTENSIONS`]).
#[must_use]
pub fn addressed(url: &str, sandbox: Option<&Sandbox>) -> Option<ReachedExtension> {
    if !sandbox.is_some_and(|sandbox| runs_the_runtime(sandbox.facts())) {
        return None;
    }
    let parsed = ::http::Uri::try_from(url).ok()?;
    if !parsed
        .scheme_str()
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(INTERFACE_SCHEME))
    {
        return None;
    }
    let authority = parsed.authority().map(::http::uri::Authority::as_str)?;
    if !names_the_loopback_interface(authority) {
        return None;
    }
    if addressed_port(Some(authority)) != Some(INTERFACE_PORT) {
        return None;
    }
    let path = parsed.path();
    let served = SERVED_EXTENSIONS
        .iter()
        .find(|extension| names_the_base_path(path, extension.base_path))?;
    Some(ReachedExtension {
        signing_name: served.signing_name,
        target: match parsed.query() {
            Some(query) => format!("{path}?{query}"),
            None => path.to_string(),
        },
    })
}

/// Whether `path` is addressed under the base path `base`: that segment itself, or anything
/// below it.
///
/// A client writes the base path either bare or with a trailing separator — the documented
/// address ends in neither consistently — and an extension's own API may lay further segments
/// out below it, so all three address the same extension.
fn names_the_base_path(path: &str, base: &str) -> bool {
    let trimmed = path.strip_prefix('/').unwrap_or(path);
    let (first, _rest) = trimmed.split_once('/').unwrap_or((trimmed, ""));
    first == base
}

/// The header names the interface publishes its answers under.
///
/// A client of this interface reads an answer's headers under the names the extension's own
/// documentation publishes them as — the media type of the document and the CLASS of a failure
/// — so that is how they are presented to the handler that dialled it. Only the capitalization
/// is restored: a header name is case-insensitive on the wire, and what the request travelled
/// over inside this process holds every name folded to lower case.
const PUBLISHED_HEADER_NAMES: &[&str] = &["Content-Type", "X-Amzn-Errortype"];

/// `answered` as this interface publishes it: its headers under the names above, and everything
/// else exactly as the serving service answered it.
#[must_use]
pub fn as_published(answered: Answered) -> Answered {
    Answered {
        headers: answered
            .headers
            .into_iter()
            .map(|(name, value)| {
                let published = PUBLISHED_HEADER_NAMES
                    .iter()
                    .find(|published| published.eq_ignore_ascii_case(&name));
                match published {
                    Some(published) => ((*published).to_string(), value),
                    None => (name, value),
                }
            })
            .collect(),
        ..answered
    }
}

/// Whether the execution environment `facts` describes RUNS the Cloud Extensions runtime:
/// whether a version this endpoint publishes the runtime as is among the layers that
/// environment mounted
/// ([`crate::state::published_layers::names_the_cloud_extensions_runtime`]).
fn runs_the_runtime(facts: &FunctionFacts) -> bool {
    facts
        .layers
        .iter()
        .any(|arn| crate::state::published_layers::names_the_cloud_extensions_runtime(arn))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARN of the published Cloud Extensions runtime layer in a Region, as this emulator
    /// advertises it.
    fn runtime_layer(region: &str) -> String {
        crate::state::published_layers::PUBLISHED_LAYERS
            .iter()
            .find(|layer| {
                layer.parameter_path == crate::state::published_layers::CLOUD_EXTENSIONS_RUNTIME_PATH
            })
            .expect("the catalog publishes the Cloud Extensions runtime")
            .version_arn(region)
    }

    /// A sandbox of an environment that mounted `layers`.
    fn sandbox_mounting(layers: Vec<String>) -> Sandbox {
        Sandbox::new(FunctionFacts {
            function_name: "fn".to_string(),
            function_version: "$LATEST".to_string(),
            handler: "index.handler".to_string(),
            account_id: "000000000000".to_string(),
            region: "us-east-1".to_string(),
            architecture: "x86_64".to_string(),
            restored_from_a_snapshot: false,
            layers,
            variables: ::std::collections::BTreeMap::new(),
        })
    }

    /// RULE: the interface is addressed at the sandbox's own loopback interface and the port
    /// the runtime publishes, however the handler spelled that interface, and at nothing else.
    ///
    /// The rows differ along what the rule generalises over: the spelling of the loopback
    /// interface, the port, the scheme, whether the base path is written bare, with a trailing
    /// separator or with segments below it, whether a query is carried, and the addresses that
    /// name another extension or no URL at all.
    #[test]
    fn only_the_published_loopback_port_of_a_served_extension_is_addressed() {
        let mounted = sandbox_mounting(vec![runtime_layer("us-east-1")]);
        // (the URL a handler wrote, the target it addresses — `None` for something else)
        let rows: Vec<(&str, Option<&str>)> = vec![
            ("http://localhost:5333/appconfig", Some("/appconfig")),
            ("http://localhost:5333/appconfig/", Some("/appconfig/")),
            ("http://127.0.0.1:5333/appconfig/", Some("/appconfig/")),
            ("http://[::1]:5333/appconfig", Some("/appconfig")),
            (
                "http://localhost:5333/appconfig/flags?x=1",
                Some("/appconfig/flags?x=1"),
            ),
            // Another port of the same interface is not the one the runtime publishes.
            ("http://localhost:2773/appconfig", None),
            ("http://localhost/appconfig", None),
            // The interface serves plaintext HTTP, so another scheme addresses something else.
            ("https://localhost:5333/appconfig", None),
            // A host that is not the sandbox's own loopback interface.
            ("http://appconfig.us-east-1.amazonaws.com:5333/appconfig", None),
            // A base path no extension of this emulator is served under.
            ("http://localhost:5333/", None),
            ("http://localhost:5333/secretsmanager", None),
            ("http://localhost:5333/appconfigdata", None),
            // Not a URL at all.
            ("localhost:5333/appconfig", None),
            ("", None),
        ];
        for (url, target) in rows {
            let reached = addressed(url, Some(&mounted));
            match target {
                Some(target) => assert_eq!(
                    reached,
                    Some(ReachedExtension {
                        signing_name: "appconfig",
                        target: target.to_string(),
                    }),
                    "case {url:?}: expected the request to reach {target:?}, got {reached:?}"
                ),
                None => assert!(
                    reached.is_none(),
                    "case {url:?}: expected no extension interface, got {reached:?}"
                ),
            }
        }
    }

    /// RULE: the interface exists where the RUNTIME runs — in an environment that mounted the
    /// layer this endpoint publishes it as — and nowhere else.
    ///
    /// The rows differ along which layers the environment mounted: the runtime's own build in
    /// the Region it runs in and in another, another published layer, a layer of the account's
    /// own, and no layer at all; and a run given no sandbox of this emulator.
    #[test]
    fn the_interface_is_served_only_where_the_runtime_layer_is_mounted() {
        let other_published = crate::state::published_layers::PUBLISHED_LAYERS
            .iter()
            .find(|layer| {
                layer.parameter_path
                    == crate::state::published_layers::PARAMETERS_AND_SECRETS_EXTENSION_PATH
            })
            .expect("the catalog publishes the parameters and secrets extension")
            .version_arn("us-east-1");
        let url = "http://localhost:5333/appconfig/";
        // (the case, the layers mounted, whether the interface is served)
        let rows: Vec<(&str, Vec<String>, bool)> = vec![
            (
                "the runtime's own published version",
                vec![runtime_layer("us-east-1")],
                true,
            ),
            (
                "the runtime's published version in another Region",
                vec![runtime_layer("eu-west-1")],
                true,
            ),
            (
                "the runtime mounted beside other layers",
                vec![
                    other_published.clone(),
                    "arn:aws:lambda:us-east-1:000000000000:layer:own:3".to_string(),
                    runtime_layer("us-east-1"),
                ],
                true,
            ),
            (
                "another published extension's layer",
                vec![other_published],
                false,
            ),
            (
                "a layer of the account's own",
                vec!["arn:aws:lambda:us-east-1:000000000000:layer:own:3".to_string()],
                false,
            ),
            ("no layer at all", Vec::new(), false),
        ];
        for (case, layers, served) in rows {
            let sandbox = sandbox_mounting(layers);
            assert_eq!(
                addressed(url, Some(&sandbox)).is_some(),
                served,
                "case {case:?}: expected the interface to be {}",
                if served { "served" } else { "unserved" }
            );
        }
        assert!(
            addressed(url, None).is_none(),
            "a run given no sandbox addresses no interface of one"
        );
    }
}
