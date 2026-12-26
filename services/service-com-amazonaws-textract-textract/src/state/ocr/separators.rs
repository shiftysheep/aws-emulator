// SPDX-License-Identifier: CC0-1.0

//! How one line's marks are SEPARATED into its words and its columns: the measures
//! [`super::separate`] reads a line's own gaps and steps against.
//!
//! A line sets its characters either in one CELL per character or on the ADVANCE each of them
//! takes, and which it does decides what a gap between two of its marks means: see
//! [`Separators`]. The order statistics the rest of the reading takes — the median of a line's
//! marks, of a run's own columns, and the decile a capital height is read off — are the one
//! implementation here ([`quantile`]).

use super::*;

/// The value `share` of the way along `values` in order, or `None` when there are none.
///
/// The ONE order statistic this module takes: the median of a line's marks, of a run's own
/// columns, and the decile a line's capital height is read off ([`glyphs::line_of`]) are all
/// this, so none of them is a second implementation of sorting and indexing.
pub(crate) fn quantile(values: &[f32], share: f32) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    let at = ((sorted.len() - 1) as f32 * share).round() as usize;
    sorted.get(at).copied()
}

/// The median of `values`, or `None` when there are none.
pub(super) fn median_of(values: &[f32]) -> Option<f32> {
    quantile(values, 0.5)
}

/// The median of `values`, or `None` when there are none.
pub(super) fn median(values: impl Iterator<Item = usize>) -> Option<f32> {
    median_of(&values.map(|value| value as f32).collect::<Vec<f32>>())
}

/// What separates two neighbouring marks of one line, in order: nothing, a word space, a
/// column break — so the LESSER of two measures of one separation is the one that reports the
/// narrower of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Separation {
    /// Nothing: they are two marks of one word.
    None,
    /// A word space.
    Word,
    /// A column break — the gap between two cells of a table row.
    Column,
}

/// How one line's marks are separated into words and into columns, measured off THAT
/// line's own marks.
///
/// A word space is a character cell nothing was drawn in, so what identifies one is the
/// cell, and a line is set in one of two ways:
///
/// * MONOSPACED — every mark sits a whole number of cells from the line's first mark
///   ([`Separators::lattice_cell`]). The gaps a letter's own side bearings leave on such a
///   line are a large part of its cell and no narrower than a space's, so what separates
///   two words here is a STEP that skips a cell.
/// * PROPORTIONAL — the marks fit no cell, because each letter advances by its own width.
///   The side bearings are then a small part of the pitch while a space is most of one, so
///   the GAP between two marks separates them: the line's own gaps fall into a cluster of
///   bearings and a cluster of spaces, and the boundary between the two is where the line
///   separates its words ([`Separators::clustered_gap`]). A line that shows no such
///   boundary is separated at a fixed part of its pitch ([`WORD_GAP_PITCH`]), which is
///   what a line of one word needs so that nothing inside it is read as a space; and
///   either way the boundary stands clear of the line's own typical gap by the width of
///   the narrowest space a face sets ([`MIN_SPACE_PITCH`]), since a space is a bearing and
///   a space's own advance where a bearing is the bearing alone. Its
///   FIGURES are the exception, since a proportional face sets those on one advance all the
///   same: they are separated by their STEP past that advance
///   ([`Separators::between_set_on`]).
///
/// Measuring against the line's pitch rather than against an absolute width is what reads
/// text drawn small and text drawn large by the one rule.
#[derive(Debug)]
pub(super) enum Separators {
    /// The line is set on a lattice of this cell, in pixels.
    Monospaced { cell: f32 },
    /// The line's marks fit no cell; its characters are set at this pitch, in pixels, and
    /// a gap of `word` pixels or more separates two of its words.
    Proportional {
        pitch: f32,
        word: f32,
        /// Whether that boundary was read off the line's OWN GAPS, which fell into a cluster
        /// of bearings and a cluster of spaces with a clear step between them
        /// ([`Separators::clustered_gap`]), rather than fixed at a part of its pitch because
        /// they showed no such step.
        clustered: bool,
    },
}

impl Separators {
    /// The separators of the line `glyphs` are the marks of, with the gaps and the steps
    /// between them already taken.
    pub(super) fn of(glyphs: &[GlyphBox], gaps: &[usize], steps: &[usize], median_width: f32) -> Self {
        // The pitch is the line's median step, except where more of its marks stand apart
        // than together (a line of single-letter words): there the median step is a WORD's
        // step rather than a character's, and the median mark plus the median gap is the
        // narrower estimate.
        let median_gap = median(gaps.iter().copied()).unwrap_or(0.0);
        let typical = median_width + median_gap;
        let pitch = median(steps.iter().copied())
            .unwrap_or(typical)
            .min(typical)
            .max(1.0);
        match Self::lattice_cell(glyphs, pitch) {
            Some(cell) => Self::Monospaced { cell },
            None => Self::Proportional {
                pitch,
                word: Self::word_gap(gaps, pitch),
                clustered: Self::clustered_gap(gaps, pitch).is_some(),
            },
        }
    }

