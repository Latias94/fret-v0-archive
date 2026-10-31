#[derive(Debug, Clone, Default)]
pub(super) struct EditingState {
    pub(super) text: String,
    pub(super) base_text_revision: u64,
    pub(super) caret: usize,
    pub(super) selection_anchor: usize,
    pub(super) preedit: String,
    pub(super) preedit_cursor: Option<(usize, usize)>,
    pub(super) ime_replace_range: Option<(usize, usize)>,
    pub(super) ime_deduper: crate::text_edit::ime::Deduper,
}

impl EditingState {
    pub(super) fn as_edit_state(&mut self) -> crate::text_edit::state::TextEditState<'_> {
        crate::text_edit::state::TextEditState::new(
            &mut self.text,
            &mut self.caret,
            &mut self.selection_anchor,
            &mut self.preedit,
            &mut self.preedit_cursor,
            &mut self.ime_replace_range,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::EditingState;
    use crate::text_edit::ime::{self, ApplyResult, ImeEditState};
    use fret_core::ImeEvent;
    use fret_runtime::TickId;

    #[test]
    fn editing_a_clone_preserves_original_selection_text_and_composition() {
        let original = EditingState {
            text: "Ae\u{301}中Z".to_string(),
            base_text_revision: 41,
            caret: "Ae\u{301}中".len(),
            selection_anchor: 1,
            preedit: "候補".to_string(),
            preedit_cursor: Some((0, "候補".len())),
            ime_replace_range: Some((1, "Ae\u{301}中".len())),
            ..Default::default()
        };
        let mut candidate = original.clone();

        assert!(candidate.as_edit_state().replace_selection("👩‍💻"));
        assert_eq!(candidate.text, "A👩‍💻Z");
        assert!(candidate.as_edit_state().delete_backward_char());
        assert_eq!(candidate.text, "AZ");
        assert_eq!((candidate.selection_anchor, candidate.caret), (1, 1));
        assert!(candidate.preedit.is_empty());
        assert_eq!(candidate.preedit_cursor, None);
        assert_eq!(candidate.ime_replace_range, None);

        assert_eq!(original.text, "Ae\u{301}中Z");
        assert_eq!(
            (original.selection_anchor, original.caret),
            (1, "Ae\u{301}中".len())
        );
        assert_eq!(original.preedit, "候補");
        assert_eq!(original.preedit_cursor, Some((0, "候補".len())));
        assert_eq!(original.ime_replace_range, Some((1, "Ae\u{301}中".len())));
        assert_eq!(original.base_text_revision, 41);
    }

    #[test]
    fn cloned_ime_history_deduplicates_both_event_orders_in_the_same_tick() {
        let tick = TickId(7);
        let mut original = EditingState::default();
        assert!(original.as_edit_state().replace_selection("é"));
        original.ime_deduper.record_text_input(tick, "é");
        let mut candidate = original.clone();

        let result = ime::apply_event(
            &ImeEvent::Commit("é".to_string()),
            tick,
            false,
            &mut candidate.ime_deduper,
            ImeEditState::new(
                &mut candidate.text,
                &mut candidate.caret,
                &mut candidate.selection_anchor,
                &mut candidate.preedit,
                &mut candidate.preedit_cursor,
                &mut candidate.ime_replace_range,
            ),
        );
        assert_eq!(result, ApplyResult::CommitDuplicate);
        assert_eq!(candidate.text, "é");

        let result = ime::apply_event(
            &ImeEvent::Commit("中".to_string()),
            tick,
            false,
            &mut candidate.ime_deduper,
            ImeEditState::new(
                &mut candidate.text,
                &mut candidate.caret,
                &mut candidate.selection_anchor,
                &mut candidate.preedit,
                &mut candidate.preedit_cursor,
                &mut candidate.ime_replace_range,
            ),
        );
        assert_eq!(result, ApplyResult::CommitApplied);
        assert_eq!(candidate.text, "é中");

        let continuation = candidate.clone();
        assert!(
            continuation
                .ime_deduper
                .ignore_text_input_after_ime_commit(tick, "中")
        );
        assert!(
            !continuation
                .ime_deduper
                .ignore_text_input_after_ime_commit(TickId(8), "中")
        );
        assert!(
            !continuation
                .ime_deduper
                .ignore_text_input_after_ime_commit(tick, "é")
        );
        assert_eq!(original.text, "é");
        assert!(
            !original
                .ime_deduper
                .ignore_text_input_after_ime_commit(tick, "中")
        );
    }
}
