// SPDX-License-Identifier: CC0-1.0

//! The walk that re-reads a request's own values, which every echo [`super`] restores into a
//! clause comes from: one [`ShapeSerializer`] over the built input, recording each leaf and
//! each composite rendering under the path the validating walk names it by.
//!
//! [`super`] owns which of those values a clause states and under which bounds; this module
//! owns the traversal that produces them.

use super::*;

/// A [`ShapeSerializer`] that records each string-rendered leaf of a built value with
/// the path the validating walk names it by, instead of producing output.
///
/// It checks nothing: the constraints have already been checked, and this walk exists
/// only to recover the values those checks elided. What it collects is bounded by
/// [`MAX_RECORDED_LEAVES`] and [`MAX_RECORDED_BYTES`], so neither its memory nor its
/// traversal is sized by the request.
#[derive(Debug, Default)]
pub(super) struct SubmittedValues {
    /// Recorded leaves in walk order (a `@uniqueItems` duplicate is the first repeat in
    /// that order).
    pub(super) leaves: Vec<(String, String)>,
    /// Owned bytes recorded so far: path plus value, both caller-sized.
    pub(super) recorded: usize,
    /// Whether this walk also notes, for each leaf it records, the `@pattern` the model
    /// declares at that position. Off by default, so a caller that only reads values pays
    /// neither the trait lookups nor the owned bookkeeping for them.
    pub(super) patterns: bool,
    /// For each recorded leaf whose position declares a `@pattern`: that leaf's index in
    /// `leaves`, the expression as the model wrote it, and whether a clause about it may
    /// quote the value. Empty unless `patterns`.
    ///
    /// An INDEX rather than a second copy of the path and the value: the leaf it speaks for
    /// is the one this walk already recorded, so nothing of the request is held twice.
    pub(super) patterned: Vec<(usize, &'static str, bool)>,
    /// Every member position reached, paired with its clause rendering — see
    /// [`submitted_renderings`]. Empty unless `renders`.
    pub(super) renderings: Vec<(String, Option<String>)>,
    /// Whether this walk records the KEYS a map held. Off by default, so a caller that only
    /// reads values pays neither the bookkeeping nor the owned text for them.
    pub(super) keys: bool,
    /// Each key a MAP this walk reached held, paired with that map's own member position,
    /// in walk order. Empty unless `keys`.
    ///
    /// A map's key is the one constrained value no walk ahead of a handler reports — the
    /// validating walk treats it as a path SEGMENT rather than as a leaf — so a caller that
    /// holds a key to the set its shape declares ([`submitted_map_members`]) has to read the
    /// keys themselves. Bounded by the same stated position count and value ceiling the
    /// leaves are ([`Self::record_key`]), so neither the memory nor the text this holds is
    /// sized by the request.
    pub(super) map_keys: Vec<(String, String)>,
    /// Owned bytes `renderings` holds: positions plus renderings.
    pub(super) rendered: usize,
    /// Leaf positions VISITED, recorded or not: the walk's own stop condition
    /// ([`Self::done`]), which must not depend on whether a leaf was kept.
    pub(super) visited: usize,
    /// Whether this walk composes renderings at all. Off by default, so a caller that
    /// only reads leaves pays neither the frames nor the owned text for them.
    pub(super) renders: bool,
    /// Which members a STRUCTURE renders over, as the caller stated it
    /// ([`StructureForm`]).
    pub(super) structures: StructureForm,
    /// Which of the positions it reaches this walk RECORDS a rendering for, as the caller
    /// stated it ([`RecordedPositions`]). Every one by default, so a caller that reads one
    /// reported violation's own value finds it whatever member that violation names.
    pub(super) positions: RecordedPositions,
    /// Whether a MAP renders at all, as the caller stated it ([`MapForm`]).
    pub(super) maps: MapForm,
    /// How the rendering of a value the model marks `@sensitive` reaches a clause, as the
    /// caller stated it ([`SensitiveValues`]). Disclosed by default: which values a service
    /// discloses in its refusals is that service's own fact, and a walk that withheld them
    /// unasked would drop the value half from clauses whose recordings carry it.
    pub(super) sensitive_values: SensitiveValues,
    /// How an INSTANT renders inside a value this walk composes ([`InstantRendering`]), or
    /// `None` for [`modelled_instant`], the form the framework's own walk states.
    pub(super) instants: Option<InstantRendering>,
    /// How a FLOATING-POINT value renders inside a value this walk composes
    /// ([`FloatRendering`]), or `None` for Rust's own `to_string`, the form the framework's
    /// own walk states.
    pub(super) floats: Option<FloatRendering>,
    /// The member positions this walk may visit and record, or `None` for
    /// [`MAX_RECORDED_LEAVES`], the count this module states. A caller whose model
    /// declares a collection larger than that count states its own ceiling
    /// ([`submitted_renderings_over`]), because a composite renders only from children the
    /// walk reached.
    pub(super) max_positions: Option<usize>,
    /// The largest single leaf this walk copies, or `None` for [`MAX_RESTORED_ECHO`], the
    /// bound this module states. A caller that quotes a value up to a ceiling of its own
    /// ([`submitted_leaves_up_to`]) collects to that same ceiling, because a leaf no clause
    /// could quote is not worth copying.
    pub(super) max_value: Option<usize>,
    /// The largest single LEAF rendering this walk keeps, or `None` for
    /// [`MAX_RESTORED_ECHO`], the bound this module states. A caller that quotes one value
    /// up to a ceiling of its own
    /// ([`refusing_violations_with_declared_echoes_quoting_up_to`]) keeps a rendering up to
    /// that same ceiling, because a rendering no clause could quote is not worth holding. A
    /// COMPOSITE's rendering is bounded by [`Self::max_render`], which a caller states
    /// separately: a composite is built from many of a caller's values rather than being
    /// one of them.
    pub(super) max_echo: Option<usize>,
    /// The largest single COMPOSITE rendering this walk keeps, or `None` for
    /// [`MAX_RESTORED_ECHO`], the bound this module states. A caller whose recordings show
    /// a clause quoting a whole collection larger than that states its own ceiling
    /// ([`refusing_violations_with_declared_echoes_rendering_up_to`]), from the declared
    /// maximum of the collection in question, so the ceiling is a model constant and the
    /// text this walk holds is not sized by the request.
    pub(super) max_render: Option<usize>,
    /// The composites currently open, innermost last, collecting the children each
    /// renders from. Pushed and popped with `collections`.
    pub(super) open: Vec<Composite>,
    /// Dotted path segments from the root to the value being written.
    pub(super) path: Vec<String>,
    /// Active collection frames, innermost last.
    pub(super) collections: Vec<Frame>,
    /// Set once any string-rendered leaf was DROPPED rather than recorded — because the
    /// leaf cap stopped the walk, or because one value was larger than
    /// [`MAX_RESTORED_ECHO`], or because the byte budget was spent. The collection is then
    /// no longer a faithful picture of the request, which matters to a caller that reads a
    /// WHOLE collection out of it ([`submitted_lists`]) rather than one named leaf: with a
    /// leaf missing, a list would render short, stating a value the caller never sent.
    /// Restoring a single named echo is unaffected, since an absent leaf simply yields no
    /// candidate.
    pub(super) skipped: bool,
}

impl SubmittedValues {
    /// The largest single leaf this walk copies; see [`Self::max_value`].
    pub(super) fn value_bound(&self) -> usize {
        self.max_value.unwrap_or(MAX_RESTORED_ECHO)
    }