    /// The gap this line's OWN GAPS divide its words at, where they fell into a cluster of
    /// bearings and a cluster of spaces with a clear step between them
    /// ([`Separators::clustered_gap`]): `None` for a line whose gaps showed no such step, whose
    /// boundary is a fixed part of its pitch instead.
    ///
    /// A line like that carries its own evidence of what a space of ITS setting measures, which
    /// is what no estimate taken off the letterforms its marks were named as can be: the step
    /// the boundary was read off is the clear space between the widest BEARING of the line and
    /// its narrowest SPACE, both of them this line's own and both measured on the page as it was
    /// rendered, halo and all.
    pub(super) fn clustered_word_gap(&self) -> Option<f32> {
        match *self {
            Self::Proportional {
                word,
                clustered: true,
                ..
            } => Some(word),
            _ => None,
        }
    }

    /// The gap at which a PROPORTIONAL line separates its words: the boundary its own gaps
    /// cluster at ([`clustered_gap`](Self::clustered_gap)), or a fixed part of its pitch where
    /// they show none ([`WORD_GAP_PITCH`]), held clear of the BEARINGS it separates.
    ///
    /// A boundary the line's own gaps CLUSTER at already stands clear of its bearings: the
    /// step it was read off IS the clear space between the widest bearing of the line and its
    /// narrowest space. A FIXED boundary stands clear of nothing, so there it is raised: a
    /// space's gap is a bearing AND a space's own advance, where a bearing is the bearing
    /// alone, so the boundary is never below the typical bearing of this line plus the
    /// narrowest space a face sets ([`MIN_SPACE_PITCH`]). Without that a line whose narrow
    /// letters leave wide bearings — an `l`, an `i`, a point, each inking a sliver of its own
    /// advance — has those bearings read as spaces, which breaks its words in two.
    ///
    /// Which gaps the bearings ARE is what the boundary says, so raising it takes more gaps
    /// into them and the two are settled together: the boundary is raised until it stands
    /// clear of the bearings below it, which is where it stops moving. A fixed few passes
    /// ([`GAP_PASSES`]), since each one takes in more gaps than the last and a line has as
    /// many distinct gaps as it has marks.
    pub(super) fn word_gap(gaps: &[usize], pitch: f32) -> f32 {
        if let Some(clustered) = Self::clustered_gap(gaps, pitch) {
            return clustered;
        }
        let mut word = WORD_GAP_PITCH * pitch;
        for _ in 0..GAP_PASSES {
            let bearings: Vec<f32> = gaps
                .iter()
                .map(|gap| *gap as f32)
                .filter(|gap| *gap < word)
                .collect();
            let Some(typical) = median_of(&bearings) else {
                break;
            };
            let clear = typical + MIN_SPACE_PITCH * pitch;
            if clear <= word {
                break;
            }
            word = clear;
        }
        word
    }

    /// The gap at which a PROPORTIONAL line separates its words, read off the clusters its
    /// own gaps fall into: the bearings inside its words, and the spaces between them.
    ///
    /// The boundary is the lowest STEP in the line's sorted gaps that both stands clear of
    /// the gaps below it by a part of the line's pitch ([`SPACE_CLEAR`]) and leaves a gap of
    /// at least [`MIN_SPACE_PITCH`] of that pitch above it — a space takes a part of a
    /// character cell, while a bearing is the sliver a letter's own shape leaves. Reading the
    /// boundary off the line rather than fixing it is what separates the words of a line set
    /// TIGHT, whose spaces are narrow but still stand clear of its bearings.
    ///
    /// Measured as what the step COVERS rather than as what it multiplies: every gap of a page
    /// rendered small and scaled up, or drawn with soft edges, is measured narrower than it was
    /// set by the halo the ink spreads either side of itself — the same amount off every gap of
    /// the line, which leaves the spaces and the bearings as far apart as they were drawn while
    /// their RATIO falls towards one. A rule that asked a space to be twice a bearing would
    /// read such a line as one word.
    ///
    /// `None` for a line whose gaps show no such boundary, which is what a line of one word
    /// looks like.
    pub(super) fn clustered_gap(gaps: &[usize], pitch: f32) -> Option<f32> {
        let mut sorted: Vec<usize> = gaps.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        sorted
            .windows(2)
            .find(|pair| {
                let (bearing, space) = (pair[0] as f32, pair[1] as f32);
                space - bearing >= SPACE_CLEAR * pitch && space >= MIN_SPACE_PITCH * pitch
            })
            .map(|pair| (pair[0] + pair[1]) as f32 / 2.0)
    }

