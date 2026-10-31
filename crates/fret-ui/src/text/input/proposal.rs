use std::borrow::Cow;

use fret_core::{Event, ImeEvent, KeyCode};
use fret_runtime::{TextBoundaryMode, TickId, Utf16Range};

use super::editing::EditingState;
use crate::element::TextInputFilterSpec;
use crate::text_edit::{commands, ime, utf8};

/// A detached candidate, installed only after the owner accepts the edit.
#[derive(Debug)]
pub(super) struct EditProposal {
    pub(super) next: EditingState,
    pub(super) base_changed: bool,
    pub(super) invalidate_layout: bool,
    pub(super) invalidate_paint: bool,
    pub(super) handled: bool,
}

impl EditProposal {
    fn new(previous: &EditingState, mut next: EditingState) -> Self {
        let base_changed = previous.text != next.text;
        next.base_text_revision = if base_changed {
            previous.base_text_revision.wrapping_add(1)
        } else {
            previous.base_text_revision
        };
        let composition_changed = previous.preedit != next.preedit
            || previous.preedit_cursor != next.preedit_cursor
            || previous.ime_replace_range != next.ime_replace_range;
        let selection_changed =
            previous.caret != next.caret || previous.selection_anchor != next.selection_anchor;

        Self {
            next,
            base_changed,
            invalidate_layout: base_changed || composition_changed,
            invalidate_paint: selection_changed || composition_changed,
            handled: false,
        }
    }
}

impl EditingState {
    /// Computes an edit without touching live resources or consuming the source deduper.
    /// The caller checks focus, enabled state, and read-only policy before calling.
    pub(super) fn propose_event(
        &self,
        event: &Event,
        tick: TickId,
        boundary: TextBoundaryMode,
        filter: TextInputFilterSpec,
    ) -> Option<EditProposal> {
        match event {
            Event::TextInput(text) => {
                let mut next = self.clone();
                if next
                    .ime_deduper
                    .ignore_text_input_after_ime_commit(tick, text.as_str())
                {
                    return Some(EditProposal::new(self, next));
                }
                if ime::is_composing(&next.preedit, next.preedit_cursor) {
                    return Some(EditProposal::new(self, next));
                }
                next.ime_deduper.record_text_input(tick, text.as_str());

                let insert = filter.filter_text(text.as_str());
                if insert.is_empty() {
                    return Some(EditProposal::new(self, next));
                }
                let changed = next.as_edit_state().replace_selection(insert.as_ref());
                let mut proposal = EditProposal::new(self, next);
                proposal.invalidate_layout |= changed;
                proposal.handled = true;
                Some(proposal)
            }
            Event::Ime(event) => {
                let mut next = self.clone();
                let result = ime::apply_event_with_commit_filter(
                    event,
                    tick,
                    false,
                    &mut next.ime_deduper,
                    ime::ImeEditState::new(
                        &mut next.text,
                        &mut next.caret,
                        &mut next.selection_anchor,
                        &mut next.preedit,
                        &mut next.preedit_cursor,
                        &mut next.ime_replace_range,
                    ),
                    |text| filter.filter_text(text),
                );
                let mut proposal = EditProposal::new(self, next);
                proposal.invalidate_layout |= result != ime::ApplyResult::Noop;
                // Legacy IME events update state without stopping propagation.
                Some(proposal)
            }
            Event::SetTextSelection { anchor, focus } => {
                let mut next = self.clone();
                let mut anchor = *anchor as usize;
                let mut focus = *focus as usize;
                if ime::is_composing(&next.preedit, next.preedit_cursor) {
                    let caret = utf8::clamp_to_char_boundary(&next.text, next.caret);
                    let preedit_len = next.preedit.len();
                    anchor = ime::display_to_base_index(caret, preedit_len, anchor);
                    focus = ime::display_to_base_index(caret, preedit_len, focus);
                }
                let mut edit = next.as_edit_state();
                edit.clear_ime_composition();
                edit.set_selection_grapheme_clamped(anchor, focus);

                let mut proposal = EditProposal::new(self, next);
                proposal.invalidate_paint = true;
                proposal.handled = true;
                Some(proposal)
            }
            Event::KeyDown { key, modifiers, .. } => {
                if ime::is_composing(&self.preedit, self.preedit_cursor) {
                    if !modifiers.ctrl
                        && !modifiers.alt
                        && !modifiers.meta
                        && matches!(
                            key,
                            KeyCode::Tab
                                | KeyCode::Space
                                | KeyCode::Enter
                                | KeyCode::NumpadEnter
                                | KeyCode::Escape
                                | KeyCode::ArrowUp
                                | KeyCode::ArrowDown
                                | KeyCode::ArrowLeft
                                | KeyCode::ArrowRight
                                | KeyCode::Backspace
                                | KeyCode::Delete
                                | KeyCode::Home
                                | KeyCode::End
                                | KeyCode::PageUp
                                | KeyCode::PageDown
                        )
                    {
                        let mut proposal = EditProposal::new(self, self.clone());
                        proposal.handled = true;
                        return Some(proposal);
                    }
                    return None;
                }

                let word = modifiers.ctrl || modifiers.alt;
                let command = match key {
                    KeyCode::Backspace if word => "text.delete_word_backward",
                    KeyCode::Backspace => "text.delete_backward",
                    KeyCode::Delete if word => "text.delete_word_forward",
                    KeyCode::Delete => "text.delete_forward",
                    KeyCode::ArrowLeft => match (modifiers.shift, word) {
                        (true, true) => "text.select_word_left",
                        (true, false) => "text.select_left",
                        (false, true) => "text.move_word_left",
                        (false, false) => "text.move_left",
                    },
                    KeyCode::ArrowRight => match (modifiers.shift, word) {
                        (true, true) => "text.select_word_right",
                        (true, false) => "text.select_right",
                        (false, true) => "text.move_word_right",
                        (false, false) => "text.move_right",
                    },
                    KeyCode::Home if modifiers.shift => "text.select_home",
                    KeyCode::Home => "text.move_home",
                    KeyCode::End if modifiers.shift => "text.select_end",
                    KeyCode::End => "text.move_end",
                    _ => return None,
                };
                self.propose_command(command, boundary)
            }
            _ => None,
        }
    }