    /// `value` as this walk renders a floating-point number: the form the caller stated
    /// ([`FloatRendering`]), or `plain` — the framework's own `to_string` of it — where the
    /// caller stated none.
    pub(super) fn rendered_float(&self, value: f64, plain: String) -> String {
        match self.floats {
            Some(render) => render(value),
            None => plain,
        }
    }

    /// The largest single leaf rendering this walk keeps; see [`Self::max_echo`].
    pub(super) fn echo_bound(&self) -> usize {
        self.max_echo.unwrap_or(MAX_RESTORED_ECHO)
    }

    /// The largest single composite rendering this walk keeps; see [`Self::max_render`].
    pub(super) fn render_bound(&self) -> usize {
        self.max_render.unwrap_or(MAX_RESTORED_ECHO)
    }

    /// True once no further leaf can be recorded, so the rest of the walk is skipped.
    ///
    /// Counted over every leaf VISITED rather than over the leaves kept: a leaf dropped
    /// for its size is not recorded, so a request made of oversized values would
    /// otherwise keep this false and let the walk run over every member of it.
    ///
    /// Reaching the cap also means a leaf the walk has not got to will be dropped, so it
    /// records that the collection is incomplete.
    pub(super) fn done(&mut self) -> bool {
        let done = self.visited >= self.position_bound();
        self.skipped |= done;
        done
    }

