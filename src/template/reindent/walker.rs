//! The second pass: replay the scanner's events against a stack of open
//! constructs and write every line out with the leading whitespace its
//! level calls for.

use std::ops::Range;

use crate::text_position::line_ending;

use super::super::TemplateFormatOptions;
use super::{After, Event, Frame, Kind, Region, RegionKind, Style};

/// A frame on the stack.
#[derive(Debug)]
struct Open {
    frame: Frame,
    /// The line it was opened on.
    line: usize,
    /// The level its closer is written at.
    level: usize,
    /// The level of the lines inside it: the next one, unless it counts
    /// for nothing.
    inner: usize,
    /// For a block with an `else`, what its branches do.
    branches: Branches,
}

/// What the branches of a block that have ended left open.
#[derive(Debug, Default)]
struct Branches {
    /// The elements that each of them left open, or `None` when they
    /// differ or none has ended.
    left_open: Option<Vec<String>>,
    /// Whether one has ended.
    ended: bool,
    /// Whether one of the branches is sure to be taken.
    exhaustive: bool,
}

struct ActiveRegion {
    kind: RegionKind,
    /// The level the opener's closer is written at.
    level: usize,
    opener_line: usize,
    terminator: Option<Range<usize>>,
    /// The leading whitespace every non-blank body line shares, which the
    /// shift replaces.
    common_prefix: usize,
    /// The columns the least indented line of the region is in, which is
    /// how far the region can move to the left.
    least_columns: usize,
    /// The columns the lines of a [`RegionKind::Follow`] region move by,
    /// known once the line it opens on is written.
    shift: isize,
}

pub(super) struct Walker<'a> {
    src: &'a str,
    bytes: &'a [u8],
    options: &'a TemplateFormatOptions,
    style: &'static Style,
    lines: Vec<Range<usize>>,
    out: String,
    stack: Vec<Open>,
    /// The level the line being written is at, or the last one that was
    /// laid out.
    line_level: usize,
    /// How many `?` lines of a ternary the current continuation is deep.
    ternary: usize,
    region: Option<ActiveRegion>,
}

