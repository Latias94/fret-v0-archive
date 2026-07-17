from __future__ import annotations

from pathlib import Path
from typing import Any, Callable


MANUAL_UI_TREE_ROOT_WRAPPER_SOURCES = [
    (
        "cjk_conformance_demo.rs",
        [
            "use fret_runtime::{Application, Effect, WindowRequest};",
            "ui: UiTree,",
            "app: &mut Application,",
            "fn cjk_conformance_page<'a, Cx, C>(",
            "Cx: fret_ui::ElementContextAccess<'a>,",
            "theme: fret_ui::ThemeSnapshot,",
            "card: C,",
            ") -> impl fret_ui_kit::IntoUiElement + use<Cx, C>",
            "C: fret_ui_kit::IntoUiElement,",
            ".into_element_in(cx)",
            "ui::children![cx; cjk_conformance_page(cx, theme, card)]",
            "ui::v_flex(move |cx| ui::single(cx, card))",
            "let mut ui: UiTree = UiTree::new();",
            "pub fn build_app() -> Application",
            "let mut app = Application::new();",
        ],
        [
            "cx: &mut fret_ui::ElementContext<'_, App>,",
            "let page = ui::container(|cx| {",
            "ui::v_flex(move |_cx| [card])",
        ],
    ),
    (
        "emoji_conformance_demo.rs",
        [
            "use fret_runtime::{Application, CommandId, Effect, WindowRequest};",
            "ui: UiTree,",
            "app: &mut Application,",
            "fn emoji_conformance_page<'a, Cx, C>(",
            "Cx: fret_ui::ElementContextAccess<'a>,",
            "theme: fret_ui::ThemeSnapshot,",
            "card: C,",
            ") -> impl fret_ui_kit::IntoUiElement + use<Cx, C>",
            "C: fret_ui_kit::IntoUiElement,",
            ".into_element_in(cx)",
            "ui::children![cx; emoji_conformance_page(cx, theme, card)]",
            "ui::v_flex(move |cx| ui::single(cx, card))",
            "let mut ui: UiTree = UiTree::new();",
            "pub fn build_app() -> Application",
            "let mut app = Application::new();",
        ],
        [
            "cx: &mut fret_ui::ElementContext<'_, App>,",
            "let page = ui::container(|cx| {",
            "ui::v_flex(move |_cx| [card])",
        ],
    ),
]

CheckMarkers = Callable[..., None]
ReadSource = Callable[[Path], str]


def check_manual_ui_tree_source_policies(
    failures: list[Any],
    *,
    examples_src: Path,
    read_source: ReadSource,
    check_required_forbidden_markers: CheckMarkers,
) -> None:
    for name, required, forbidden in MANUAL_UI_TREE_ROOT_WRAPPER_SOURCES:
        path = examples_src / name
        check_required_forbidden_markers(
            path,
            read_source(path),
            required=required,
            forbidden=[
                "KernelApp",
                "UiTree<",
                "ElementContextAccess<'a,",
                "IntoUiElement<",
                "Application as App",
                *forbidden,
            ],
            failures=failures,
        )