    /// The member positions this walk may visit and record; see [`Self::max_positions`].
    pub(super) fn position_bound(&self) -> usize {
        self.max_positions.unwrap_or(MAX_RECORDED_LEAVES)
    }

    /// The positions this walk may RECORD a rendering for — leaves and the composites they
    /// are children of alike. The same stated number as [`Self::position_bound`], counted
    /// separately from it: a composite's own position is recorded after its children's, so
    /// one request fills this count faster than the leaf count.
    pub(super) fn recorded_renderings_bound(&self) -> usize {
        self.max_positions.unwrap_or(MAX_RECORDED_RENDERINGS)
    }

    /// The children ONE composite may render from: the same stated ceiling the walk VISITS
    /// positions under ([`Self::position_bound`]), because a composite renders only from
    /// children the walk reached — so a service that states its own position ceiling, from
    /// the declared maximum of a collection longer than [`MAX_RENDERED_CHILDREN`], gets that
    /// collection rendered rather than a count it could never have echoed
    /// ([`refusing_violations_with_echoes_over`]). A caller that states none keeps this
    /// module's own count, which is the same number as the default leaf budget.
    pub(super) fn child_bound(&self) -> usize {
        self.max_positions.unwrap_or(MAX_RENDERED_CHILDREN)
    }

    /// The lowerCamel path segment for `schema`, if it is a member schema.
    pub(super) fn segment_for(schema: &Schema) -> Option<String> {
        schema.member_name().map(path::member)
    }

    /// Push `schema`'s member-name segment, run `body`, then pop. A schema that is not a
    /// member schema (the root input) leaves the path unchanged.
    pub(super) fn with_segment<R>(&mut self, schema: &Schema, body: impl FnOnce(&mut Self) -> R) -> R {
        match Self::segment_for(schema) {
            Some(segment) => {
                self.path.push(segment);
                let out = body(self);
                self.path.pop();
                out
            }
            None => body(self),
        }
    }

    /// The path segment for a child written directly inside the innermost collection
    /// frame, advancing list state; `None` when this write is not a collection child, so
    /// the caller falls back to the member-name segment.
    ///
    /// `terminal` is true when the child itself is the value: a list element names its
    /// position either way, while a map entry names just its key for the value itself and
    /// `<key>.member` when the walk is descending into it.
    pub(super) fn begin_child(&mut self, terminal: bool) -> Option<String> {
        match self.collections.last_mut()? {
            Frame::List { index } => {
                *index += 1;
                Some(path::element(*index))
            }
            Frame::Map { pending_key, .. } => {
                let key = pending_key.clone().unwrap_or_default();
                Some(if terminal { key } else { path::entry(&key) })
            }
            Frame::Struct => None,
        }
    }

    /// After a child completes inside a map frame, expect the next entry's key.
    pub(super) fn end_child(&mut self) {
        if let Some(Frame::Map { expecting_key, .. }) = self.collections.last_mut() {
            *expecting_key = true;
        }
    }

    /// The walk stopped before the value now being written: the composite that value
    /// belongs to is missing a child, so it must render as nothing rather than as a value
    /// with a part of itself left out.
    pub(super) fn abandoned(&mut self) {
        if let Some(open) = self.open.last_mut() {
            open.truncated = true;
        }
    }

    /// Record the leaf now being written, when it has a string rendering and fits the
    /// bounds this walk states.
    pub(super) fn record(&mut self, value: Option<&str>) {
        let Some(value) = value else {
            return;
        };
        // A value no clause could carry anyway (see `MAX_RESTORED_ECHO`), or one that
        // does not fit what is left of the byte budget, is not copied at all. A later,
        // smaller leaf can still be recorded, so this is not terminal — but the collection
        // now has a hole in it, which `skipped` records.
        let leaf_path = path::join(&self.path);
        let bytes = leaf_path.len() + value.len();
        // The byte budget is at least the largest single value this walk may copy, plus a
        // STATED allowance for the path it was found at, so one value a service states its
        // own ceiling for is collected whole; a caller that states none keeps this module's
        // own budget. The allowance is a constant rather than the path's own length, which
        // a caller's map keys contribute to, so nothing of the request raises this budget.
        if value.len() > self.value_bound()
            || self.recorded + bytes
                > MAX_RECORDED_BYTES.max(self.value_bound().saturating_add(MAX_RECORDED_PATH))
        {
            self.skipped = true;
            return;
        }
        self.recorded += bytes;
        self.leaves.push((leaf_path, value.to_string()));
    }