impl<'a> Walker<'a> {
    pub(super) fn new(
        src: &'a str,
        options: &'a TemplateFormatOptions,
        style: &'static Style,
    ) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for end in memchr::memchr_iter(b'\n', src.as_bytes()) {
            lines.push(start..end);
            start = end + 1;
        }
        lines.push(start..src.len());
        Self {
            src,
            bytes: src.as_bytes(),
            options,
            style,
            lines,
            out: String::with_capacity(src.len() + src.len() / 8),
            stack: Vec::new(),
            line_level: 0,
            ternary: 0,
            region: None,
        }
    }

    fn first_non_ws(&self, line: &Range<usize>) -> usize {
        self.bytes[line.clone()]
            .iter()
            .position(|b| !matches!(b, b' ' | b'\t'))
            .map_or(line.end, |at| line.start + at)
    }

    fn is_blank(&self, line: &Range<usize>) -> bool {
        let first = self.first_non_ws(line);
        first == line.end || &self.src[first..line.end] == "\r"
    }

    pub(super) fn walk(mut self, events: &[Event]) -> String {
        let mut next_event = 0;
        for li in 0..self.lines.len() {
            if li > 0 {
                self.out.push('\n');
            }
            let written = self.out.len();
            next_event = self.write_line(li, events, next_event);
            self.settle_shift(li, written);
        }
        self.out
    }

    /// Write line `li`, applying the events on it, the first of which is
    /// `events[next_event]`, and return the index of the one after them.
    fn write_line(&mut self, li: usize, events: &[Event], next_event: usize) -> usize {
        let line = self.lines[li].clone();
        let first = self.first_non_ws(&line);
        let region = self.region.take_if(|region| li > region.opener_line);
        let terminator = region
            .as_ref()
            .and_then(|region| region.terminator.clone())
            .filter(|terminator| line.start <= terminator.start && terminator.start < line.end);
        if let Some(region) = region {
            let Some(terminator) = &terminator else {
                self.emit_region_line(&region, &line, first);
                self.region = Some(region);
                return next_event;
            };
            if terminator.start == first {
                self.emit_terminator_line(&region, &line, first);
            } else {
                self.emit_region_line(&region, &line, first);
            }
        }

        let line_events = events[next_event..]
            .iter()
            .take_while(|event| event.at <= line.end)
            .count();
        let after = next_event + line_events;
        let line_events = &events[next_event..after];

        // The rest of the line a region ends on is ordinary template, whose
        // structure still counts.
        if let Some(terminator) = terminator {
            for event in line_events {
                if event.at >= terminator.start {
                    self.apply(event, li);
                }
            }
            return after;
        }

        if self.is_blank(&line) {
            self.out.push_str(&self.src[first..line.end]);
            for event in line_events {
                self.apply(event, li);
            }
            return after;
        }

        let code_context = matches!(
            self.stack.last().map(|open| &open.frame),
            Some(Frame::Bracket(_) | Frame::Quote)
        );
        let extra = self.continuation(&self.src[first..line.end], code_context);

        self.line_level = self.level();
        let mut rest = line_events;
        if let Some(level) = self.lookahead_level(li, first, &events[after..]) {
            self.line_level = level;
        } else if let Some(event) = line_events.first()
            && event.at == first
        {
            self.line_level = self.apply(event, li);
            rest = &line_events[1..];
        }
        let level = self.line_level + extra;
        for event in rest {
            self.apply(event, li);
        }
        self.emit_indented(level, &line, first);
        after
    }

    // ── Output ──────────────────────────────────────────────────────

    fn emit_indented(&mut self, level: usize, line: &Range<usize>, from: usize) {
        for _ in 0..level {
            self.out.push_str(&self.options.indent);
        }
        self.emit_content(&self.src[from..line.end]);
    }

    fn emit_content(&mut self, content: &str) {
        if self.options.trim_trailing_whitespace {
            let (body, cr) = match content.strip_suffix('\r') {
                Some(body) => (body, "\r"),
                None => (content, ""),
            };
            self.out.push_str(body.trim_end_matches([' ', '\t']));
            self.out.push_str(cr);
        } else {
            self.out.push_str(content);
        }
    }

    fn emit_region_line(&mut self, region: &ActiveRegion, line: &Range<usize>, first: usize) {
        match region.kind {
            RegionKind::Preserve | RegionKind::PreserveBody => {
                self.out.push_str(&self.src[line.clone()])
            }
            _ if self.is_blank(line) => self.out.push_str(&self.src[first..line.end]),
            RegionKind::IndentPreserve => {
                let from = line.start + region.common_prefix.min(first - line.start);
                self.emit_indented(region.level + 1, line, from);
            }
            RegionKind::Follow => {
                let columns = self.columns(&self.src[line.start..first]);
                self.push_columns(columns.saturating_add_signed(region.shift));
                self.emit_content(&self.src[first..line.end]);
            }
        }
    }

    /// Write the line `region` ends on, when its terminator is the first
    /// thing on it.
    fn emit_terminator_line(&mut self, region: &ActiveRegion, line: &Range<usize>, first: usize) {
        match region.kind {
            RegionKind::Preserve | RegionKind::Follow => self.emit_region_line(region, line, first),
            RegionKind::PreserveBody | RegionKind::IndentPreserve => {
                self.emit_indented(region.level, line, first)
            }
        }
    }

    /// The columns that `whitespace`, the start of a line, takes up.
    fn columns(&self, whitespace: &str) -> usize {
        let tab_width = self.options.tab_width.max(1);
        whitespace.bytes().fold(0, |columns, byte| match byte {
            b'\t' => (columns / tab_width + 1) * tab_width,
            _ => columns + 1,
        })
    }

    /// Write whitespace that takes up `columns`, with the character the
    /// template is indented with.
    fn push_columns(&mut self, columns: usize) {
        let mut spaces = columns;
        if self.options.indent.starts_with('\t') {
            let tab_width = self.options.tab_width.max(1);
            self.out
                .extend(std::iter::repeat_n('\t', columns / tab_width));
            spaces = columns % tab_width;
        }
        self.out.extend(std::iter::repeat_n(' ', spaces));
    }

    /// Settle how far the lines of a [`RegionKind::Follow`] region opened
    /// on line `li` move: as far as that line did, which is what stands in
    /// the output from `written` on, unless that would push one of them
    /// off the edge.
    fn settle_shift(&mut self, li: usize, written: usize) {
        let Some(mut region) = self
            .region
            .take_if(|region| region.opener_line == li && region.kind == RegionKind::Follow)
        else {
            return;
        };
        let line = &self.lines[li];
        let before = self.columns(&self.src[line.start..self.first_non_ws(line)]);
        let line = &self.out[written..];
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        let after = self.columns(&line[..indent]);
        region.shift = (after as isize - before as isize).max(-(region.least_columns as isize));
        self.region = Some(region);
    }

    /// Extra levels for a line that continues an expression: each `?` of
    /// a ternary nests one deeper, `:` stays at its `?`, and a `.` that
    /// chains a call or concatenates is one level in.
    fn continuation(&mut self, content: &str, code_context: bool) -> usize {
        if !code_context {
            self.ternary = 0;
            return 0;
        }
        let mut chars = content.chars();
        let first = chars.next();
        let second = chars.next();
        let operator_alone = matches!(second, None | Some(' ' | '\t' | '\r'));
        match first {
            Some('?') if operator_alone => self.ternary += 1,
            Some(':') if operator_alone => {}
            _ => self.ternary = 0,
        }
        if self.ternary > 0 {
            return self.ternary;
        }
        let chains = first == Some('.')
            && second
                .is_none_or(|c| c.is_alphabetic() || matches!(c, ' ' | '\t' | '\r' | '_' | '$'));
        usize::from(chains)
    }

    /// A comment on a line of its own before an `else` or a `case` belongs
    /// to what it introduces, and sits at its level.
    fn lookahead_level(&self, li: usize, first: usize, later: &[Event]) -> Option<usize> {
        let content = self.src[first..self.lines[li].end].trim_end();
        let comment_only = self.style.comments.iter().any(|(open, close)| {
            content.starts_with(open)
                && content.ends_with(close)
                && content.find(close) == Some(content.len() - close.len())
        });
        if !comment_only {
            return None;
        }
        let next_first = self.lines[li + 1..]
            .iter()
            .find(|line| !self.is_blank(line))
            .map(|line| self.first_non_ws(line))?;
        let event = later.iter().find(|event| event.at >= next_first)?;
        if event.at != next_first {
            return None;
        }
        let closed = match event.kind {
            Kind::Else { .. } => self.innermost_block(),
            Kind::Case => self.innermost_case(),
            _ => return None,
        };
        Some(closed.map_or(self.level(), |index| self.stack[index].level))
    }

    // ── Stack ───────────────────────────────────────────────────────

    /// The level of a line that nothing closes on.
    fn level(&self) -> usize {
        self.stack.last().map_or(0, |open| open.inner)
    }

    /// The level that the closer of `frame`, opened on line `li`, is
    /// written at.
    fn closer_level(&self, frame: &Frame, li: usize) -> usize {
        if self.style.one_level_per_line {
            return self.level().min(self.line_level);
        }
        // `<div x-data="{` indents the object's lines one level in from
        // the tag, not two: the bracket takes the tag's level.
        if matches!(frame, Frame::Bracket(_))
            && let Some(tag) = self
                .stack
                .iter()
                .rev()
                .find(|open| open.frame != Frame::Quote)
            && tag.frame == Frame::OpenTag
            && tag.line == li
        {
            return tag.level;
        }
        self.level()
    }

    fn push(&mut self, frame: Frame, counts: bool, level: usize, line: usize) {
        self.stack.push(Open {
            frame,
            line,
            level,
            inner: if counts { level + 1 } else { self.level() },
            branches: Branches::default(),
        });
    }

    /// The index the frames of the innermost block start at.  What was
    /// open before the block is not closed inside it: the closing tag in
    /// `{% if last %}</div>{% endif %}` runs some of the time, so the
    /// lines after the block cannot depend on it.
    fn block_start(&self) -> usize {
        self.stack
            .iter()
            .rposition(|open| matches!(open.frame, Frame::Block | Frame::Case))
            .map_or(0, |index| index + 1)
    }

    /// Close the innermost element called `name`, with whatever was left
    /// open in it.
    fn close_element(&mut self, name: &str) -> usize {
        let start = self.block_start();
        let element = self.stack[start..]
            .iter()
            .rposition(|open| matches!(&open.frame, Frame::Element(n) if n == name));
        match element {
            Some(index) => self.close(start + index),
            None => self.level(),
        }
    }

    /// Close the innermost elements as long as they are among `names`.
    fn close_implied(&mut self, names: &[&str]) -> usize {
        let mut level = self.level();
        while let Some(open) = self.stack.last()
            && matches!(&open.frame, Frame::Element(name) if names.contains(&name.as_str()))
        {
            level = open.level;
            self.stack.pop();
        }
        level
    }

    /// Close the frame at `index` and everything above it, and return the
    /// level its closer is written at.
    fn close(&mut self, index: usize) -> usize {
        let level = self.stack[index].level;
        self.stack.truncate(index);
        level
    }

    /// End the innermost attribute list.  A block opened in it that is
    /// still open outlives it, since its closer comes later.
    fn close_open_tag(&mut self) -> usize {
        let Some(index) = self
            .stack
            .iter()
            .rposition(|open| open.frame == Frame::OpenTag)
        else {
            return self.level();
        };
        let level = self.stack[index].level;
        let above = self.stack.split_off(index);
        self.stack.extend(
            above
                .into_iter()
                .filter(|open| matches!(open.frame, Frame::Block | Frame::Case)),
        );
        level
    }

    fn innermost_block(&self) -> Option<usize> {
        self.stack
            .iter()
            .rposition(|open| open.frame == Frame::Block)
    }

    /// End the branch of the block at `index` that is open, remembering
    /// the elements it leaves open.
    fn end_branch(&mut self, index: usize) {
        let left_open: Vec<String> = self
            .stack
            .drain(index + 1..)
            .filter_map(|open| match open.frame {
                Frame::Element(name) => Some(name),
                _ => None,
            })
            .collect();
        let branches = &mut self.stack[index].branches;
        if !branches.ended {
            branches.left_open = Some(left_open);
        } else if branches.left_open.as_ref() != Some(&left_open) {
            branches.left_open = None;
        }
        branches.ended = true;
    }

    /// End a branch of the innermost block.  Until the next one starts the
    /// block indents nothing, so that a condition written over several
    /// lines is laid out from the block's own level.
    fn split_block(&mut self, exhaustive: bool) -> usize {
        let Some(index) = self.innermost_block() else {
            return self.level();
        };
        self.end_branch(index);
        let block = &mut self.stack[index];
        block.branches.exhaustive = exhaustive;
        block.inner = block.level;
        block.level
    }

    /// Start the next branch of the innermost block.
    fn reopen_block(&mut self) {
        if let Some(index) = self.innermost_block() {
            let block = &mut self.stack[index];
            block.inner = block.level + 1;
        }
    }

    fn close_block(&mut self, li: usize) -> usize {
        let Some(index) = self.innermost_block() else {
            return self.level();
        };
        self.end_branch(index);
        let Some(Open {
            level, branches, ..
        }) = self.stack.pop()
        else {
            return self.level();
        };
        // An element that every branch opens is open from here on, though
        // authors do not indent what is in it.
        if branches.exhaustive {
            for name in branches.left_open.into_iter().flatten() {
                self.push(Frame::Element(name), false, level, li);
            }
        }
        level
    }

    /// The `case` body the top of the stack is inside, if the innermost
    /// block is a `switch` with a case open.
    fn innermost_case(&self) -> Option<usize> {
        self.stack
            .iter()
            .rposition(|open| matches!(open.frame, Frame::Case | Frame::Block))
            .filter(|index| self.stack[*index].frame == Frame::Case)
    }

    /// Close the innermost frame `is_closed` accepts, past the brackets
    /// left open in it.
    fn close_code(&mut self, is_closed: impl Fn(&Frame) -> bool) -> usize {
        for index in (0..self.stack.len()).rev() {
            let frame = &self.stack[index].frame;
            if is_closed(frame) {
                return self.close(index);
            }
            if !matches!(frame, Frame::Bracket(_)) {
                break;
            }
        }
        self.level()
    }

    // ── Events ──────────────────────────────────────────────────────

    /// Apply `event`, found on line `li`, and return the level the line is
    /// written at when the event is the first thing on it.
    fn apply(&mut self, event: &Event, li: usize) -> usize {
        let level = self.level();
        match &event.kind {
            Kind::Open { frame, counts } => {
                let closer = self.closer_level(frame, li);
                self.push(frame.clone(), *counts, closer, li);
                level
            }
            Kind::CloseElement(name) => self.close_element(name),
            Kind::ImpliedEnds(names) => self.close_implied(names),
            Kind::TagEnd { pops, after } => {
                let (level, closer) = if *pops {
                    let level = self.close_open_tag();
                    (level, level)
                } else {
                    (level, self.closer_level(&Frame::OpenTag, li))
                };
                match after {
                    After::Nothing => {}
                    After::Element { name, counts } => {
                        self.push(Frame::Element(name.clone()), *counts, closer, li)
                    }
                    After::Region(region) => self.start_region(region, closer, li),
                }
                level
            }
            Kind::CloseBlock => self.close_block(li),
            Kind::CloseBracket(opener) => {
                self.close_code(|frame| *frame == Frame::Bracket(*opener))
            }
            Kind::CloseQuote => self.close_code(|frame| *frame == Frame::Quote),
            Kind::Break => {
                if self
                    .stack
                    .last()
                    .is_some_and(|open| open.frame == Frame::Case)
                {
                    self.stack.pop();
                }
                level
            }
            Kind::Else { exhaustive } => self.split_block(*exhaustive),
            Kind::Reopen => {
                self.reopen_block();
                level
            }
            Kind::Case => match self.innermost_case() {
                Some(index) => self.close(index),
                None => level,
            },
            Kind::Region(region) => {
                let closer = self.closer_level(&Frame::Block, li);
                self.start_region(region, closer, li);
                level
            }
            Kind::Dead => level,
        }
    }

    fn start_region(&mut self, region: &Region, level: usize, line: usize) {
        let body_end = region
            .terminator
            .as_ref()
            .map_or(self.src.len(), |t| t.start);
        let mut common: Option<&str> = None;
        let mut least_columns: Option<usize> = None;
        for candidate in &self.lines[line + 1..] {
            let first = self.first_non_ws(candidate);
            if first > body_end {
                break;
            }
            if self.is_blank(candidate) {
                continue;
            }
            let leading = &self.src[candidate.start..first];
            let columns = self.columns(leading);
            least_columns = Some(least_columns.map_or(columns, |least| least.min(columns)));
            // The terminator's own line is not part of the body.
            if first == body_end {
                break;
            }
            common = Some(match common {
                None => leading,
                Some(shared) => {
                    let len = shared
                        .bytes()
                        .zip(leading.bytes())
                        .take_while(|(a, b)| a == b)
                        .count();
                    &shared[..len]
                }
            });
        }
        self.region = Some(ActiveRegion {
            kind: region.kind,
            level,
            opener_line: line,
            terminator: region.terminator.clone(),
            common_prefix: common.map_or(0, str::len),
            least_columns: least_columns.unwrap_or(0),
            shift: 0,
        });
    }
}

/// Apply the end-of-file options to the reindented template.
pub(super) fn finish_file(out: &mut String, original: &str, options: &TemplateFormatOptions) {
    if original.is_empty() {
        return;
    }
    let newline = line_ending(original);
    if options.trim_final_newlines {
        let trimmed = out.trim_end_matches(['\n', '\r']).len();
        if trimmed < out.len() {
            out.truncate(trimmed);
            out.push_str(newline);
        }
    }
    if options.insert_final_newline && !out.ends_with('\n') {
        out.push_str(newline);
    }
}