    /// Replaces a range in the composed UTF-16 view, using the platform's single-line policy.
    /// Focus, enabled state, and read-only checks belong to the receiver.
    pub(super) fn propose_platform_replace(
        &self,
        tick: TickId,
        range: Utf16Range,
        text: &str,
        filter: TextInputFilterSpec,
    ) -> Option<EditProposal> {
        let normalized = text.replace(['\r', '\n'], " ");
        let insert = filter.filter_text(&normalized);
        if !normalized.is_empty() && insert.is_empty() {
            return None;
        }

        let composed = if self.preedit.is_empty() {
            Cow::Borrowed(self.text.as_str())
        } else {
            // A malformed composition cannot safely be treated as base-text coordinates.
            Cow::Owned(ime::compose_text_at_caret(
                &self.text,
                self.caret,
                &self.preedit,
            )?)
        };
        let range = range.normalized();
        let (start, end) = fret_core::utf::utf16_range_to_utf8_byte_range(
            &composed,
            range.start as usize,
            range.end as usize,
        );
        let caret = utf8::clamp_to_char_boundary(&self.text, self.caret);
        let start = ime::display_to_base_index(caret, self.preedit.len(), start);
        let end = ime::display_to_base_index(caret, self.preedit.len(), end);

        let mut next = self.clone();
        next.as_edit_state()
            .set_selection_grapheme_clamped(start, end);
        if insert.is_empty() {
            // Empty replacement deletes the range without deduplicating an input payload.
            // With no selection, the platform helper leaves composition intact.
            next.as_edit_state().replace_selection("");
            let mut proposal = EditProposal::new(self, next);
            proposal.handled = true;
            return Some(proposal);
        }

        // This explicit range takes precedence over the composition's saved replacement range.
        next.ime_replace_range = None;
        Some(self.propose_platform_commit(next, tick, text, insert.into_owned()))
    }

    /// Updates the single caret-anchored preedit, or commits/cancels it when unmarked.
    /// As in the platform helper, nonempty `marked` denotes the whole supplied preedit.
    pub(super) fn propose_platform_mark(
        &self,
        tick: TickId,
        range: Utf16Range,
        text: &str,
        marked: Option<Utf16Range>,
        selected: Option<Utf16Range>,
        filter: TextInputFilterSpec,
    ) -> Option<EditProposal> {
        let normalized = text.replace(['\r', '\n'], " ");
        let insert = filter.filter_text(&normalized);
        let composing = ime::is_composing(&self.preedit, self.preedit_cursor);

        if marked.is_none_or(|marked| marked.is_empty()) {
            if !composing {
                return self.propose_platform_replace(tick, range, text, filter);
            }

            let mut next = self.clone();
            if insert.is_empty() && normalized.is_empty() {
                // Unmarking with empty text cancels without deleting the original selection.
                if let Some((start, end)) = next.ime_replace_range.take() {
                    next.selection_anchor = start;
                    next.caret = end;
                }
                next.as_edit_state().clear_ime_composition();
                let mut proposal = EditProposal::new(self, next);
                proposal.handled = true;
                return Some(proposal);
            }

            if !insert.is_empty() {
                let (start, end) = next.ime_replace_range.unwrap_or((next.caret, next.caret));
                next.as_edit_state()
                    .set_selection_grapheme_clamped(start, end);
                next.ime_replace_range = None;
            }
            // A fully filtered commit still ends composition and restores its saved selection.
            return Some(self.propose_platform_commit(next, tick, text, insert.into_owned()));
        }

        if !normalized.is_empty() && insert.is_empty() {
            return None;
        }

        let mut next = self.clone();
        if !composing {
            let range = range.normalized();
            let (start, end) = fret_core::utf::utf16_range_to_utf8_byte_range(
                &next.text,
                range.start as usize,
                range.end as usize,
            );
            next.caret = start;
            next.selection_anchor = start;
            next.ime_replace_range = (start != end).then_some((start, end));
        }
        // An active composition retains its original base range across whole-preedit updates.
        next.preedit = insert.into_owned();
        let preedit_len = next.preedit.len();
        let composed = ime::compose_text_at_caret(&next.text, next.caret, &next.preedit)?;
        next.preedit_cursor = Some(if let Some(selected) = selected {
            let selected = selected.normalized();
            let (start, end) = fret_core::utf::utf16_range_to_utf8_byte_range(
                &composed,
                selected.start as usize,
                selected.end as usize,
            );
            let relative = |index: usize| {
                utf8::clamp_to_char_boundary(
                    &next.preedit,
                    index.saturating_sub(next.caret).min(preedit_len),
                )
            };
            (relative(start), relative(end))
        } else {
            (preedit_len, preedit_len)
        });

        let mut proposal = EditProposal::new(self, next);
        proposal.handled = true;
        Some(proposal)
    }