    /// Record one KEY of the map now being written, for a walk asked for them
    /// ([`Self::keys`]).
    ///
    /// Called with the path still naming the MAP itself — a key is written inside the map's
    /// own frame, before the entry it names contributes a segment — so the position recorded
    /// here is the member a clause about that map's keys is stated at.
    ///
    /// Bounded exactly as [`Self::record`] bounds a leaf: at most the stated position count,
    /// and no single key longer than the largest value one clause may quote, so a key no
    /// clause could carry is not copied at all. Past either bound the collection has a hole
    /// in it, which `skipped` records.
    pub(super) fn record_key(&mut self, key: Option<&str>) {
        if !self.keys {
            return;
        }
        let Some(key) = key else {
            return;
        };
        if self.map_keys.len() >= self.position_bound() || key.len() > self.value_bound() {
            self.skipped = true;
            return;
        }
        self.map_keys.push((path::join(&self.path), key.to_string()));
    }

    /// [`Self::record`], noting against the leaf it records the `@pattern` the model declares
    /// at this position — for a walk that was asked for them ([`Self::patterns`]), and only
    /// where a leaf was recorded at all, since a note speaks for a leaf this walk holds.
    pub(super) fn record_declaring(&mut self, schema: &Schema, value: Option<&str>) {
        let at = self.leaves.len();
        self.record(value);
        if !self.patterns || self.leaves.len() == at {
            return;
        }
        if let Some((pattern, sensitive)) = declared_pattern(schema) {
            self.patterned.push((at, pattern, sensitive));
        }
    }

    /// Whether the position now being written is one this walk records a rendering for: a
    /// position whose rendering only its PARENT prints never is, and under
    /// [`RecordedPositions::CollectionsOnly`] neither is a leaf or a structure.
    pub(super) fn records(&self, clause: Clause) -> bool {
        match clause {
            Clause::ParentOnly => false,
            Clause::OwnCollection => true,
            Clause::Own => self.positions == RecordedPositions::Every,
        }
    }

    /// Record the position now being written with how a clause renders the value it held,
    /// and hand that rendering to the composite this value is a child of, if any.
    ///
    /// Called with the path still naming this value, and AFTER a composite's own frame is
    /// closed, so the child lands on its PARENT.
    ///
    /// `clause` says whether the rendering is also the one a clause ABOUT this position may
    /// quote: [`Clause::ParentOnly`] hands it to the composite this value is a child of and
    /// records nothing for the position itself, which is what a BLOB needs — its enclosing
    /// structure prints it as the buffer it was read into, while a clause about the blob
    /// member itself states no value at all — and [`Clause::OwnCollection`] is the one kind
    /// of position a caller reading collections alone records
    /// ([`RecordedPositions::CollectionsOnly`]).
    pub(super) fn produced_as(&mut self, schema: &Schema, rendering: Option<String>, clause: Clause) {
        if !self.renders {
            return;
        }
        let position = path::join(&self.path);
        // A rendering no clause could carry (see `MAX_RESTORED_ECHO`) is neither kept nor
        // handed to the composite this value is a child of: holding it would retain
        // request-sized text once per nesting level. The composite then renders as
        // nothing, rather than as a value missing a part of itself.
        let rendering = rendering.filter(|rendered| rendered.len() <= self.echo_bound());
        // A value the model marks `@sensitive`, for a caller that states that rule: it
        // renders as nothing, so no composite holding it reaches a clause, or as the marker
        // that stands for a withheld value, so the composite still renders element for
        // element — either way a clause quoting a collection discloses none.
        let rendering = match self.sensitive_values {
            SensitiveValues::Disclosed => rendering,
            SensitiveValues::Withheld => rendering.filter(|_| !marked_sensitive(schema)),
            SensitiveValues::Redacted if marked_sensitive(schema) => {
                Some(WITHHELD_VALUE.to_string())
            }
            SensitiveValues::Redacted => rendering,
        };
        let bytes = position.len() + rendering.as_ref().map_or(0, String::len);
        if self.records(clause)
            && self.renderings.len() < self.recorded_renderings_bound()
            && self.rendered + bytes <= MAX_RECORDED_RENDERED_BYTES.max(self.echo_bound())
        {
            self.rendered += bytes;
            self.renderings.push((position, rendering.clone()));
        }
        // Computed before the composite is borrowed: a map entry's key lives on the frame
        // stack, not on the child. Read only by the form that renders a map, as the
        // declaring shape is read only by the forms that name one.
        let key = match (self.maps, self.collections.last()) {
            // The entry whose VALUE is being written: the key was captured when the codec
            // wrote it, just before this value, and is still pending.
            (
                MapForm::Entries,
                Some(Frame::Map {
                    expecting_key: false,
                    pending_key,
                }),
            ) => pending_key.clone(),
            _ => None,
        };
        let ceiling = self.render_bound();
        let children = self.child_bound();
        if let Some(open) = self.open.last_mut() {
            open.take(
                RenderedChild {
                    name: Self::segment_for(schema),
                    // Read only by the forms that need it, so a form that states no
                    // shape name pays no allocation for one.
                    declared_by: match self.structures {
                        StructureForm::EveryMemberDeclared
                        | StructureForm::MembersPrinted(_)
                        | StructureForm::MembersDeclaredBy(_) => declaring_shape(schema),
                        StructureForm::MembersSet => None,
                    },
                    key,
                    rendering,
                },
                children,
                ceiling,
            );
        }
    }

