// SPDX-License-Identifier: CC0-1.0

//! The APP MESH PROXY a task definition declares its task's traffic is redirected through, and
//! the refusal a proxy of a kind Amazon ECS does not run earns.
//!
//! `ProxyConfiguration$type` is "the proxy type. The only supported value is `APPMESH`", and the
//! member's own enum publishes exactly that one value
//! (`smithy_query(query="shape", shape="com.amazonaws.ecs#ProxyConfigurationType")`), so a value
//! outside the set names a proxy nothing would configure on the instance the task is created on.
//!
//! RECORDED behaviour of `RegisterTaskDefinition`: that condition is answered as the client error
//! it is, in a sentence of its own about the RESOURCE TYPE the request named rather than in the
//! model's generic clause about a member's value set ([`super::enum_value_message`]).

use super::*;

/// The member a validation path steps into a proxy configuration at.
const PROXY_CONFIGURATION_MEMBER: &str = "proxyConfiguration";

/// The member of that configuration whose value is a closed set, as the API spells it.
const PROXY_TYPE_MEMBER: &str = "type";

/// `ClientException$message` for a `proxyConfiguration` naming a proxy kind Amazon ECS does not
/// run, or `None` when `member_path` names any other member.
///
/// The variable parts are the VALUE the request carried, quoted back so the caller can see which
/// of its values was refused, and the kinds this API does run — the member's own value set
/// (`crate::ops::types::PROXY_CONFIGURATION_TYPE_VALUES`), so the sentence cannot drift from what
/// the model publishes. Everything else is fixed text.
pub fn proxy_type_value_message(member_path: &str, value: &str) -> Option<String> {
    let steps: Vec<&str> = member_path.split('.').collect();
    if !steps.contains(&PROXY_CONFIGURATION_MEMBER)
        || member_named(member_path) != PROXY_TYPE_MEMBER
    {
        return None;
    }
    Some(unsupported_resource_type_message(
        value,
        crate::ops::types::PROXY_CONFIGURATION_TYPE_VALUES,
    ))
}

/// That sentence: the unsupported value, and the supported ones as a bracketed list of quoted
/// values — the form a recorded refusal states them in.
fn unsupported_resource_type_message(value: &str, supported: &[&str]) -> String {
    let quoted: Vec<String> = supported.iter().map(|kind| format!("'{kind}'")).collect();
    format!(
        "An unsupported resource type '{value}' was specified. Specify one of the following \
         supported resource types: [{}].",
        quoted.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence is the proxy TYPE's own — it quotes the value the request carried and
    /// states the kinds the member publishes — and no other member earns it.
    #[test]
    fn an_unsupported_proxy_kind_is_stated_with_the_kinds_the_member_publishes() {
        // (case, the validation path, the value it carried, the sentence it earns)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the proxy type of a registration",
                "proxyConfiguration.type",
                "ENVOY",
                true,
            ),
            (
                "the same member spelled under a nested path",
                "taskDefinition.proxyConfiguration.type",
                "nginx",
                true,
            ),
            (
                "another member of the same configuration",
                "proxyConfiguration.containerName",
                "envoy",
                false,
            ),
            (
                "a member of the same name on another shape",
                "firelensConfiguration.type",
                "fluentbit",
                false,
            ),
            ("a member of no configuration at all", "networkMode", "awsvpc", false),
        ];
        for (case, path, value, stated) in rows {
            let actual = proxy_type_value_message(path, value);
            let expected = stated.then(|| {
                format!(
                    "An unsupported resource type '{value}' was specified. Specify one of the \
                     following supported resource types: ['APPMESH']."
                )
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the kinds the sentence states are the member's own published set, so a kind added to
    /// the model is stated without this sentence being rewritten.
    #[test]
    fn the_stated_kinds_are_the_members_published_set() {
        let stated = proxy_type_value_message("proxyConfiguration.type", "ENVOY")
            .expect("the proxy type earns the sentence");
        for kind in crate::ops::types::PROXY_CONFIGURATION_TYPE_VALUES {
            assert!(
                stated.contains(&format!("'{kind}'")),
                "case {kind:?}: expected the sentence to state the kind, got {stated:?}"
            );
        }
    }
}
