// SPDX-License-Identifier: CC0-1.0

//! Intentionally EMPTY, and declared because `automod` declares one module per `.rs` file of
//! this directory. It carries no items, so it compiles to nothing and costs this target's link
//! budget nothing.
//!
//! The rule this directory drives for an EventBridge rule's Amazon ECS task targets is
//! [`crate::events_ecs_target_launch_on_the_started_binary`].