    /// One leaf write. `value` carries the leaf's text when its echo is the caller's own
    /// bytes (a string, or a big-number rendering) and is `None` for every other leaf
    /// kind — which is still walked, so a later leaf's path stays correct. `rendering` is
    /// how a clause states that value, which a number or a boolean has even though its
    /// text is not the caller's own bytes, and a map or a document has not at all.
    pub(super) fn leaf(&mut self, schema: &Schema, value: Option<&str>, rendering: Option<&str>) {
        self.leaf_rendered(schema, value, rendering, Clause::Own);
    }

    /// One leaf write whose rendering is for the composite this value is a CHILD of and not
    /// for a clause about the value itself ([`Clause::ParentOnly`]) — a blob, whose enclosing
    /// structure prints it as the buffer it was read into while its own clause states no
    /// value.
    pub(super) fn leaf_rendered_for_parent(
        &mut self,
        schema: &Schema,
        value: Option<&str>,
        rendering: Option<&str>,
    ) {
        self.leaf_rendered(schema, value, rendering, Clause::ParentOnly);
    }

    /// The body both leaf writes share: `clause` says whether the rendering is also the one a
    /// clause ABOUT this position may quote.
    pub(super) fn leaf_rendered(
        &mut self,
        schema: &Schema,
        value: Option<&str>,
        rendering: Option<&str>,
        clause: Clause,
    ) {
        if self.done() {
            self.abandoned();
            return;
        }
        // A map ENTRY KEY is written as a string against the map member's schema before
        // the entry's value. It is the value's path segment, not a leaf of its own — and
        // the one constrained value no walk ahead of a handler reports, so a walk asked for
        // the keys records it before it is turned into a segment.
        let captured = match self.collections.last_mut() {
            Some(Frame::Map {
                expecting_key,
                pending_key,
            }) if *expecting_key => {
                *pending_key = value.map(str::to_string);
                *expecting_key = false;
                true
            }
            _ => false,
        };
        if captured {
            self.record_key(value);
            return;
        }
        let rendering = rendering.map(str::to_string);
        // Every leaf POSITION counts against the walk's budget, whether or not its value
        // is kept, so the traversal is bounded by the cap even when nothing is recorded.
        self.visited += 1;
        match self.begin_child(true) {
            Some(segment) => {
                self.path.push(segment);
                self.record_declaring(schema, value);
                self.produced_as(schema, rendering, clause);
                self.path.pop();
                self.end_child();
            }
            None => self.with_segment(schema, |this| {
                this.record_declaring(schema, value);
                this.produced_as(schema, rendering, clause);
            }),
        }
    }

    /// Walk a collection (list or map): a collection that is itself a collection element
    /// shares the enclosing member's schema, whose name the enclosing level already
    /// pushed, so it contributes no segment of its own.
    pub(super) fn collection(
        &mut self,
        schema: &Schema,
        frame: Frame,
        write_children: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        if self.done() {
            self.abandoned();
            return Ok(());
        }
        let element = self.begin_child(false);
        let is_element = element.is_some();
        if let Some(segment) = element {
            self.path.push(segment);
        }
        let out = if is_element {
            self.walk_children(schema, frame, write_children)
        } else {
            self.with_segment(schema, |this| this.walk_children(schema, frame, write_children))
        };
        if is_element {
            self.path.pop();
            self.end_child();
        }
        out
    }

