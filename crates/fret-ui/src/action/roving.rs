use std::sync::Arc;

use fret_core::{Axis, KeyCode, Modifiers};

use super::ActionCx;
use super::input_hooks::OnKeyDown;

#[derive(Debug, Clone)]
pub struct RovingTypeaheadCx {
    pub input: char,
    pub current: Option<usize>,
    pub len: usize,
    pub disabled: Arc<[bool]>,
    pub wrap: bool,
    pub tick: u64,
}

pub type OnRovingActiveChange = Arc<dyn for<'a> Fn(&mut ActionCx<'a>, usize) + 'static>;

pub type OnRovingTypeahead =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, RovingTypeaheadCx) -> Option<usize> + 'static>;

#[derive(Debug, Clone)]
pub struct RovingNavigateCx {
    pub key: KeyCode,
    pub modifiers: Modifiers,
    pub repeat: bool,
    pub axis: Axis,
    pub current: Option<usize>,
    pub len: usize,
    pub disabled: Arc<[bool]>,
    pub wrap: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RovingNavigateResult {
    NotHandled,
    Handled { target: Option<usize> },
}

pub type OnRovingNavigate =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, RovingNavigateCx) -> RovingNavigateResult + 'static>;

#[derive(Default)]
pub(crate) struct RovingActionHooks {
    pub on_active_change: Option<OnRovingActiveChange>,
    pub on_typeahead: Option<OnRovingTypeahead>,
    pub on_navigate: Option<OnRovingNavigate>,
    pub on_key_down: Vec<OnKeyDown>,
}