    /// Proposes clipboard or paste text after the receiver validates its token and policy.
    /// Empty or fully filtered input is a handled noop; active composition is unsupported.
    pub(super) fn propose_insert(
        &self,
        text: &str,
        filter: TextInputFilterSpec,
    ) -> Option<EditProposal> {
        if ime::is_composing(&self.preedit, self.preedit_cursor) {
            return None;
        }
        let mut next = self.clone();
        let outcome = commands::apply_clipboard_text_with_filter(
            &mut next.as_edit_state(),
            commands::ClipboardTextPolicy::SingleLine,
            text,
            |text| filter.filter_text(text),
        );
        let mut proposal = EditProposal::new(self, next);
        proposal.handled = outcome.handled;
        Some(proposal)
    }

    /// Proposes an accessibility SetValue without resetting any live widget resources.
    pub(super) fn propose_set_value(
        &self,
        text: &str,
        filter: TextInputFilterSpec,
    ) -> Option<EditProposal> {
        if ime::is_composing(&self.preedit, self.preedit_cursor) {
            return None;
        }
        let normalized = text.replace(['\r', '\n'], " ");
        let value = filter.filter_text(&normalized);
        if !normalized.is_empty() && value.is_empty() {
            return None;
        }

        let mut next = self.clone();
        if next.text != value.as_ref() {
            next.text = value.into_owned();
            next.caret = next.text.len();
            next.selection_anchor = next.caret;
            next.as_edit_state().clear_ime_composition();
            next.ime_deduper = ime::Deduper::default();
        }
        let mut proposal = EditProposal::new(self, next);
        proposal.handled = true;
        Some(proposal)
    }

    fn propose_platform_commit(
        &self,
        mut next: EditingState,
        tick: TickId,
        text: &str,
        insert: String,
    ) -> EditProposal {
        // Preserve raw input for same-tick deduplication, independently of the accepted payload.
        let result = ime::apply_event_with_commit_filter(
            &ImeEvent::Commit(text.to_string()),
            tick,
            false,
            &mut next.ime_deduper,
            ime::ImeEditState::new(
                &mut next.text,
                &mut next.caret,
                &mut next.selection_anchor,
                &mut next.preedit,
                &mut next.preedit_cursor,
                &mut next.ime_replace_range,
            ),
            |_| Cow::Owned(insert),
        );
        if result == ime::ApplyResult::CommitDuplicate {
            // The preceding TextInput already installed its selection as well as its bytes.
            next.caret = self.caret;
            next.selection_anchor = self.selection_anchor;
        }
        let mut proposal = EditProposal::new(self, next);
        proposal.handled = true;
        proposal
    }

