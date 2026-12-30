// SPDX-License-Identifier: CC0-1.0

//! The `TransactWriteItems` action-cap refusal is pinned by
//! `crate::transact_items_cap_refusal`, which reads it back beside the transactional READ's:
//! the clause names the member as the API spells it, states the bound it broke and states
//! nothing of the submitted actions, over every frame an action comes in, so this module
//! declares no case of its own.
