//! Per-target native keyboard, IME, and window-focus event translation.

use fret_core::{Event, ImeEvent, KeyCode, Modifiers};
use winit::event::{ElementState, Ime, WindowEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};

#[derive(Debug, Default)]
pub(crate) struct NativeTextInputState {
    raw_modifiers: ModifiersState,
    alt_gr_down: bool,
    ime_composing: bool,
}

impl NativeTextInputState {
    /// Translate an event after the caller has admitted the exact live target.
    ///
    /// Returns whether the event was recognized, including events that produce no output.
    pub(crate) fn translate(&mut self, event: &WindowEvent, mut emit: impl FnMut(Event)) -> bool {
        match event {
            WindowEvent::ModifiersChanged(modifiers) => {
                self.raw_modifiers = modifiers.state();
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if matches!(event.logical_key, Key::Named(NamedKey::AltGraph)) {
                    self.alt_gr_down = event.state == ElementState::Pressed;
                }
                // Focus reconciliation must not replay shortcuts or insert text. Synthetic
                // presses only reconcile AltGr, including when it stays held across focus.
                // Releases still reach the UI so it can release previously pressed keys.
                if *is_synthetic && event.state == ElementState::Pressed {
                    return true;
                }

                let modifiers = Modifiers {
                    shift: self.raw_modifiers.shift_key(),
                    // AltGr is distinct from Ctrl+Alt; keep Shift and Meta unchanged.
                    ctrl: self.raw_modifiers.control_key() && !self.alt_gr_down,
                    alt: self.raw_modifiers.alt_key() && !self.alt_gr_down,
                    alt_gr: self.alt_gr_down,
                    meta: self.raw_modifiers.meta_key(),
                };
                let key = match event.physical_key {
                    PhysicalKey::Code(code) => code,
                    PhysicalKey::Unidentified(_) => KeyCode::Unidentified,
                };

                match event.state {
                    ElementState::Pressed => {
                        emit(Event::KeyDown {
                            key,
                            modifiers,
                            repeat: event.repeat,
                        });
                        // Composition owns its text channel. Command-related text suppression
                        // belongs to UI dispatch, after the physical KeyDown has been routed.
                        if !self.ime_composing
                            && let Some(text) = &event.text
                        {
                            let text: String = text.chars().filter(|ch| !ch.is_control()).collect();
                            if !text.is_empty() {
                                emit(Event::TextInput(text));
                            }
                        }
                    }
                    ElementState::Released => emit(Event::KeyUp { key, modifiers }),
                }
            }
            WindowEvent::Ime(ime) => {
                let ime = match ime {
                    Ime::Enabled => ImeEvent::Enabled,
                    Ime::Preedit(text, cursor) => {
                        self.ime_composing = !text.is_empty() || cursor.is_some();
                        // Winit and core both use UTF-8 byte offsets. Preserve even empty
                        // preedit events, including the clear immediately before a commit.
                        ImeEvent::Preedit {
                            text: text.clone(),
                            cursor: *cursor,
                        }
                    }
                    Ime::Commit(text) => {
                        self.ime_composing = false;
                        ImeEvent::Commit(text.clone())
                    }
                    Ime::Disabled => {
                        self.ime_composing = false;
                        ImeEvent::Disabled
                    }
                    Ime::DeleteSurrounding {
                        before_bytes,
                        after_bytes,
                    } => ImeEvent::DeleteSurrounding {
                        before_bytes: *before_bytes,
                        after_bytes: *after_bytes,
                    },
                };
                emit(Event::Ime(ime));
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    *self = Self::default();
                }
                emit(Event::WindowFocusChanged(*focused));
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::KeyEvent;
    use winit::keyboard::{KeyLocation, NativeKeyCode};

    fn key_event(text: Option<&str>) -> KeyEvent {
        KeyEvent {
            physical_key: PhysicalKey::Code(KeyCode::KeyA),
            logical_key: Key::Character("q".into()),
            text: text.map(Into::into),
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: Some("\0".into()),
            key_without_modifiers: Key::Character("a".into()),
        }
    }

    fn keyboard_input(event: KeyEvent, is_synthetic: bool) -> WindowEvent {
        WindowEvent::KeyboardInput {
            device_id: None,
            event,
            is_synthetic,
        }
    }

    fn translate(
        state: &mut NativeTextInputState,
        events: impl IntoIterator<Item = WindowEvent>,
    ) -> Vec<Event> {
        let mut output = Vec::new();
        for event in events {
            assert!(state.translate(&event, |event| output.push(event)));
        }
        output
    }

    #[test]
    fn physical_keys_and_filtered_unicode_text_preserve_repeat_and_release() {
        let mut state = NativeTextInputState::default();
        let text = "\0a\t\u{85}é👩\u{200d}💻e\u{301}\n\u{7f}";
        let committed = "aé👩\u{200d}💻e\u{301}";

        let output = translate(
            &mut state,
            [
                keyboard_input(key_event(Some(text)), false),
                keyboard_input(
                    KeyEvent {
                        repeat: true,
                        ..key_event(Some(text))
                    },
                    false,
                ),
                keyboard_input(
                    KeyEvent {
                        state: ElementState::Released,
                        ..key_event(Some("must not insert"))
                    },
                    false,
                ),
            ],
        );

        assert_eq!(
            output,
            [
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                    repeat: false,
                },
                Event::TextInput(committed.into()),
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                    repeat: true,
                },
                Event::TextInput(committed.into()),
                Event::KeyUp {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                },
            ]
        );
    }