    /// The cell a line's marks are set in, when they sit on a LATTICE: the cell that leaves
    /// every mark closest to a whole number of cells from the line's first mark, when even
    /// the closest leaves them no further out than [`MAX_LATTICE_DRIFT`].
    ///
    /// `None` for a line whose marks fit no cell — a proportional rendering, where each
    /// letter advances by its own width — and for a line of too few marks
    /// ([`MIN_LATTICE_MARKS`]) for the fit to say anything.
    ///
    /// The marks are placed by their CENTRES, which is where a cell holds them whatever ink
    /// the glyph puts in it, and the cell is searched for around `pitch`, the step most of
    /// the line's marks are a cell apart by.
    ///
    /// Both the distance of each mark from the line's FIRST and the STEP from each mark to
    /// the next have to come out a whole number of cells, because a line set in the width of
    /// its own characters fits a cell by coincidence as often as not: the steps of a short
    /// line of such a face — a wide letter, then a narrow one — can cancel each other out
    /// over the line while no two neighbouring marks stand a cell apart at all.
    pub(super) fn lattice_cell(glyphs: &[GlyphBox], pitch: f32) -> Option<f32> {
        if glyphs.len() < MIN_LATTICE_MARKS || pitch < 2.0 {
            return None;
        }
        let centres: Vec<f32> = glyphs
            .iter()
            .map(|glyph| (glyph.x0 + glyph.x1) as f32 / 2.0)
            .collect();
        let mut best: Option<(f32, f32)> = None;
        for offset in -LATTICE_SEARCH..=LATTICE_SEARCH {
            let cell = pitch * (1.0 + offset as f32 / 64.0);
            let drift = Self::lattice_drift(&centres, cell)
                .max(Self::step_drift(&centres, cell));
            if best.is_none_or(|(lowest, _)| drift < lowest) {
                best = Some((drift, cell));
            }
        }
        best.filter(|(drift, _)| *drift <= MAX_LATTICE_DRIFT)
            .map(|(_, cell)| cell)
    }

    /// How far from a whole number of `cell`s the STEP from each of `centres` to the next
    /// sits, in cells, on average over the line.
    ///
    /// What the drift from the line's first mark cannot see: a step of half a cell followed
    /// by one of one and a half leaves both marks a whole number of cells from the first,
    /// and no face sets its characters that way.
    pub(super) fn step_drift(centres: &[f32], cell: f32) -> f32 {
        let steps: Vec<f32> = centres
            .windows(2)
            .map(|pair| (pair[1] - pair[0]) / cell)
            .collect();
        if steps.is_empty() {
            return 0.0;
        }
        steps
            .iter()
            .map(|cells| (cells - cells.round()).abs())
            .sum::<f32>()
            / steps.len() as f32
    }

    /// How far from a whole number of `cell`s the marks at `centres` sit, in cells, on
    /// average over the line.
    pub(super) fn lattice_drift(centres: &[f32], cell: f32) -> f32 {
        let first = centres.first().copied().unwrap_or_default();
        let total: f32 = centres
            .iter()
            .map(|centre| {
                let cells = (centre - first) / cell;
                (cells - cells.round()).abs()
            })
            .sum();
        total / centres.len() as f32
    }

    /// What separates the mark `before` from the mark `after`, which follows it on the
    /// same line.
    pub(super) fn between(&self, before: &GlyphBox, after: &GlyphBox) -> Separation {
        let (measured, word, column) = match *self {
            Self::Monospaced { cell } => (
                after.cell_step_from(before),
                LATTICE_WORD_CELLS * cell,
                LATTICE_COLUMN_CELLS * cell,
            ),
            Self::Proportional { pitch, word, .. } => (
                after.x0.saturating_sub(before.x1 + 1) as f32,
                word,
                COLUMN_GAP_PITCH * pitch,
            ),
        };
        Self::verdict(measured, word, column)
    }

    /// What separates two marks the line sets on ONE ADVANCE of `advance` pixels, whatever
    /// each of them inks inside it: the step past that advance, rather than the gap their
    /// own shapes leave.
    ///
    /// This is how a line separates its FIGURES. A face sets its figures on a single
    /// advance — tabular figures, so columns of them line up — so a narrow figure leaves
    /// the gap of its own empty cell either side of it, as wide as a space's, while the
    /// step from one figure to the next is the advance whether the figure is a `1` or an
    /// `8`. Measuring the gap there reads a number as several words; measuring the step
    /// past the advance reads a space between two figures only where the line really left
    /// one.
    ///
    /// A MONOSPACED line already measures every separation by the step it skips, so there
    /// is nothing of its own for a figure to be measured by.
    pub(super) fn between_set_on(&self, before: &GlyphBox, after: &GlyphBox, advance: f32) -> Separation {
        match *self {
            Self::Monospaced { .. } => self.between(before, after),
            Self::Proportional { pitch, .. } => Self::verdict(
                after.glyph_step_from(before) - advance,
                FIGURE_SPACE_PITCH * pitch,
                COLUMN_GAP_PITCH * pitch,
            ),
        }
    }

    /// What a separation of `measured` pixels is, against the widths this line separates
    /// its words and its columns at.
    pub(super) fn verdict(measured: f32, word: f32, column: f32) -> Separation {
        if measured >= column {
            Separation::Column
        } else if measured >= word {
            Separation::Word
        } else {
            Separation::None
        }
    }

    /// The character cell this line's left margin is reported in, so a line that starts
    /// half way across the page is laid out half way across its text.
    pub(super) fn cell(&self) -> f32 {
        match *self {
            Self::Monospaced { cell } => cell,
            // A proportional line has no cell; its characters take a pitch each.
            Self::Proportional { pitch, .. } => pitch,
        }
        .max(1.0)
    }
}