    /// Open `frame`, write the composite's children into it, then close it and record how
    /// the composite itself renders.
    pub(super) fn walk_children(
        &mut self,
        schema: &Schema,
        frame: Frame,
        write_children: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        // The one place this walk recurses, so the one place its DEPTH is bounded: the
        // leaf budget counts leaf positions only, which a value made of composites never
        // spends. Past the ceiling nothing is descended into, and the composite the walk
        // stopped inside renders as nothing rather than as a value with a part left out.
        if self.collections.len() >= MAX_RECORDED_DEPTH {
            self.skipped = true;
            self.abandoned();
            return Ok(());
        }
        // A LIST or a MAP position is the one a clause stated at a collection member quotes
        // (a struct's is not), which is what a caller reading collections alone records.
        let clause = match frame {
            Frame::List { .. } | Frame::Map { .. } => Clause::OwnCollection,
            Frame::Struct => Clause::Own,
        };
        self.collections.push(frame);
        if self.renders {
            self.open.push(Composite::default());
        }
        let out = write_children(self);
        let rendering = self.close_children(schema);
        self.produced_as(schema, rendering, clause);
        out
    }

    /// Close the innermost composite and render it from the children it collected.
    pub(super) fn close_children(&mut self, schema: &Schema) -> Option<String> {
        let frame = self.collections.pop();
        if !self.renders {
            return None;
        }
        let composite = self.open.pop().unwrap_or_default();
        if composite.truncated {
            return None;
        }
        let rendering = match frame {
            Some(Frame::List { .. }) => rendered_sequence(&composite.children, self.render_bound()),
            Some(Frame::Struct) => self.rendered_struct(schema, &composite.children),
            // A map renders only for a caller that states the form ([`MapForm`]), so a
            // service whose recordings show the valueless clause keeps it rather than
            // gaining a form it never emits.
            Some(Frame::Map { .. }) => match self.maps {
                MapForm::Entries => rendered_entries(&composite.children, self.render_bound()),
                MapForm::Unrendered => None,
            },
            None => None,
        };
        rendering.filter(|rendered| rendered.len() <= self.render_bound())
    }