    #[test]
    fn missing_empty_and_control_only_text_do_not_use_logical_key_text() {
        let mut state = NativeTextInputState::default();

        for text in [None, Some(""), Some("\0\t\r\n\u{8}\u{1b}\u{7f}\u{85}")] {
            assert_eq!(
                translate(&mut state, [keyboard_input(key_event(text), false)]),
                [Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }]
            );
        }
    }

    #[test]
    fn unidentified_physical_key_stays_unidentified() {
        let mut state = NativeTextInputState::default();
        let event = KeyEvent {
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Xkb(38)),
            ..key_event(Some("é"))
        };

        assert_eq!(
            translate(&mut state, [keyboard_input(event, false)]),
            [
                Event::KeyDown {
                    key: KeyCode::Unidentified,
                    modifiers: Modifiers::default(),
                    repeat: false,
                },
                Event::TextInput("é".into()),
            ]
        );
    }

    #[test]
    fn alt_graph_masks_ctrl_alt_and_preserves_raw_shift_meta_updates() {
        let mut state = NativeTextInputState::default();
        let alt_graph = KeyEvent {
            physical_key: PhysicalKey::Code(KeyCode::AltRight),
            logical_key: Key::Named(NamedKey::AltGraph),
            location: KeyLocation::Right,
            ..key_event(None)
        };
        let raw = ModifiersState::SHIFT
            | ModifiersState::CONTROL
            | ModifiersState::ALT
            | ModifiersState::META;
        let alt_gr = Modifiers {
            alt_gr: true,
            ..Modifiers::default()
        };
        let shifted_alt_gr = Modifiers {
            shift: true,
            meta: true,
            ..alt_gr
        };
        let released = Modifiers {
            shift: true,
            ctrl: true,
            alt: true,
            meta: true,
            ..Modifiers::default()
        };

        assert_eq!(
            translate(
                &mut state,
                [
                    WindowEvent::ModifiersChanged(
                        (ModifiersState::CONTROL | ModifiersState::ALT).into(),
                    ),
                    keyboard_input(alt_graph.clone(), false),
                    WindowEvent::ModifiersChanged(raw.into()),
                    keyboard_input(key_event(Some("€")), false),
                    keyboard_input(
                        KeyEvent {
                            state: ElementState::Released,
                            ..alt_graph
                        },
                        false,
                    ),
                    keyboard_input(key_event(None), false),
                    WindowEvent::ModifiersChanged(ModifiersState::empty().into()),
                    keyboard_input(key_event(None), false),
                ],
            ),
            [
                Event::KeyDown {
                    key: KeyCode::AltRight,
                    modifiers: alt_gr,
                    repeat: false,
                },
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: shifted_alt_gr,
                    repeat: false,
                },
                Event::TextInput("€".into()),
                Event::KeyUp {
                    key: KeyCode::AltRight,
                    modifiers: released,
                },
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: released,
                    repeat: false,
                },
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                    repeat: false,
                },
            ]
        );
    }

    #[test]
    fn ime_preserves_utf8_offsets_and_empty_preedit_before_commit() {
        let mut state = NativeTextInputState::default();
        let preedit = "你e\u{301}👩\u{200d}💻";

        assert_eq!(
            translate(
                &mut state,
                [
                    WindowEvent::Ime(Ime::Enabled),
                    keyboard_input(key_event(Some("a")), false),
                    WindowEvent::Ime(Ime::Preedit(preedit.into(), Some((3, 6)))),
                    WindowEvent::Ime(Ime::Preedit(preedit.into(), None)),
                    WindowEvent::Ime(Ime::DeleteSurrounding {
                        before_bytes: 3,
                        after_bytes: 4,
                    }),
                    keyboard_input(key_event(Some("duplicate")), false),
                    WindowEvent::Ime(Ime::Preedit(String::new(), None)),
                    WindowEvent::Ime(Ime::Commit(preedit.into())),
                    keyboard_input(key_event(Some("b")), false),
                ],
            ),
            [
                Event::Ime(ImeEvent::Enabled),
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                    repeat: false,
                },
                Event::TextInput("a".into()),
                Event::Ime(ImeEvent::Preedit {
                    text: preedit.into(),
                    cursor: Some((3, 6)),
                }),
                Event::Ime(ImeEvent::Preedit {
                    text: preedit.into(),
                    cursor: None,
                }),
                Event::Ime(ImeEvent::DeleteSurrounding {
                    before_bytes: 3,
                    after_bytes: 4,
                }),
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                    repeat: false,
                },
                Event::Ime(ImeEvent::Preedit {
                    text: String::new(),
                    cursor: None,
                }),
                Event::Ime(ImeEvent::Commit(preedit.into())),
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                    repeat: false,
                },
                Event::TextInput("b".into()),
            ]
        );
    }

    #[test]
    fn cursor_only_preedit_stays_active_until_commit_or_disable() {
        for (end, expected_end) in [
            (Ime::Commit("é".into()), ImeEvent::Commit("é".into())),
            (Ime::Disabled, ImeEvent::Disabled),
        ] {
            let mut state = NativeTextInputState::default();

            assert_eq!(
                translate(
                    &mut state,
                    [
                        WindowEvent::Ime(Ime::Preedit(String::new(), Some((0, 0)))),
                        WindowEvent::Ime(Ime::Enabled),
                        keyboard_input(key_event(Some("duplicate")), false),
                        WindowEvent::Ime(end),
                        keyboard_input(key_event(Some("x")), false),
                    ],
                ),
                [
                    Event::Ime(ImeEvent::Preedit {
                        text: String::new(),
                        cursor: Some((0, 0)),
                    }),
                    Event::Ime(ImeEvent::Enabled),
                    Event::KeyDown {
                        key: KeyCode::KeyA,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    },
                    Event::Ime(expected_end),
                    Event::KeyDown {
                        key: KeyCode::KeyA,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    },
                    Event::TextInput("x".into()),
                ]
            );
        }
    }

    #[test]
    fn blur_clears_modifiers_alt_graph_and_composition() {
        let mut state = NativeTextInputState::default();
        let _ = translate(
            &mut state,
            [
                WindowEvent::ModifiersChanged(
                    (ModifiersState::SHIFT
                        | ModifiersState::CONTROL
                        | ModifiersState::ALT
                        | ModifiersState::META)
                        .into(),
                ),
                keyboard_input(
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::AltRight),
                        logical_key: Key::Named(NamedKey::AltGraph),
                        ..key_event(None)
                    },
                    false,
                ),
                WindowEvent::Ime(Ime::Preedit("composing".into(), None)),
            ],
        );

        assert_eq!(
            translate(
                &mut state,
                [
                    WindowEvent::Focused(false),
                    WindowEvent::Focused(true),
                    keyboard_input(key_event(Some("x")), false),
                ],
            ),
            [
                Event::WindowFocusChanged(false),
                Event::WindowFocusChanged(true),
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: Modifiers::default(),
                    repeat: false,
                },
                Event::TextInput("x".into()),
            ]
        );
    }

    #[test]
    fn synthetic_presses_reconcile_alt_graph_without_replaying_text_or_shortcuts() {
        let mut state = NativeTextInputState::default();
        let raw = ModifiersState::CONTROL | ModifiersState::ALT;
        let modifiers = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::default()
        };
        let alt_gr = Modifiers {
            alt_gr: true,
            ..Modifiers::default()
        };
        let alt_graph = KeyEvent {
            physical_key: PhysicalKey::Code(KeyCode::AltRight),
            logical_key: Key::Named(NamedKey::AltGraph),
            ..key_event(None)
        };

        assert!(
            translate(
                &mut state,
                [
                    WindowEvent::ModifiersChanged(raw.into()),
                    keyboard_input(key_event(Some("ghost text")), true),
                    keyboard_input(alt_graph.clone(), true),
                ],
            )
            .is_empty()
        );
        assert_eq!(
            translate(
                &mut state,
                [
                    keyboard_input(key_event(Some("€")), false),
                    keyboard_input(
                        KeyEvent {
                            state: ElementState::Released,
                            ..key_event(Some("ghost text"))
                        },
                        true,
                    ),
                    keyboard_input(
                        KeyEvent {
                            state: ElementState::Released,
                            ..alt_graph
                        },
                        true,
                    ),
                    keyboard_input(key_event(None), false),
                ],
            ),
            [
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers: alt_gr,
                    repeat: false,
                },
                Event::TextInput("€".into()),
                Event::KeyUp {
                    key: KeyCode::KeyA,
                    modifiers: alt_gr,
                },
                Event::KeyUp {
                    key: KeyCode::AltRight,
                    modifiers,
                },
                Event::KeyDown {
                    key: KeyCode::KeyA,
                    modifiers,
                    repeat: false,
                },
            ]
        );
    }

    #[test]
    fn modifiers_are_recognized_without_output_and_unrelated_events_are_not() {
        let mut state = NativeTextInputState::default();
        let mut output = Vec::new();
        assert!(state.translate(
            &WindowEvent::ModifiersChanged(ModifiersState::SHIFT.into()),
            |event| output.push(event),
        ));

        for event in [
            WindowEvent::CloseRequested,
            WindowEvent::Destroyed,
            WindowEvent::RedrawRequested,
        ] {
            assert!(!state.translate(&event, |event| output.push(event)));
        }
        assert!(output.is_empty());
        assert_eq!(
            translate(&mut state, [keyboard_input(key_event(None), false)]),
            [Event::KeyDown {
                key: KeyCode::KeyA,
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
                repeat: false,
            }]
        );
    }
}
