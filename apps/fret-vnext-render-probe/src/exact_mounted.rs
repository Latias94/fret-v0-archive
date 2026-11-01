//! Exact committed-record scale and explicit diagnostic membership observations.
//! Stable tree-local IDs are association evidence, not physical allocation or no-remount proof.

use std::collections::HashSet;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use fret_core::{Color, NodeId};
use fret_ui::GlobalElementId;
use fret_ui::publication::WindowUiPublicationElements;
use serde::Serialize;

#[cfg(test)]
pub(crate) const SCHEMA_VERSION: u32 = 13;
pub(crate) const WORKLOAD_VERSION: u32 = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Scale {
    unchanged_records: usize,
}

impl Scale {
    pub(crate) fn new(unchanged_records: usize) -> Result<Self> {
        ensure!(
            matches!(unchanged_records, 100 | 1000 | 10000),
            "exact scale must be 100, 1000 or 10000"
        );
        Ok(Self { unchanged_records })
    }

    pub(crate) fn unchanged(self) -> usize {
        self.unchanged_records
    }
    pub(crate) fn rows(self) -> usize {
        (self.unchanged_records - 8) / 4
    }
    pub(crate) fn total(self, panel: bool) -> usize {
        self.unchanged_records + if panel { 2 } else { 0 }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Observation {
    pub publication: String,
    pub actual_frame_records: usize,
    pub requested_unchanged_records: usize,
    pub expected_dirty_records: usize,
    pub actual_dirty_records: Option<usize>,
    pub actual_unchanged_records: Option<usize>,
    pub full_graph_verified: bool,
    pub logical_membership_matches_setup: Option<bool>,
    pub node_ids_match_previous_layout: Option<bool>,
    pub inspection_cpu_us: u64,
    pub inspection_scope: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
struct Member {
    node: NodeId,
    element: GlobalElementId,
    kind: &'static str,
    children: Vec<GlobalElementId>,
    text: Option<String>,
    text_color: Option<Color>,
}

#[derive(Default)]
pub(crate) struct Observer {
    setup_unchanged: Option<Vec<Member>>,
    latest_unchanged: Option<Vec<Member>>,
    latest_scene: Option<u64>,
}

impl Observer {
    /// Validate data captured synchronously after this frame, before subsequent input/redraw.
    /// The caller pairs the returned immutable observation with that exact presented frame.
    pub(crate) fn observe(
        &mut self,
        scale: Scale,
        elements: &WindowUiPublicationElements,
        panel: bool,
        scene: u64,
        local_updates: u64,
    ) -> Result<Observation> {
        let started = Instant::now();
        ensure!(
            elements.record_count() == scale.total(panel),
            "committed total {} differs from exact fixture {}",
            elements.record_count(),
            scale.total(panel)
        );
        let mut observed = Observation {
            publication: format!("{:?}", elements.publication_id()),
            actual_frame_records: elements.record_count(),
            requested_unchanged_records: scale.unchanged(),
            expected_dirty_records: if panel { 2 } else { 0 },
            actual_dirty_records: None,
            actual_unchanged_records: None,
            full_graph_verified: false,
            logical_membership_matches_setup: None,
            node_ids_match_previous_layout: None,
            inspection_cpu_us: 0,
            inspection_scope: "count only; no per-member, physical continuity or live-set proof",
        };
        let Some(inspection) = elements.inspection() else {
            return Ok(observed);
        };
        ensure!(
            inspection.publication_id() == elements.publication_id(),
            "inspection belongs to another publication"
        );
        let root = elements.root();
        let mut pending = vec![root];
        let mut visited = HashSet::new();
        let mut identities = HashSet::new();
        let mut members = Vec::with_capacity(elements.record_count());
        let mut collection = None;
        let mut dirty_root = None;
        while let Some(id) = pending.pop() {
            ensure!(
                visited.insert(id),
                "duplicate attachment or cycle in committed graph"
            );
            let node = inspection
                .node(id)
                .context("committed child edge has no record")?;
            ensure!(
                node.actual_tree_matches(),
                "committed record and actual tree differ"
            );
            ensure!(
                id == root || node.is_attached(),
                "non-scaffold record is not attached"
            );
            ensure!(
                identities.insert(node.element()),
                "duplicate logical identity in committed fixture"
            );
            if node.test_id() == Some("probe.exact-results") {
                ensure!(
                    collection.replace(id).is_none(),
                    "duplicate results collection"
                );
            }
            if node.test_id() == Some("probe.local-update") {
                ensure!(dirty_root.replace(id).is_none(), "duplicate dirty panel");
            }
            let children = node
                .children()
                .iter()
                .map(|child| {
                    inspection
                        .node(*child)
                        .map(|node| node.element())
                        .context("missing child record")
                })
                .collect::<Result<Vec<_>>>()?;
            members.push(Member {
                node: id,
                element: node.element(),
                kind: node.kind(),
                children,
                text: node.text().map(str::to_owned),
                text_color: node.text_color(),
            });
            pending.extend(node.children().iter().rev().copied());
        }
        ensure!(
            visited.len() == elements.record_count(),
            "occupied records are unreachable from the mounted root"
        );
        let collection = inspection
            .node(collection.context("exact collection missing")?)
            .unwrap();
        ensure!(
            collection.kind() == "Flex" && collection.children().len() == scale.rows() + 2,
            "results collection shape differs"
        );
        let expected_color = Color::from_srgb_hex_rgb(if scene.is_multiple_of(2) {
            0x3dbb99
        } else {
            0xf2c36f
        });
        for (index, child) in collection.children().iter().enumerate() {
            let row = inspection.node(*child).context("results child missing")?;
            if index < 2 {
                let text = if index == 0 {
                    "Retained results".into()
                } else {
                    format!("{} result rows", scale.rows())
                };
                ensure!(
                    row.kind() == "Text"
                        && row.children().is_empty()
                        && row.text() == Some(text.as_str())
                        && row.text_color() == Some(expected_color),
                    "fixed results heading differs"
                );
            } else {
                ensure!(
                    row.kind() == "Container" && row.children().len() == 1,
                    "result row wrapper differs"
                );
                let flex = inspection
                    .node(row.children()[0])
                    .context("row Flex missing")?;
                ensure!(
                    flex.kind() == "Flex" && flex.children().len() == 2,
                    "result row body differs"
                );
                for (position, leaf) in flex.children().iter().enumerate() {
                    let node = inspection.node(*leaf).context("row Text missing")?;
                    let expected = if position == 0 {
                        "●".into()
                    } else {
                        format!("Retained row {:05} — scene {}", index - 2, scene)
                    };
                    ensure!(
                        node.kind() == "Text"
                            && node.children().is_empty()
                            && node.text() == Some(expected.as_str())
                            && node.text_color() == Some(expected_color),
                        "committed row text/content/color differs"
                    );
                }
            }
        }
        let mut dirty = HashSet::new();
        if panel {
            let dirty_id = dirty_root.context("LocalPanel missing after setup")?;
            let node = inspection.node(dirty_id).unwrap();
            ensure!(
                node.kind() == "Pressable" && node.children().len() == 1,
                "dirty occurrence shape differs"
            );
            let child = node.children()[0];
            let leaf = inspection.node(child).context("dirty Text missing")?;
            ensure!(
                leaf.kind() == "Text" && leaf.children().is_empty(),
                "dirty occurrence contains an extra wrapper"
            );
            ensure!(
                leaf.text()
                    == Some(
                        format!("Local panel revision {local_updates} / scene {scene}").as_str()
                    )
                    && leaf.text_color() == Some(expected_color),
                "committed LocalPanel value differs"
            );
            dirty.extend([dirty_id, child]);
        } else {
            ensure!(dirty_root.is_none(), "panel exists before setup");
        }
        let unchanged: Vec<_> = members
            .into_iter()
            .filter(|node| !dirty.contains(&node.node))
            .collect();
        ensure!(
            unchanged.len() == scale.unchanged(),
            "entire unchanged complement is not exact N"
        );
        // Verify the fixed shell, including the scaffold, rather than absorbing unexplained nodes.
        let root_node = inspection.node(root).unwrap();
        ensure!(
            root_node.kind() == "Stack" && root_node.children().len() == 1,
            "synthetic Window root shape differs"
        );
        let outer = inspection.node(root_node.children()[0]).unwrap();
        ensure!(
            outer.kind() == "Container" && outer.children().len() == 1,
            "Workbench outer shape differs"
        );
        let column = inspection.node(outer.children()[0]).unwrap();
        ensure!(
            column.kind() == "Flex" && column.children().len() == if panel { 3 } else { 2 },
            "Workbench chrome shape differs"
        );
        let setup = inspection.node(column.children()[0]).unwrap();
        ensure!(
            setup.kind() == "Pressable" && setup.children().len() == 1,
            "setup control differs"
        );
        let title = inspection.node(setup.children()[0]).unwrap();
        ensure!(
            title.kind() == "Text"
                && title.children().is_empty()
                && title.text() == Some(format!("Fret vNext — scene revision {scene}").as_str())
                && title.text_color() == Some(expected_color),
            "committed title differs"
        );
        ensure!(
            *column.children().last().unwrap() == collection.node(),
            "results collection is not the last chrome child"
        );
        if panel {
            ensure!(
                Some(column.children()[1]) == dirty_root,
                "dirty occurrence is not the fixed chrome child"
            );
        }
        observed.actual_dirty_records = Some(dirty.len());
        observed.actual_unchanged_records = Some(unchanged.len());
        if panel {
            if let Some(baseline) = &self.setup_unchanged {
                ensure!(
                    logical_eq(baseline, &unchanged),
                    "unchanged logical membership/topology differs from setup"
                );
                observed.logical_membership_matches_setup = Some(true);
            } else {
                self.setup_unchanged = Some(unchanged.clone());
                observed.logical_membership_matches_setup = Some(true);
            }
            if let Some(previous) = &self.latest_unchanged
                && self.latest_scene == Some(scene)
            {
                ensure!(
                    previous == &unchanged,
                    "unchanged committed members changed without a whole-scene mutation"
                );
                observed.node_ids_match_previous_layout = Some(true);
            }
            self.latest_unchanged = Some(unchanged);
            self.latest_scene = Some(scene);
        }
        observed.full_graph_verified = true;
        observed.inspection_cpu_us = crate::report::micros(started.elapsed());
        observed.inspection_scope = "complete code-free frame/tree projection and fixed-shape/content checks; IDs do not prove no-remount or exclusive owner memory";
        Ok(observed)
    }
}

fn logical_eq(left: &[Member], right: &[Member]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(a, b)| a.element == b.element && a.kind == b.kind && a.children == b.children)
}
