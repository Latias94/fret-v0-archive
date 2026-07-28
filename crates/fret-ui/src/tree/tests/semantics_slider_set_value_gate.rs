use super::*;

use crate::accessibility::{
    AccessibilityActionCapabilities, AccessibilityActionQueryCx, AccessibilityValueKind,
};
use fret_core::{AppWindowId, SemanticsRole, Size};
use fret_runtime::Application;

#[derive(Debug, Clone, Copy)]
struct RangeLikeNoNumeric {
    role: SemanticsRole,
}

impl TestNodeBehavior for RangeLikeNoNumeric {
    fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        cx.available
    }

    fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        cx.set_role(self.role);
        cx.set_value_editable(true);
    }
}

#[derive(Debug, Clone, Copy)]
struct RangeLikeWithNumeric {
    role: SemanticsRole,
    direct_actions: bool,
}

impl TestNodeBehavior for RangeLikeWithNumeric {
    fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        cx.available
    }

    fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        cx.set_role(self.role);
        cx.set_numeric_value(Some(50.0));
        cx.set_numeric_range(Some(0.0), Some(100.0));
        cx.set_numeric_step(Some(1.0));
        cx.set_value_editable(true);
        cx.set_increment_supported(true);
        cx.set_decrement_supported(true);
    }

    fn accessibility_action_capabilities(
        &self,
        _cx: &mut AccessibilityActionQueryCx<'_>,
    ) -> AccessibilityActionCapabilities {
        if !self.direct_actions {
            return AccessibilityActionCapabilities::default();
        }
        AccessibilityActionCapabilities {
            set_value: Some(AccessibilityValueKind::Numeric),
            decrement: true,
            increment: true,
            ..AccessibilityActionCapabilities::default()
        }
    }
}

#[test]
fn range_metadata_does_not_advertise_actions_without_direct_numeric_bindings() {
    let window = AppWindowId::default();
    let mut app = Application::new();

    for role in [
        SemanticsRole::Slider,
        SemanticsRole::SpinButton,
        SemanticsRole::Splitter,
    ] {
        let mut ui: UiTree = UiTree::new();
        ui.set_window(window);

        let root = ui.create_node(TestStack::default());
        let no_numeric = ui.create_node(RangeLikeNoNumeric { role });
        let metadata_only = ui.create_node(RangeLikeWithNumeric {
            role,
            direct_actions: false,
        });
        let direct_numeric = ui.create_node(RangeLikeWithNumeric {
            role,
            direct_actions: true,
        });
        ui.add_child(root, no_numeric);
        ui.add_child(root, metadata_only);
        ui.add_child(root, direct_numeric);
        ui.set_root(root);

        ui.request_semantics_snapshot();
        ui.refresh_semantics_snapshot(&mut app);

        let snap = ui.semantics_snapshot().expect("semantics snapshot");

        let no_numeric_node = snap
            .nodes
            .iter()
            .find(|n| n.id == no_numeric)
            .expect("node");
        assert!(!no_numeric_node.actions.increment);
        assert!(!no_numeric_node.actions.decrement);
        assert!(!no_numeric_node.actions.set_value);

        let metadata_only_node = snap
            .nodes
            .iter()
            .find(|n| n.id == metadata_only)
            .expect("node");
        assert!(!metadata_only_node.actions.increment);
        assert!(!metadata_only_node.actions.decrement);
        assert!(
            !metadata_only_node.actions.set_value,
            "numeric metadata must not imply a direct operation (role={role:?})"
        );

        let direct_numeric_node = snap
            .nodes
            .iter()
            .find(|n| n.id == direct_numeric)
            .expect("node");
        assert!(direct_numeric_node.actions.increment);
        assert!(direct_numeric_node.actions.decrement);
        assert!(direct_numeric_node.actions.set_value);
    }
}