    /// Supports only clear and the existing pure basic commands; clipboard stays outside.
    pub(super) fn propose_command(
        &self,
        command: &str,
        boundary: TextBoundaryMode,
    ) -> Option<EditProposal> {
        if ime::is_composing(&self.preedit, self.preedit_cursor)
            && matches!(
                command,
                "text.move_up" | "text.move_down" | "text.select_up" | "text.select_down"
            )
        {
            let mut proposal = EditProposal::new(self, self.clone());
            proposal.handled = true;
            return Some(proposal);
        }
        let mut next = self.clone();
        if command == "text.clear" {
            next.text.clear();
            next.caret = 0;
            next.selection_anchor = 0;
            next.as_edit_state().clear_ime_composition();
            let mut proposal = EditProposal::new(self, next);
            proposal.handled = true;
            return Some(proposal);
        }

        // Explicit commands cancel preedit before navigation or deletion, as the widget does.
        // An unrecognized command discards this clone, including its composition and deduper.
        let mut edit = next.as_edit_state();
        edit.clear_ime_composition();
        let outcome = commands::apply_basic(&mut edit, command, false, boundary);
        if !outcome.handled {
            return None;
        }
        let delta = commands::singleline_ui_delta(command, outcome);
        let mut proposal = EditProposal::new(self, next);
        proposal.invalidate_layout |= delta.invalidate_layout;
        proposal.invalidate_paint |= delta.invalidate_paint;
        proposal.handled = delta.handled;
        Some(proposal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::{ImeEvent, Modifiers};

    fn propose(state: &EditingState, event: Event, tick: u64) -> EditProposal {
        state
            .propose_event(
                &event,
                TickId(tick),
                TextBoundaryMode::UnicodeWord,
                TextInputFilterSpec::none(),
            )
            .expect("supported pure edit event")
    }

    #[test]
    fn platform_replace_normalizes_reversed_utf16_and_surrogate_ranges() {
        let original = EditingState {
            text: "a😀b".to_string(),
            base_text_revision: 7,
            caret: "a😀b".len(),
            selection_anchor: "a😀b".len(),
            ..Default::default()
        };
        for (range, text, expected) in [
            (Utf16Range::new(3, 1), "é\r\nz", "aé  Zb"),
            (Utf16Range::new(2, 2), "q", "aQb"),
            (Utf16Range::new(3, 1), "", "ab"),
            (Utf16Range::new(u32::MAX, u32::MAX), "q", "a😀bQ"),
        ] {
            let proposal = original
                .propose_platform_replace(TickId(50), range, text, TextInputFilterSpec::uppercase())
                .expect("supported UTF-16 replacement");
            assert_eq!(proposal.next.text, expected);
            assert_eq!(proposal.next.base_text_revision, 8);
            assert!(proposal.base_changed && proposal.invalidate_layout && proposal.handled);
            assert_eq!(proposal.next.selection_anchor, proposal.next.caret);
            assert!(proposal.next.text.is_char_boundary(proposal.next.caret));
        }
        assert_eq!(original.text, "a😀b");
        assert_eq!(original.base_text_revision, 7);
        assert_eq!((original.selection_anchor, original.caret), (6, 6));

        let family = EditingState {
            text: "a👩‍💻b".to_string(),
            ..Default::default()
        };
        let proposal = family
            .propose_platform_replace(
                TickId(51),
                Utf16Range::new(6, 1),
                "X",
                TextInputFilterSpec::none(),
            )
            .unwrap();
        assert_eq!(proposal.next.text, "aXb");
        assert_eq!(
            (proposal.next.selection_anchor, proposal.next.caret),
            (2, 2)
        );
    }

    #[test]
    fn platform_replace_noops_preserve_revision_and_filtered_ranges_are_not_applied() {
        let original = EditingState {
            text: "a😀b".to_string(),
            base_text_revision: u64::MAX,
            caret: "a😀b".len(),
            ..Default::default()
        };
        let same = original
            .propose_platform_replace(
                TickId(52),
                Utf16Range::new(4, 0),
                "a😀b",
                TextInputFilterSpec::none(),
            )
            .unwrap();
        assert_eq!(same.next.text, original.text);
        assert_eq!(same.next.base_text_revision, u64::MAX);
        assert!(!same.base_changed && !same.invalidate_layout);
        assert!(same.invalidate_paint);
        assert_eq!((same.next.selection_anchor, same.next.caret), (6, 6));

        let empty = same
            .next
            .propose_platform_replace(
                TickId(53),
                Utf16Range::new(4, 4),
                "",
                TextInputFilterSpec::none(),
            )
            .unwrap();
        assert!(!empty.base_changed && !empty.invalidate_layout && !empty.invalidate_paint);
        assert_eq!(empty.next.base_text_revision, u64::MAX);
        assert!(
            original
                .propose_platform_replace(
                    TickId(53),
                    Utf16Range::new(0, 4),
                    "abc",
                    TextInputFilterSpec::decimal(),
                )
                .is_none()
        );
        let after_empty_input = propose(&original, Event::TextInput(String::new()), 54);
        let deleted = after_empty_input
            .next
            .propose_platform_replace(
                TickId(54),
                Utf16Range::new(1, 3),
                "",
                TextInputFilterSpec::decimal(),
            )
            .unwrap();
        assert_eq!(deleted.next.text, "ab");
        assert_eq!(deleted.next.base_text_revision, 0);
        assert_eq!((original.selection_anchor, original.caret), (0, 6));
    }

    #[test]
    fn platform_mark_retains_base_range_and_maps_absolute_utf16_selection() {
        let original = EditingState {
            text: "A😀Z".to_string(),
            base_text_revision: 8,
            ..Default::default()
        };
        let first = original
            .propose_platform_mark(
                TickId(55),
                Utf16Range::new(3, 1),
                "候😀",
                Some(Utf16Range::new(4, 1)),
                Some(Utf16Range::new(4, 2)),
                TextInputFilterSpec::none(),
            )
            .unwrap();
        assert_eq!(first.next.text, "A😀Z");
        assert_eq!(first.next.base_text_revision, 8);
        assert_eq!((first.next.selection_anchor, first.next.caret), (1, 1));
        assert_eq!(first.next.ime_replace_range, Some((1, 5)));
        assert_eq!(first.next.preedit, "候😀");
        assert_eq!(first.next.preedit_cursor, Some((3, 7)));
        assert!(!first.base_changed);
        assert!(first.invalidate_layout && first.invalidate_paint && first.handled);

        let updated = first
            .next
            .propose_platform_mark(
                TickId(56),
                Utf16Range::new(u32::MAX, u32::MAX),
                "👩‍💻",
                Some(Utf16Range::new(1, 6)),
                Some(Utf16Range::new(u32::MAX, 0)),
                TextInputFilterSpec::none(),
            )
            .unwrap();
        assert_eq!(updated.next.ime_replace_range, Some((1, 5)));
        assert_eq!(updated.next.preedit_cursor, Some((0, "👩‍💻".len())));
        assert_eq!(updated.next.base_text_revision, 8);
        let committed = updated
            .next
            .propose_platform_mark(
                TickId(57),
                Utf16Range::new(0, 0),
                "é\r\n",
                None,
                None,
                TextInputFilterSpec::none(),
            )
            .unwrap();
        assert_eq!(committed.next.text, "Aé  Z");
        assert_eq!(
            (committed.next.selection_anchor, committed.next.caret),
            (5, 5)
        );
        assert_eq!(committed.next.base_text_revision, 9);
        assert!(committed.base_changed);
        assert_eq!(committed.next.preedit, "");
        assert_eq!(committed.next.preedit_cursor, None);
        assert_eq!(committed.next.ime_replace_range, None);
        assert_eq!(updated.next.text, "A😀Z");
        assert_eq!(updated.next.preedit, "👩‍💻");
        assert_eq!(original.caret, 0);
    }

    #[test]
    fn platform_unmark_cancels_empty_or_filtered_commit_without_deleting_saved_selection() {
        let base = EditingState {
            text: "keep".to_string(),
            base_text_revision: 9,
            caret: 4,
            ..Default::default()
        };
        let original = base
            .propose_platform_mark(
                TickId(57),
                Utf16Range::new(4, 0),
                "1",
                Some(Utf16Range::new(0, 1)),
                None,
                TextInputFilterSpec::decimal(),
            )
            .unwrap()
            .next;
        assert_eq!(original.preedit_cursor, Some((1, 1)));
        assert_eq!(original.ime_replace_range, Some((0, 4)));
        for (text, marked) in [
            ("", None),
            ("abc", None),
            ("abc", Some(Utf16Range::new(1, 1))),
        ] {
            let cancelled = original
                .propose_platform_mark(
                    TickId(58),
                    Utf16Range::new(0, 1),
                    text,
                    marked,
                    None,
                    TextInputFilterSpec::decimal(),
                )
                .unwrap();
            assert_eq!(cancelled.next.text, "keep");
            assert_eq!(cancelled.next.base_text_revision, 9);
            assert_eq!(
                (cancelled.next.selection_anchor, cancelled.next.caret),
                (0, 4)
            );
            assert_eq!(cancelled.next.preedit, "");
            assert_eq!(cancelled.next.preedit_cursor, None);
            assert_eq!(cancelled.next.ime_replace_range, None);
            assert!(!cancelled.base_changed);
            assert!(cancelled.invalidate_layout && cancelled.invalidate_paint);
        }
        assert!(
            original
                .propose_platform_mark(
                    TickId(58),
                    Utf16Range::new(0, 1),
                    "abc",
                    Some(Utf16Range::new(0, 3)),
                    None,
                    TextInputFilterSpec::decimal(),
                )
                .is_none()
        );
        assert!(
            original
                .propose_insert("2", TextInputFilterSpec::decimal())
                .is_none()
        );
        assert!(
            original
                .propose_set_value("2", TextInputFilterSpec::decimal())
                .is_none()
        );
        assert_eq!(original.preedit, "1");
        assert_eq!(original.ime_replace_range, Some((0, 4)));
    }

    #[test]
    fn platform_replace_maps_composed_ranges_without_reusing_the_saved_ime_range() {
        let original = EditingState {
            text: "a😀b".to_string(),
            base_text_revision: 12,
            caret: 1,
            selection_anchor: 1,
            preedit: "候😀".to_string(),
            preedit_cursor: Some((0, 7)),
            ime_replace_range: Some((1, 5)),
            ..Default::default()
        };
        for (range, expected) in [
            (Utf16Range::new(6, 4), "aQb"),
            (Utf16Range::new(4, 1), "aQ😀b"),
        ] {
            let replaced = original
                .propose_platform_replace(TickId(59), range, "Q", TextInputFilterSpec::none())
                .unwrap();
            assert_eq!(replaced.next.text, expected);
            assert_eq!(replaced.next.base_text_revision, 13);
            assert_eq!(replaced.next.preedit, "");
            assert_eq!(replaced.next.ime_replace_range, None);
        }
        let empty = original
            .propose_platform_replace(
                TickId(59),
                Utf16Range::new(4, 1),
                "",
                TextInputFilterSpec::none(),
            )
            .unwrap();
        assert_eq!(empty.next.preedit, "候😀");
        assert_eq!(empty.next.ime_replace_range, Some((1, 5)));
        assert!(!empty.base_changed && !empty.invalidate_layout && !empty.invalidate_paint);

        let malformed = EditingState {
            caret: 2,
            ..original.clone()
        };
        assert!(
            malformed
                .propose_platform_replace(
                    TickId(59),
                    Utf16Range::new(0, 1),
                    "Q",
                    TextInputFilterSpec::none(),
                )
                .is_none()
        );
        assert!(
            malformed
                .propose_platform_mark(
                    TickId(59),
                    Utf16Range::new(0, 1),
                    "Q",
                    Some(Utf16Range::new(0, 1)),
                    None,
                    TextInputFilterSpec::none(),
                )
                .is_none()
        );
    }

    #[test]
    fn platform_commits_deduplicate_with_text_input_before_normalization_and_filtering() {
        let raw = "a\r\n1";
        for platform_first in [false, true] {
            for marked_commit in [false, true] {
                let original = EditingState::default();
                let platform = |state: &EditingState| {
                    if marked_commit {
                        state.propose_platform_mark(
                            TickId(60),
                            Utf16Range::new(0, 0),
                            raw,
                            None,
                            None,
                            TextInputFilterSpec::decimal(),
                        )
                    } else {
                        state.propose_platform_replace(
                            TickId(60),
                            Utf16Range::new(0, 0),
                            raw,
                            TextInputFilterSpec::decimal(),
                        )
                    }
                    .unwrap()
                };
                let typed = |state: &EditingState| {
                    state
                        .propose_event(
                            &Event::TextInput(raw.to_string()),
                            TickId(60),
                            TextBoundaryMode::UnicodeWord,
                            TextInputFilterSpec::decimal(),
                        )
                        .unwrap()
                };
                let first = if platform_first {
                    platform(&original)
                } else {
                    typed(&original)
                };
                assert_eq!(first.next.text, "1");
                assert_eq!(first.next.base_text_revision, 1);
                let duplicate = if platform_first {
                    typed(&first.next)
                } else {
                    platform(&first.next)
                };
                assert_eq!(duplicate.next.text, "1");
                assert_eq!(duplicate.next.base_text_revision, 1);
                assert_eq!(
                    (duplicate.next.selection_anchor, duplicate.next.caret),
                    (1, 1)
                );
                assert!(
                    !duplicate.base_changed
                        && !duplicate.invalidate_layout
                        && !duplicate.invalidate_paint
                );
                drop(first);
                drop(duplicate);
                let after_rejection = typed(&original);
                assert_eq!(after_rejection.next.text, "1");
                assert_eq!(after_rejection.next.base_text_revision, 1);
                assert_eq!(original.text, "");
            }
        }
    }

    #[test]
    fn platform_composition_commit_records_raw_history_and_same_bytes_do_not_advance() {
        let original = EditingState {
            text: "1".to_string(),
            base_text_revision: 15,
            preedit: "2".to_string(),
            preedit_cursor: Some((1, 1)),
            ime_replace_range: Some((0, 1)),
            ..Default::default()
        };
        let committed = original
            .propose_platform_mark(
                TickId(61),
                Utf16Range::new(0, 1),
                "a1",
                None,
                None,
                TextInputFilterSpec::decimal(),
            )
            .unwrap();
        assert_eq!(committed.next.text, "1");
        assert_eq!(committed.next.base_text_revision, 15);
        assert!(!committed.base_changed);
        assert!(committed.invalidate_layout);
        let duplicate = propose(&committed.next, Event::TextInput("a1".to_string()), 61);
        assert_eq!(duplicate.next.text, "1");
        assert_eq!(duplicate.next.base_text_revision, 15);
        let later = propose(&duplicate.next, Event::TextInput("a1".to_string()), 62);
        assert_eq!(later.next.text, "1a1");
        assert_eq!(later.next.base_text_revision, 16);
        assert_eq!(original.preedit, "2");
    }

    #[test]
    fn paste_uses_single_line_filtering_and_empty_payloads_preserve_selection() {
        let original = EditingState {
            text: "keep".to_string(),
            base_text_revision: 20,
            caret: 4,
            ..Default::default()
        };
        for text in ["", "abc"] {
            let noop = original
                .propose_insert(text, TextInputFilterSpec::decimal())
                .unwrap();
            assert_eq!(noop.next.text, "keep");
            assert_eq!((noop.next.selection_anchor, noop.next.caret), (0, 4));
            assert_eq!(noop.next.base_text_revision, 20);
            assert!(noop.handled);
            assert!(!noop.base_changed && !noop.invalidate_layout && !noop.invalidate_paint);
        }
        let normalized = original
            .propose_insert("a\r\nb", TextInputFilterSpec::uppercase())
            .unwrap();
        assert_eq!(normalized.next.text, "A  B");
        assert_eq!(normalized.next.base_text_revision, 21);
        let filtered = original
            .propose_insert("a1\r\nb2", TextInputFilterSpec::decimal())
            .unwrap();
        assert_eq!(filtered.next.text, "12");
        assert_eq!(
            (filtered.next.selection_anchor, filtered.next.caret),
            (2, 2)
        );
        assert_eq!(filtered.next.base_text_revision, 21);
        let same = original
            .propose_insert("keep", TextInputFilterSpec::none())
            .unwrap();
        assert_eq!(same.next.text, "keep");
        assert_eq!(same.next.base_text_revision, 20);
        assert!(!same.base_changed && !same.invalidate_layout);
        assert!(same.invalidate_paint);
        assert_eq!((original.selection_anchor, original.caret), (0, 4));
    }

    #[test]
    fn set_value_normalizes_and_resets_only_changed_candidate_history() {
        let mut original = EditingState {
            text: "AB".to_string(),
            base_text_revision: 22,
            caret: 1,
            ..Default::default()
        };
        original.ime_deduper.record_text_input(TickId(63), "7");
        let filter = TextInputFilterSpec::uppercase().with_no_blank();
        let same = original.propose_set_value("a\r\nb", filter).unwrap();
        assert_eq!(same.next.text, "AB");
        assert_eq!((same.next.selection_anchor, same.next.caret), (0, 1));
        assert_eq!(same.next.base_text_revision, 22);
        assert!(!same.base_changed && !same.invalidate_layout && !same.invalidate_paint);
        let still_duplicate = propose(
            &same.next,
            Event::Ime(ImeEvent::Commit("7".to_string())),
            63,
        );
        assert_eq!(still_duplicate.next.text, "AB");
        assert!(!still_duplicate.base_changed);

        let changed = original.propose_set_value("c\rd\t", filter).unwrap();
        assert_eq!(changed.next.text, "CD");
        assert_eq!((changed.next.selection_anchor, changed.next.caret), (2, 2));
        assert_eq!(changed.next.base_text_revision, 23);
        assert!(changed.base_changed && changed.invalidate_layout && changed.handled);
        let new_history = propose(
            &changed.next,
            Event::Ime(ImeEvent::Commit("7".to_string())),
            63,
        );
        assert_eq!(new_history.next.text, "CD7");
        assert_eq!(new_history.next.base_text_revision, 24);
        assert!(
            original
                .propose_set_value("abc", TextInputFilterSpec::decimal())
                .is_none()
        );
        let cleared = original
            .propose_set_value("", TextInputFilterSpec::decimal())
            .unwrap();
        assert_eq!(cleared.next.text, "");
        assert_eq!((cleared.next.selection_anchor, cleared.next.caret), (0, 0));
        assert_eq!(cleared.next.base_text_revision, 23);
        let untouched_history =
            propose(&original, Event::Ime(ImeEvent::Commit("7".to_string())), 63);
        assert_eq!(untouched_history.next.text, "AB");
        assert_eq!((original.selection_anchor, original.caret), (0, 1));
    }

    #[test]
    fn accepted_edits_advance_while_rejected_candidates_preserve_text_and_deduper() {
        let original = EditingState {
            text: "a".to_string(),
            base_text_revision: u64::MAX,
            caret: 1,
            selection_anchor: 1,
            ..Default::default()
        };
        let rejected = propose(&original, Event::TextInput("X".to_string()), 1);
        assert_eq!(rejected.next.text, "aX");
        assert_eq!(rejected.next.base_text_revision, 0);
        assert!(rejected.base_changed);
        assert_eq!(original.text, "a");
        assert_eq!(original.base_text_revision, u64::MAX);
        assert_eq!((original.selection_anchor, original.caret), (1, 1));
        drop(rejected);

        let accepted = propose(&original, Event::Ime(ImeEvent::Commit("X".to_string())), 1);
        assert_eq!(accepted.next.text, "aX");
        assert_eq!(accepted.next.base_text_revision, 0);
        let rejected = propose(
            &accepted.next,
            Event::Ime(ImeEvent::Commit("Y".to_string())),
            2,
        );
        assert_eq!(rejected.next.text, "aXY");
        drop(rejected);

        let accepted = propose(&accepted.next, Event::TextInput("Y".to_string()), 2);
        assert_eq!(accepted.next.text, "aXY");
        assert_eq!(accepted.next.base_text_revision, 1);
        let selected = propose(
            &accepted.next,
            Event::SetTextSelection {
                anchor: 0,
                focus: 3,
            },
            3,
        );
        let empty = propose(&selected.next, Event::TextInput(String::new()), 3);
        assert_eq!(empty.next.text, "aXY");
        assert_eq!((empty.next.selection_anchor, empty.next.caret), (0, 3));
        assert_eq!(empty.next.base_text_revision, 1);
        assert!(!empty.base_changed);
        assert!(!empty.invalidate_layout);
        assert!(!empty.invalidate_paint);
        let same = propose(&selected.next, Event::TextInput("aXY".to_string()), 3);
        assert_eq!(same.next.text, "aXY");
        assert_eq!(same.next.base_text_revision, 1);
        assert_eq!((same.next.selection_anchor, same.next.caret), (3, 3));
        assert!(!same.base_changed);
        let cleared = same
            .next
            .propose_command("text.clear", TextBoundaryMode::UnicodeWord)
            .expect("pure clear");
        assert_eq!(cleared.next.text, "");
        assert_eq!(cleared.next.base_text_revision, 2);
        assert!(cleared.base_changed);
        let empty_commit = propose(
            &cleared.next,
            Event::Ime(ImeEvent::Commit(String::new())),
            4,
        );
        assert_eq!(empty_commit.next.text, "");
        assert_eq!(empty_commit.next.base_text_revision, 2);
        assert!(!empty_commit.base_changed);
        let cleared_again = cleared
            .next
            .propose_command("text.clear", TextBoundaryMode::UnicodeWord)
            .expect("empty clear");
        assert_eq!(cleared_again.next.text, "");
        assert_eq!(cleared_again.next.base_text_revision, 2);
        assert!(!cleared_again.base_changed);
        assert!(!cleared_again.invalidate_layout);
        assert!(!cleared_again.invalidate_paint);
    }

    #[test]
    fn display_selection_maps_to_graphemes_before_replacing_an_emoji() {
        let original = EditingState {
            text: "a😀".to_string(),
            base_text_revision: 7,
            caret: 1,
            selection_anchor: 1,
            ..Default::default()
        };
        let composing = propose(
            &original,
            Event::Ime(ImeEvent::Preedit {
                text: "候".to_string(),
                cursor: Some((0, 3)),
            }),
            10,
        );
        let selected = propose(
            &composing.next,
            Event::SetTextSelection {
                anchor: 5,
                focus: 99,
            },
            11,
        );
        assert_eq!(selected.next.text, "a😀");
        assert_eq!(
            (selected.next.selection_anchor, selected.next.caret),
            (1, 5)
        );
        assert_eq!(selected.next.preedit, "");
        assert_eq!(selected.next.preedit_cursor, None);
        assert_eq!(selected.next.ime_replace_range, None);
        assert!(!selected.base_changed);
        assert!(selected.invalidate_layout);
        assert!(selected.invalidate_paint);
        assert_eq!(composing.next.preedit, "候");

        let replaced = propose(&selected.next, Event::TextInput("é".to_string()), 12);
        assert_eq!(replaced.next.text, "aé");
        assert_eq!(
            (replaced.next.selection_anchor, replaced.next.caret),
            (3, 3)
        );
        assert_eq!(replaced.next.base_text_revision, 8);
        assert!(replaced.base_changed);
        assert_eq!(original.text, "a😀");
    }

    #[test]
    fn preedit_spans_frames_until_commit_cancel_or_an_explicit_command() {
        let original = EditingState {
            text: "ab".to_string(),
            base_text_revision: 4,
            caret: 1,
            selection_anchor: 0,
            ..Default::default()
        };
        let first = propose(
            &original,
            Event::Ime(ImeEvent::Preedit {
                text: "n".to_string(),
                cursor: Some((0, 1)),
            }),
            20,
        );
        let text_input = propose(&first.next, Event::TextInput("ni".to_string()), 21);
        assert_eq!(text_input.next.text, "ab");
        assert_eq!(text_input.next.preedit, "n");
        assert_eq!(text_input.next.ime_replace_range, Some((0, 1)));
        assert!(!text_input.base_changed);
        assert!(!text_input.invalidate_layout);
        assert!(!text_input.invalidate_paint);
        let updated = propose(
            &text_input.next,
            Event::Ime(ImeEvent::Preedit {
                text: "你".to_string(),
                cursor: Some((0, 3)),
            }),
            22,
        );
        assert_eq!(updated.next.text, "ab");
        assert_eq!(updated.next.base_text_revision, 4);
        assert_eq!(updated.next.ime_replace_range, Some((0, 1)));
        for key in [KeyCode::Tab, KeyCode::ArrowLeft, KeyCode::Backspace] {
            let reserved = propose(
                &updated.next,
                Event::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                },
                22,
            );
            assert!(reserved.handled);
            assert!(!reserved.base_changed);
            assert!(!reserved.invalidate_layout);
            assert!(!reserved.invalidate_paint);
            assert_eq!(reserved.next.text, "ab");
            assert_eq!(reserved.next.preedit, "你");
            assert_eq!(reserved.next.preedit_cursor, Some((0, 3)));
            assert_eq!(reserved.next.ime_replace_range, Some((0, 1)));
        }

        let committed = propose(
            &updated.next,
            Event::Ime(ImeEvent::Commit("你".to_string())),
            23,
        );
        assert_eq!(committed.next.text, "你b");
        assert_eq!(
            (committed.next.selection_anchor, committed.next.caret),
            (3, 3)
        );
        assert_eq!(committed.next.base_text_revision, 5);
        assert_eq!(committed.next.preedit, "");
        assert_eq!(committed.next.ime_replace_range, None);
        assert!(committed.base_changed);
        let deleted = propose(
            &committed.next,
            Event::Ime(ImeEvent::DeleteSurrounding {
                before_bytes: 1,
                after_bytes: 0,
            }),
            24,
        );
        assert_eq!(deleted.next.text, "b");
        assert_eq!((deleted.next.selection_anchor, deleted.next.caret), (0, 0));
        assert_eq!(deleted.next.base_text_revision, 6);
        assert!(deleted.base_changed);

        let cancelled = propose(&updated.next, Event::Ime(ImeEvent::Disabled), 25);
        assert_eq!(cancelled.next.text, "ab");
        assert_eq!(cancelled.next.base_text_revision, 4);
        assert_eq!(cancelled.next.preedit, "");
        assert_eq!(cancelled.next.preedit_cursor, None);
        assert_eq!(cancelled.next.ime_replace_range, None);
        assert!(!cancelled.base_changed);
        assert!(cancelled.invalidate_layout);
        let moved = updated
            .next
            .propose_command("text.move_end", TextBoundaryMode::UnicodeWord)
            .expect("basic navigation");
        assert_eq!(moved.next.text, "ab");
        assert_eq!((moved.next.selection_anchor, moved.next.caret), (2, 2));
        assert_eq!(moved.next.preedit, "");
        assert!(!moved.base_changed);
        assert!(moved.invalidate_layout);
        assert!(moved.invalidate_paint);
        let same = propose(&original, Event::Ime(ImeEvent::Commit("a".to_string())), 26);
        assert_eq!(same.next.text, "ab");
        assert_eq!(same.next.base_text_revision, 4);
        assert!(!same.base_changed);
        assert_eq!((same.next.selection_anchor, same.next.caret), (1, 1));
    }

    #[test]
    fn same_tick_ime_and_text_input_deduplicate_in_both_orders_before_filtering() {
        for events in [
            [
                Event::TextInput("a1".to_string()),
                Event::Ime(ImeEvent::Commit("a1".to_string())),
            ],
            [
                Event::Ime(ImeEvent::Commit("a1".to_string())),
                Event::TextInput("a1".to_string()),
            ],
        ] {
            let original = EditingState::default();
            let first = original
                .propose_event(
                    &events[0],
                    TickId(30),
                    TextBoundaryMode::UnicodeWord,
                    TextInputFilterSpec::decimal(),
                )
                .expect("first input");
            assert_eq!(first.next.text, "1");
            assert_eq!(first.next.base_text_revision, 1);
            assert!(first.base_changed);
            let duplicate = first
                .next
                .propose_event(
                    &events[1],
                    TickId(30),
                    TextBoundaryMode::UnicodeWord,
                    TextInputFilterSpec::decimal(),
                )
                .expect("duplicate input");
            assert_eq!(duplicate.next.text, "1");
            assert_eq!(duplicate.next.base_text_revision, 1);
            assert!(!duplicate.base_changed);
            let later = duplicate
                .next
                .propose_event(
                    &Event::TextInput("a1".to_string()),
                    TickId(31),
                    TextBoundaryMode::UnicodeWord,
                    TextInputFilterSpec::decimal(),
                )
                .expect("next tick input");
            assert_eq!(later.next.text, "11");
            assert_eq!(later.next.base_text_revision, 2);
            assert!(later.base_changed);
        }
    }

    #[test]
    fn unsupported_commands_and_clipboard_events_preserve_composition_and_history() {
        let mut original = EditingState {
            text: "keep".to_string(),
            base_text_revision: 9,
            preedit: "候".to_string(),
            preedit_cursor: Some((0, 3)),
            ime_replace_range: Some((0, 4)),
            ..Default::default()
        };
        original.ime_deduper.record_text_input(TickId(40), "keep");
        for command in ["unknown", "edit.copy", "edit.cut", "edit.paste"] {
            assert!(
                original
                    .propose_command(command, TextBoundaryMode::UnicodeWord)
                    .is_none()
            );
        }
        let vertical = original
            .propose_command("text.move_up", TextBoundaryMode::UnicodeWord)
            .unwrap();
        assert!(vertical.handled);
        assert!(
            !vertical.base_changed && !vertical.invalidate_layout && !vertical.invalidate_paint
        );
        assert_eq!(vertical.next.preedit, "候");
        for event in [
            Event::ClipboardReadText {
                token: fret_runtime::ClipboardToken(7),
                text: "other".to_string(),
            },
            Event::KeyUp {
                key: KeyCode::Tab,
                modifiers: Modifiers::default(),
            },
            Event::KeyDown {
                key: KeyCode::ArrowLeft,
                modifiers: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
                repeat: false,
            },
        ] {
            assert!(
                original
                    .propose_event(
                        &event,
                        TickId(40),
                        TextBoundaryMode::UnicodeWord,
                        TextInputFilterSpec::none(),
                    )
                    .is_none()
            );
        }
        assert_eq!(original.text, "keep");
        assert_eq!(original.base_text_revision, 9);
        assert_eq!((original.selection_anchor, original.caret), (0, 0));
        assert_eq!(original.preedit, "候");
        assert_eq!(original.preedit_cursor, Some((0, 3)));
        assert_eq!(original.ime_replace_range, Some((0, 4)));
        let duplicate = propose(
            &original,
            Event::Ime(ImeEvent::Commit("keep".to_string())),
            40,
        );
        assert_eq!(duplicate.next.text, "keep");
        assert_eq!(duplicate.next.base_text_revision, 9);
        assert_eq!(duplicate.next.preedit, "");
        assert!(!duplicate.base_changed);
    }
}