    /// One closed STRUCT frame, rendered in the form the caller stated
    /// ([`StructureForm`]).
    ///
    /// A structure renders under its SHAPE's name, which only the shape's own schema
    /// carries: a list element is written against the element struct's own schema
    /// (`&Inner::SCHEMA`, from the generated `serialize_members`), while a struct reached
    /// as a MEMBER carries the member schema, whose name is the member's. Rendering that
    /// one would state `<member>(…)`, a form AWS never emits — so under
    /// [`StructureForm::MembersSet`] such a structure renders as nothing, and under the
    /// forms that name every member it is named by the shape its own members declare
    /// ([`declaring_shape`]), which is the one fact about it the member schema does not
    /// carry. The members that shape DECLARES are not reachable that way, so a structure
    /// reached as a member renders over the members it wrote — unless the caller stated that
    /// shape's printed members ([`StructureForm::MembersPrinted`]) or handed over the shape
    /// itself ([`StructureForm::MembersDeclaredBy`]), either of which is available at both
    /// positions.
    ///
    /// A UNION is the one shape no form names every member of: it carries EXACTLY one, so
    /// the members it did not carry are not members the caller left unset, and a clause
    /// naming them would state a value no value of that shape can have. One renders over the
    /// member written, at either position, under the same name every other form recovers.
    pub(super) fn rendered_struct(&self, schema: &Schema, children: &[RenderedChild]) -> Option<String> {
        let members = |name: &str| match self.structures {
            StructureForm::MembersPrinted(printed) => printed_members(printed, name),
            StructureForm::MembersDeclaredBy(shapes) => declared_members_of(shapes, name),
            _ => None,
        };
        let union = matches!(schema.shape_type(), aws_smithy_schema::ShapeType::Union);
        match schema.member_name() {
            // Written against the structure's OWN schema: that schema names the shape and
            // carries the members it declares.
            None => {
                let name = schema.shape_id().shape_name();
                match self.structures {
                    StructureForm::MembersSet => {
                        rendered_structure(name, children, self.render_bound())
                    }
                    _ if union => rendered_structure(name, children, self.render_bound()),
                    _ => rendered_declared_structure(
                        name,
                        &members(name).unwrap_or_else(|| declared_members(schema)),
                        children,
                        self.render_bound(),
                    ),
                }
            }
            // Reached as a struct MEMBER or a map VALUE, so the shape is recovered from the
            // members the structure wrote.
            Some(_) => match self.structures {
                StructureForm::MembersSet => None,
                _ => {
                    let name = children.iter().find_map(|child| child.declared_by.as_deref())?;
                    match members(name).filter(|_| !union) {
                        Some(members) => rendered_declared_structure(
                            name,
                            &members,
                            children,
                            self.render_bound(),
                        ),
                        None => rendered_structure(name, children, self.render_bound()),
                    }
                }
            },
        }
    }
}

/// The members the shape named `name` declares, read off the schema of that shape among the
/// ones the caller handed over ([`DeclaringShapes`]) — `None` when it handed over none of
/// that name, which renders the structure over the members it wrote.
///
/// Shapes are matched by NAME because that is the one identification a structure reached as
/// a member has of itself ([`declaring_shape`] recovers it from the member ids its own
/// members carry).
pub(super) fn declared_members_of(shapes: DeclaringShapes, name: &str) -> Option<Vec<String>> {
    shapes
        .iter()
        .find(|shape| shape.shape_id().shape_name() == name)
        .map(|shape| declared_members(shape))
}

/// The `@pattern` the model declares at the position `schema` names, and whether a clause
/// about that position may quote the value — `None` where the model declares no expression
/// there.
///
/// Read off the position's OWN schema, which is what makes a walk of the built value reach a
/// member of a structure a body nests however deep it sits: the member schema a codec writes a
/// leaf against carries that member's constraints, and a collection member carries its ELEMENT
/// shape's in the wrapper the validating walk reads them from too. The member's own expression
/// is read first, so a collection is only ever read as its elements' — a collection declares no
/// expression of its own.
fn declared_pattern(schema: &Schema) -> Option<(&'static str, bool)> {
    use ::aws_smithy_schema_server::constraints::{ElementConstraintsTrait, PatternTrait};

    let traits = schema.traits()?;
    if let Some(declared) = traits.get(&PatternTrait::TRAIT_ID) {
        let pattern = declared.as_any().downcast_ref::<PatternTrait>()?.regex;
        return Some((pattern, marked_sensitive(schema)));
    }
    let wrapper = traits.get(&ElementConstraintsTrait::TRAIT_ID)?;
    let element = wrapper.as_any().downcast_ref::<ElementConstraintsTrait>()?;
    let declared = element.inner().get(&PatternTrait::TRAIT_ID)?;
    let pattern = declared.as_any().downcast_ref::<PatternTrait>()?.regex;
    // A collection whose member or whose element shape is `@sensitive` holds no value a
    // refusal may echo, the reading the validating walk applies to one too.
    let sensitive = marked_sensitive(schema)
        || element
            .inner()
            .get(&::aws_smithy_schema::traits::SensitiveTrait::TRAIT_ID)
            .is_some();
    Some((pattern, sensitive))
}

impl ShapeSerializer for SubmittedValues {
    fn write_struct(
        &mut self,
        schema: &Schema,
        value: &dyn SerializableStruct,
    ) -> Result<(), SerdeError> {
        if self.done() {
            self.abandoned();
            return Ok(());
        }
        // A struct is the root input (no member name, no segment), a nested struct member
        // (member name -> segment), a list element or a map value (the frame supplies the
        // segment).
        let write_members = |s: &mut dyn ShapeSerializer| value.serialize_members(s);
        match self.begin_child(false) {
            Some(segment) => {
                self.path.push(segment);
                let out = self.walk_children(schema, Frame::Struct, &write_members);
                self.path.pop();
                self.end_child();
                out
            }
            None => self.with_segment(schema, |this| {
                this.walk_children(schema, Frame::Struct, &write_members)
            }),
        }
    }

    fn write_list(
        &mut self,
        schema: &Schema,
        write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.collection(schema, Frame::List { index: 0 }, write_elements)
    }

    fn write_map(
        &mut self,
        schema: &Schema,
        write_entries: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.collection(
            schema,
            Frame::Map {
                expecting_key: true,
                pending_key: None,
            },
            write_entries,
        )
    }

