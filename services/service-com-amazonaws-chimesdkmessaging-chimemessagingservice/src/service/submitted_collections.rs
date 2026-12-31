// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause can state
//! the collection — and the value — the REQUEST carried.
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of
//! its own: a value past its echo ceiling becomes a prefix plus a marker naming the whole
//! value's byte size, and a collection becomes a count of its items. Neither is wire text
//! AWS emits — an AWS clause that states a value states the one the request carried, whole,
//! and states a list as its bracketed elements — and neither can be recovered from the
//! violations alone, which is all
//! [`::smithy_server_runtime::Service::override_refusal`] is handed. The same walk reports a
//! constraint one ELEMENT of a list broke at that element, where this service states one
//! clause at the LIST quoting the collection that member held
//! ([`super::stated_constraints`]) — again a value only the request holds.
//!
//! So both are read where the request still is, around the operation, by the shared wrapper
//! that owns that reading and every bound on what one clause may quote
//! ([`QuotedRefusals::over_grouping_elements_keeping_withheld_quoting_up_to`]); the WORDING
//! stays this service's ([`super::stated_constraints::stated_quoting`], which that wrapper
//! asks with the collections it read), so a refusal the wrapper answers and one the
//! framework's walk answers cannot differ in anything but a clause's value half. A request
//! that breaks no modelled constraint is handed straight to the operation behind the wrapper,
//! which is every request this emulator serves successfully.
//!
//! The value the validating walk WITHHELD stays withheld: a clause about a member the model
//! marks `@sensitive` names the member and the requirement alone, which is what this
//! service's refusals of such a member are recorded stating, while the clause stated at a
//! COLLECTION still quotes the collection the request carried.
//!
//! EVERY operation is served through it, because the rule is the service's rather than one
//! operation's: this model's constrained members are spread across the whole surface — an
//! ARN, a name, a tag key, a page token, a message id — so there is no operation whose
//! refusals could not quote an elided value or a collection.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use ::std::sync::Arc;

/// The largest single value one constraint clause of this service quotes: the shared
/// ceiling, which this model needs no exception to — its longest constrained member
/// (`ChimeArn`, `@length` 5..1600) is bounded far below it, and the collections its clauses
/// quote are kept under the same ceiling.
const MAX_QUOTED_VALUE: usize = ::service_common::validation::MAX_RESTORED_ECHO;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served behind
/// [`QuotedRefusals`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by, so a
/// wrapped operation can never land under a key the protocol never resolves.
macro_rules! serve_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(
                    QuotedRefusals::over_grouping_elements_keeping_withheld_quoting_up_to::<
                        MAX_QUOTED_VALUE,
                        crate::ops::$module::$operation<Eng>,
                    >(
                        ::std::boxed::Box::new(
                            crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                        ),
                        super::stated_constraints::stated_quoting,
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine — the same one the
/// generated entry is built from, so a wrapped operation reads and writes the one store —
/// and served behind [`QuotedRefusals`].
pub fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve_operations!(
        table,
        engine,
        associate_channel_flow::AssociateChannelFlow,
        batch_create_channel_membership::BatchCreateChannelMembership,
        channel_flow_callback::ChannelFlowCallback,
        create_channel::CreateChannel,
        create_channel_ban::CreateChannelBan,
        create_channel_flow::CreateChannelFlow,
        create_channel_membership::CreateChannelMembership,
        create_channel_moderator::CreateChannelModerator,
        delete_channel::DeleteChannel,
        delete_channel_ban::DeleteChannelBan,
        delete_channel_flow::DeleteChannelFlow,
        delete_channel_membership::DeleteChannelMembership,
        delete_channel_message::DeleteChannelMessage,
        delete_channel_moderator::DeleteChannelModerator,
        delete_messaging_streaming_configurations::DeleteMessagingStreamingConfigurations,
        describe_channel::DescribeChannel,
        describe_channel_ban::DescribeChannelBan,
        describe_channel_flow::DescribeChannelFlow,
        describe_channel_membership::DescribeChannelMembership,
        describe_channel_membership_for_app_instance_user::DescribeChannelMembershipForAppInstanceUser,
        describe_channel_moderated_by_app_instance_user::DescribeChannelModeratedByAppInstanceUser,
        describe_channel_moderator::DescribeChannelModerator,
        disassociate_channel_flow::DisassociateChannelFlow,
        get_channel_membership_preferences::GetChannelMembershipPreferences,
        get_channel_message::GetChannelMessage,
        get_channel_message_status::GetChannelMessageStatus,
        get_messaging_session_endpoint::GetMessagingSessionEndpoint,
        get_messaging_streaming_configurations::GetMessagingStreamingConfigurations,
        list_channel_bans::ListChannelBans,
        list_channel_flows::ListChannelFlows,
        list_channel_memberships::ListChannelMemberships,
        list_channel_memberships_for_app_instance_user::ListChannelMembershipsForAppInstanceUser,
        list_channel_messages::ListChannelMessages,
        list_channel_moderators::ListChannelModerators,
        list_channels::ListChannels,
        list_channels_associated_with_channel_flow::ListChannelsAssociatedWithChannelFlow,
        list_channels_moderated_by_app_instance_user::ListChannelsModeratedByAppInstanceUser,
        list_sub_channels::ListSubChannels,
        list_tags_for_resource::ListTagsForResource,
        put_channel_expiration_settings::PutChannelExpirationSettings,
        put_channel_membership_preferences::PutChannelMembershipPreferences,
        put_messaging_streaming_configurations::PutMessagingStreamingConfigurations,
        redact_channel_message::RedactChannelMessage,
        search_channels::SearchChannels,
        send_channel_message::SendChannelMessage,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_channel::UpdateChannel,
        update_channel_flow::UpdateChannelFlow,
        update_channel_message::UpdateChannelMessage,
        update_channel_read_marker::UpdateChannelReadMarker,
    );
    table
}

#[cfg(test)]
mod tests {
    use super::operations;
    use ::std::sync::Arc;

    /// Every operation this crate holds a handler for, read off the `//! @op <Name>` header
    /// of each file in `src/ops/` rather than written out here — the SAME place the build's
    /// scaffold reader takes this service's generated routing table from, so the enumeration
    /// above cannot drift from the handlers.
    fn served_operations() -> Vec<String> {
        let ops = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops");
        let mut named: Vec<String> = ::std::fs::read_dir(&ops)
            .expect("this crate's operation handlers")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "rs"))
            .filter_map(|path| ::std::fs::read_to_string(path).ok())
            .filter_map(|text| {
                text.lines()
                    .find_map(|line| line.trim().strip_prefix("//! @op ").map(str::trim))
                    .filter(|name| !name.is_empty())
                    .map(::std::string::ToString::to_string)
            })
            .collect();
        named.sort();
        named
    }

    /// RULE: every operation this service serves is filed under the key the protocol
    /// resolves — its modelled operation name — and nothing else is.
    #[test]
    fn every_served_operation_is_filed_behind_the_wrapper() {
        let table = operations(&Arc::new(()));
        let served = served_operations();
        assert!(
            served.len() > 40,
            "expected a handler per operation of this model's surface, got {} operation(s)",
            served.len()
        );
        for name in &served {
            assert!(
                table.get(name).is_some(),
                "case {name:?}: expected the operation to be served behind the wrapper that \
                 reads the collections a clause quotes"
            );
        }
        // A name no model of this service declares earns no row.
        assert!(
            table.get("Nonesuch").is_none(),
            "case \"Nonesuch\": expected no row for a name this crate serves no handler for"
        );
    }
}
