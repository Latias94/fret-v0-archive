//! Compiler-backed native call sites. These functions are compiled, never invoked by unit tests.

use fret::application::{self, RunFailure, RunOutcome, WindowKey};
use fret::authoring::{ActivateOutcome, ParentElement, column, container, pressable, text};
use fret::style::{LayoutStyle, Length, Px, SizeStyle};
use fret::{IntoElement, View, ViewCx};

pub struct Counter {
    clicks: usize,
}

impl Counter {
    pub const fn new() -> Self {
        Self { clicks: 0 }
    }
}

impl Default for Counter {
    fn default() -> Self {
        Self::new()
    }
}

impl View for Counter {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        column()
            .fill()
            .child(
                text(format!("Count: {}", self.clicks))
                    .test_id(format!("native.count.{}", self.clicks)),
            )
            .child(
                pressable()
                    .layout(LayoutStyle {
                        size: SizeStyle {
                            width: Length::Fill,
                            height: Length::Px(Px(40.0)),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .test_id("native.increment")
                    .on_activate(cx.listener(|view, _, _| {
                        view.clicks += 1;
                        Ok(ActivateOutcome::none())
                    }))
                    .child(text("Increment")),
            )
    }
}

pub fn run_counter() -> Result<RunOutcome, Box<impl std::fmt::Debug>> {
    application::new(|cx| {
        cx.window(WindowKey::new("counter"), Counter::new())
            .title("Fret public Spec counter")
    })
    .run()
    .map_err(Box::new)
}

pub struct Root<const N: u8>;

impl<const N: u8> View for Root<N> {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<N> {
        container().test_id(format!("native.root.{N}"))
    }
}

macro_rules! compile_arity {
    ($name:ident: $($index:literal => $key:literal),+) => {
        pub fn $name() {
            let result = application::new(|cx| (
                $(cx.window(WindowKey::new($key), Root::<$index>),)+
            )).run();
            match result {
                Ok(RunOutcome::Exited) | Ok(RunOutcome::RecoveryRequired(_)) => {},
                Err(RunFailure::RejectedSpec { spec, shutdown, .. }) => {
                    drop((spec, shutdown));
                },
                Err(RunFailure::RejectedWindows { windows, shutdown, .. }) => {
                    drop((windows, shutdown));
                },
                Err(RunFailure::RecoveryRequired { windows, shutdown, .. }) => {
                    drop((windows, shutdown));
                },
                Err(RunFailure::Stopped { shutdown, .. }) => drop(shutdown),
            }
        }
    };
}

compile_arity!(two: 1 => "a", 2 => "b");
compile_arity!(three: 1 => "a", 2 => "b", 3 => "c");
compile_arity!(four: 1 => "a", 2 => "b", 3 => "c", 4 => "d");
compile_arity!(five: 1 => "a", 2 => "b", 3 => "c", 4 => "d", 5 => "e");
compile_arity!(six: 1 => "a", 2 => "b", 3 => "c", 4 => "d", 5 => "e", 6 => "f");
compile_arity!(seven: 1 => "a", 2 => "b", 3 => "c", 4 => "d", 5 => "e", 6 => "f", 7 => "g");
compile_arity!(eight: 1 => "a", 2 => "b", 3 => "c", 4 => "d", 5 => "e", 6 => "f", 7 => "g", 8 => "h");