    fn write_boolean(&mut self, schema: &Schema, value: bool) -> Result<(), SerdeError> {
        // A number or a boolean is not the caller's own BYTES (so no leaf is recorded for
        // re-echoing one), but a clause does state it, in the same text the validating
        // walk renders it with.
        self.leaf(schema, None, Some(&value.to_string()));
        Ok(())
    }

    fn write_byte(&mut self, schema: &Schema, value: i8) -> Result<(), SerdeError> {
        self.leaf(schema, None, Some(&value.to_string()));
        Ok(())
    }

    fn write_short(&mut self, schema: &Schema, value: i16) -> Result<(), SerdeError> {
        self.leaf(schema, None, Some(&value.to_string()));
        Ok(())
    }

    fn write_integer(&mut self, schema: &Schema, value: i32) -> Result<(), SerdeError> {
        self.leaf(schema, None, Some(&value.to_string()));
        Ok(())
    }

    fn write_long(&mut self, schema: &Schema, value: i64) -> Result<(), SerdeError> {
        self.leaf(schema, None, Some(&value.to_string()));
        Ok(())
    }

    fn write_float(&mut self, schema: &Schema, value: f32) -> Result<(), SerdeError> {
        // The shortest decimal that round-trips the `f32` is what a clause quotes back, so
        // the service's rendering is handed that number rather than the `f64` the binary
        // value widens into (`0.1f32` widens to `0.10000000149011612`).
        let plain = value.to_string();
        let rendered = self.rendered_float(plain.parse::<f64>().unwrap_or(f64::from(value)), plain);
        self.leaf(schema, None, Some(&rendered));
        Ok(())
    }

    fn write_double(&mut self, schema: &Schema, value: f64) -> Result<(), SerdeError> {
        let rendered = self.rendered_float(value, value.to_string());
        self.leaf(schema, None, Some(&rendered));
        Ok(())
    }

    fn write_big_integer(&mut self, schema: &Schema, value: &BigInteger) -> Result<(), SerdeError> {
        self.leaf(schema, Some(value.as_ref()), Some(value.as_ref()));
        Ok(())
    }

    fn write_big_decimal(&mut self, schema: &Schema, value: &BigDecimal) -> Result<(), SerdeError> {
        self.leaf(schema, Some(value.as_ref()), Some(value.as_ref()));
        Ok(())
    }

    fn write_string(&mut self, schema: &Schema, value: &str) -> Result<(), SerdeError> {
        self.leaf(schema, Some(value), Some(value));
        Ok(())
    }

    fn write_blob(&mut self, schema: &Schema, value: &[u8]) -> Result<(), SerdeError> {
        // The walk renders a blob as its byte count, never its bytes, so there is no
        // caller-submitted text to re-echo here. The clause rendering is the BUFFER the
        // value was read into ([`rendered_blob`]), which states its length and nothing of
        // its content — and it is the ENCLOSING structure's to print: a clause about the
        // blob member itself states no value at all, which is what `ParentOnly` keeps.
        self.leaf_rendered_for_parent(schema, None, Some(&rendered_blob(value.len())));
        Ok(())
    }

    fn write_timestamp(&mut self, schema: &Schema, value: &DateTime) -> Result<(), SerdeError> {
        let rendered = match self.instants {
            Some(instants) => instants(value),
            None => modelled_instant(value),
        };
        self.leaf(schema, None, Some(&rendered));
        Ok(())
    }

    fn write_document(&mut self, schema: &Schema, _value: &Document) -> Result<(), SerdeError> {
        // The walk renders a document as `<document>`, which is a summary rather than the
        // value, so this position has no text rendering.
        self.leaf(schema, None, None);
        Ok(())
    }

    fn write_null(&mut self, _schema: &Schema) -> Result<(), SerdeError> {
        // Deliberately nothing, bug for bug with the walk this one mirrors: the
        // validating serializer's `write_null` also returns without touching the path or
        // the collection frames. A null therefore has the SAME effect on both walks'
        // bookkeeping (including leaving a map frame mid-entry), which is what keeps a
        // leaf's path here identical to the path the violation was reported at. Handling
        // it "better" here than there would spell some paths differently from the
        // violations this module has to match. Either way the outcome is fail-safe: a
        // path that does not match yields no leaf, so the framework's own text stands.
        // Generated `serialize_members` skips an absent member rather than writing null,
        // so this is reached only by a codec that writes one explicitly.
        Ok(())
    }
}
