// SPDX-License-Identifier: CC0-1.0

//! What a reported component says about each of its properties: every `ComponentProperty` a
//! reported component carries reports its `bindings` map and its `concat` list, empty where
//! the stored property carries neither.
//!
//! Recorded behaviour, and the component half of what a reported theme already does: a theme
//! value stored without children is reported carrying the empty `children` list
//! (`crate::state::reported_theme_values`), and a component property stored with a value alone
//! is reported as `{"value": …, "bindings": {}, "concat": []}`. Neither member is `@default`
//! and neither is `@required`
//! (`smithy_query(query="shape",shape="ComponentProperty",model_path="services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json")`),
//! so what a report fills is observed rather than modelled — which is why it is stated here, in
//! the one place every reported component goes through, rather than inferred from the shape. A
//! caller that reads a component back to render it, to diff it against a template or to feed it
//! into a later `UpdateComponent` body indexes those two members without a presence check.
//!
//! The STORED record is not touched: the fill shapes what an answer reports, so a property is
//! persisted exactly as the request that wrote it carried it and `UpdateComponent` still
//! merges onto that.
//!
//! ## Where the shape sits
//!
//! A `ComponentProperty` is reachable from a `Component` at every place the model puts one
//! (`smithy_query(query="closure",operation="GetComponent")`): the component's own
//! `properties` map, a child's `properties` map at every depth of `children`, the parameters
//! of an event of the component or of any of those children (`ActionParameters` carries six
//! of them beside its `fields` map and the property its `state` sets), and — inside a property
//! — every entry of its own `concat` list and both branches of its `condition`. The fill
//! applies at all of them, because they are all one shape and a reported component reports one
//! shape one way.
//!
//! ## Why the walk carries a queue
//!
//! `ComponentProperty$concat` and `ComponentChild$children` nest THEMSELVES to whatever depth
//! the request that stored them carried, so the walk below descends them through an explicit
//! queue rather than by recursion — the same reason
//! `crate::state::reported_theme_values` walks a theme's values with one: no stored document
//! can drive this walk into the call stack.

use std::collections::HashMap;

use crate::ops::types::{
    ActionParameters, Component, ComponentChild, ComponentEvent, ComponentProperty,
};

/// Materialise the two members every reported `ComponentProperty` of `component` carries.
///
/// The component is the one [`crate::state::StoredComponent::to_component`] built from the
/// record, so the document mutated here is the answer's own copy and the stored record is
/// untouched.
pub(crate) fn materialise_reported_properties(component: &mut Component) {
    let mut properties: Vec<&mut ComponentProperty> = Vec::new();
    let mut children: Vec<&mut ComponentChild> = Vec::new();

    properties.extend(component.properties.values_mut());
    if let Some(events) = component.events.as_mut() {
        collect_event_properties(events, &mut properties);
    }
    if let Some(list) = component.children.as_mut() {
        children.extend(list.iter_mut());
    }
    // Every level of the `children` tree contributes the properties and the events of the
    // children it holds, so a property nested under any depth of children is reported the way
    // the component's own are.
    while let Some(child) = children.pop() {
        let ComponentChild {
            properties: child_properties,
            children: nested,
            events,
            ..
        } = child;
        properties.extend(child_properties.values_mut());
        if let Some(events) = events.as_mut() {
            collect_event_properties(events, &mut properties);
        }
        if let Some(nested) = nested.as_mut() {
            children.extend(nested.iter_mut());
        }
    }

    while let Some(property) = properties.pop() {
        let ComponentProperty {
            bindings,
            concat,
            condition,
            ..
        } = property;
        bindings.get_or_insert_with(HashMap::new);
        let concat = concat.get_or_insert_with(Vec::new);
        // A concatenated part is a property in its own right, and so is each branch of a
        // condition: both are reported the way the property holding them is.
        properties.extend(concat.iter_mut());
        if let Some(condition) = condition.as_deref_mut() {
            properties.extend(condition.then.as_deref_mut());
            properties.extend(condition.r#else.as_deref_mut());
        }
    }
}

/// Every `ComponentProperty` the events of one component or child carry, pushed onto
/// `properties`.
///
/// An event's `parameters` is an `ActionParameters`, which names a property for each kind of
/// action it configures — the navigation target, the element an action acts on, the signed-out
/// scope, the component id — beside the `fields` it maps onto a data model and the property its
/// `state` sets. The structure is taken apart MEMBER BY MEMBER rather than read through its
/// fields, so a member added to it later does not travel silently: this stops compiling until
/// it is named here and placed on one side or the other.
fn collect_event_properties<'a>(
    events: &'a mut HashMap<String, ComponentEvent>,
    properties: &mut Vec<&'a mut ComponentProperty>,
) {
    for event in events.values_mut() {
        let Some(parameters) = event.parameters.as_mut() else {
            continue;
        };
        let ActionParameters {
            r#type,
            url,
            anchor,
            target,
            global,
            // The one member of the structure that is not a property and holds none: the NAME
            // of the data model the action operates on.
            model: _,
            id,
            fields,
            state,
        } = parameters;
        properties.extend(r#type.as_mut());
        properties.extend(url.as_mut());
        properties.extend(anchor.as_mut());
        properties.extend(target.as_mut());
        properties.extend(global.as_mut());
        properties.extend(id.as_mut());
        if let Some(fields) = fields.as_mut() {
            properties.extend(fields.values_mut());
        }
        if let Some(state) = state.as_mut() {
            properties.push(&mut state.set);
        }
    }
}
