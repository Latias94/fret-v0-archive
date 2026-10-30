//! Bounded description-storage experiment, deliberately outside production publication.
//!
//! Both candidates consume the same real authored records and child edges, without mutable
//! kernels, geometry, handler registries or custody transfers. Child topology uses element IDs;
//! the fixture restricts record variants and checks their optional tree-local references are absent.
//! FrameElementRecord is not generally free of NodeIds. Capturing the inputs still traverses/clones
//! the complete current and detached products; these representation-only counts do not measure or
//! replace that work, the retained inventory, or a complete frame.

use super::*;
use crate::authoring::{ElementNode, Fragment, ParentElement, pressable};
use crate::declarative::frame::{ElementInstance, FrameElementRecord};
use crate::element::{ElementKind, PressableProps, StackProps, TextProps};
use fret_core::{Point, Px, Size};
use fret_runtime::resource::ScopeKey;
use std::cell::Cell;
use std::mem::size_of;
use std::rc::Rc;

const PAGE_RECORDS: usize = 64;
type Owner = Option<ViewPlacementId>;
type Blocks = Vec<(Owner, Arc<[Description]>)>;
type Pages = Vec<Arc<[Description]>>;

#[derive(Clone)]
struct Description {
    record: FrameElementRecord,
    children: Box<[crate::GlobalElementId]>,
}

struct Input {
    owners: Vec<Owner>,
    records: Vec<Description>,
}

impl Input {
    fn capture(
        candidate: &DetachedWindowUiCandidate,
        seeds: &HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    ) -> Self {
        let mut ownership = HashMap::new();
        for placement in seeds.keys() {
            for &element in candidate
                .view_placement_elements
                .members(*placement)
                .unwrap()
            {
                assert!(ownership.insert(element, *placement).is_none());
            }
        }
        let frame = &candidate.frame;
        let mut records: Vec<_> = frame
            .instances
            .iter()
            .map(|(node, record)| {
                match &record.instance {
                    ElementInstance::Stack(_) | ElementInstance::Text(_) => {}
                    ElementInstance::Pressable(props) => {
                        assert!(props.a11y.active_descendant.is_none());
                    }
                    _ => {
                        panic!("the description experiment admits only its fixed fixture variants")
                    }
                }
                let children = frame.children.get(node).map_or(&[][..], AsRef::as_ref);
                assert_eq!(children, candidate.tree.children_ref(node));
                Description {
                    record: record.clone(),
                    children: children
                        .iter()
                        .map(|child| frame.instances.get(*child).unwrap().element)
                        .collect(),
                }
            })
            .collect();
        records.sort_unstable_by_key(|description| description.record.element.0);
        let owners = records
            .iter()
            .map(|description| ownership.get(&description.record.element).copied())
            .collect();
        Self { owners, records }
    }

    fn assert_same_shape(&self, other: &Self) {
        assert_eq!(self.owners, other.owners);
        assert_eq!(self.records.len(), other.records.len());
        for (before, after) in self.records.iter().zip(&other.records) {
            assert_eq!(before.record.element, after.record.element);
            assert_eq!(before.children, after.children);
        }
    }
}

#[derive(Default, Debug, serde::Serialize)]
struct CopyWork {
    payload_clones: usize,
    clean_payload_clones: usize,
    child_edges_cloned: usize,
    // Inline record plus child-edge payload only; excludes nested props, Vec/Arc headers,
    // allocators and all runtime/tree/resource storage. This is not allocator telemetry.
    shallow_payload_bytes: usize,
    directory_entries_written: usize,
    shared_arc_clones: usize,
    page_probe_record_visits: usize,
}

impl CopyWork {
    fn copy(&mut self, description: &Description, clean: bool) -> Description {
        self.payload_clones += 1;
        self.clean_payload_clones += usize::from(clean);
        self.child_edges_cloned += description.children.len();
        self.shallow_payload_bytes +=
            size_of::<FrameElementRecord>() + size_of_val(description.children.as_ref());
        description.clone()
    }
}

fn initial_blocks(input: &Input) -> Blocks {
    let mut blocks: Vec<(Owner, Vec<Description>)> = Vec::new();
    for (&owner, record) in input.owners.iter().zip(&input.records) {
        if let Some((_, records)) = blocks.iter_mut().find(|(entry, _)| *entry == owner) {
            records.push(record.clone());
        } else {
            blocks.push((owner, vec![record.clone()]));
        }
    }
    blocks
        .into_iter()
        .map(|(owner, records)| (owner, Arc::from(records)))
        .collect()
}

fn patch_blocks(
    before: &Blocks,
    replacements: &HashMap<Owner, Vec<&Description>>,
) -> (Blocks, CopyWork) {
    let mut work = CopyWork::default();
    let mut candidate = Vec::with_capacity(before.len());
    for (owner, block) in before {
        let block = if let Some(replacement) = replacements.get(owner) {
            Arc::from(
                replacement
                    .iter()
                    .map(|record| work.copy(record, false))
                    .collect::<Vec<_>>(),
            )
        } else {
            work.shared_arc_clones += 1;
            Arc::clone(block)
        };
        candidate.push((*owner, block));
        work.directory_entries_written += 1;
    }
    (candidate, work)
}

fn initial_pages(input: &Input) -> Pages {
    input
        .records
        .chunks(PAGE_RECORDS)
        .map(|page| Arc::from(page.to_vec()))
        .collect()
}

fn patch_pages(
    before: &Pages,
    input: &Input,
    replacements: &HashMap<crate::GlobalElementId, &Description>,
) -> (Pages, CopyWork) {
    let mut work = CopyWork::default();
    let mut candidate = Vec::with_capacity(before.len());
    for page in before {
        // This baseline has no extra element-to-page index. Count the complete page-probe pass;
        // replacement-map construction and the subsequent reconstruction lookups are excluded.
        let mut touched = false;
        for record in page.iter() {
            work.page_probe_record_visits += 1;
            touched |= replacements.contains_key(&record.record.element);
        }
        let page = if touched {
            // Copy fresh dirty payloads directly, retaining all unchanged-payload copying in
            // touched shared pages. A fully dirty page never copies obsolete payloads.
            let copied: Vec<_> = page
                .iter()
                .map(|record| match replacements.get(&record.record.element) {
                    Some(replacement) => work.copy(replacement, false),
                    None => work.copy(record, true),
                })
                .collect();
            Arc::from(copied)
        } else {
            work.shared_arc_clones += 1;
            Arc::clone(page)
        };
        candidate.push(page);
        work.directory_entries_written += 1;
    }
    assert_eq!(
        candidate.iter().map(|page| page.len()).sum::<usize>(),
        input.records.len()
    );
    (candidate, work)
}

fn assert_descriptions_match<'a>(actual: impl Iterator<Item = &'a Description>, expected: &Input) {
    let mut actual: Vec<_> = actual.collect();
    actual.sort_unstable_by_key(|description| description.record.element.0);
    assert_eq!(actual.len(), expected.records.len());
    for (actual, expected) in actual.into_iter().zip(&expected.records) {
        assert_eq!(actual.children, expected.children);
        // The fixture uses ordinary built-in descriptions. Debug equality is an additional
        // experiment oracle, not a general equality or provenance contract for ElementInstance.
        assert_eq!(
            format!("{:?}", actual.record),
            format!("{:?}", expected.record)
        );
    }
}

struct Panel {
    revision: usize,
    renders: Rc<Cell<usize>>,
}

impl View for Panel {
    fn render(&self, cx: &mut crate::ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        pressable(PressableProps::default())
            .on_activate(cx.listener(|panel, _, _| {
                panel.revision += 1;
                Ok(crate::ActivateOutcome::none())
            }))
            .child(TextProps::new(format!("panel {}", self.revision)))
    }
}

struct Branch(Entity<Panel>);

impl View for Branch {
    fn render(&self, _cx: &mut crate::ViewCx<Self>) -> impl IntoElement + use<> {
        Fragment::new().keyed_child("nested", self.0.clone())
    }
}

struct Workbench {
    rows: usize,
    local: Entity<Panel>,
    clean: Entity<Branch>,
    renders: Rc<Cell<usize>>,
}

impl View for Workbench {
    fn render(&self, _cx: &mut crate::ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        Fragment::new()
            .keyed_child("local", self.local.clone())
            .keyed_child("clean", self.clean.clone())
            .keyed_children((0..self.rows).map(|index| {
                (
                    index as u64,
                    ElementNode::new(ElementKind::Stack(StackProps::default())).children((
                        TextProps::new("●"),
                        ElementNode::new(ElementKind::Stack(StackProps::default()))
                            .child(TextProps::new(format!("Retained row {index:05}"))),
                    )),
                )
            }))
    }
}

fn run_experiment(rows: usize) -> serde_json::Value {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x345f_2700), "storage experiment", None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
    let root_renders = Rc::new(Cell::new(0));
    let local_renders = Rc::new(Cell::new(0));
    let clean_renders = Rc::new(Cell::new(0));
    let local = app
        .new_entity(Panel {
            revision: 0,
            renders: local_renders.clone(),
        })
        .unwrap();
    let clean = app
        .new_entity(Panel {
            revision: 0,
            renders: clean_renders.clone(),
        })
        .unwrap();
    let branch = app.new_entity(Branch(clean)).unwrap();
    let root = app
        .new_entity(Workbench {
            rows,
            local: local.clone(),
            clean: branch,
            renders: root_renders.clone(),
        })
        .unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let source = windows
        .publish_window(&mut app, window, bounds, "storage", root.clone())
        .unwrap();
    let product = windows.publications.get(&source).unwrap();
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    let before = Input::capture(&product.candidate, &product.placement_authoring_seeds);
    let blocks = initial_blocks(&before);
    let pages = initial_pages(&before);
    local
        .update(&mut app, |panel, _| panel.revision += 1)
        .unwrap();

    let WindowUiRuntime {
        authority,
        publications,
        placement_authoring_routes,
        ..
    } = &mut windows;
    let authority = authority.as_ref().unwrap();
    let current = publications.get(&source).unwrap();
    let seed = current
        .placement_authoring_seeds
        .values()
        .find(|seed| seed.binding.entity == local.id())
        .unwrap()
        .clone();
    let snapshot = current.capture_placement_authoring_snapshot().unwrap();
    let mut frame_scope = app.begin_window_publication_frame_scope();
    let draft = app.begin_window_publication(authority, scope).unwrap();
    app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)
        .unwrap();
    let mut construction = WindowUiConstructionWork::default();
    let shell = current
        .prepare_preserved_window_ui_shell(
            &app,
            draft.id(),
            seed.binding,
            snapshot
                .source_placement_ids(seed.binding.placement)
                .unwrap(),
            Some(&mut construction),
        )
        .unwrap()
        .unwrap();
    let route = placement_authoring_routes
        .get_mut(&seed.binding.placement)
        .unwrap();
    let attempt = app
        .begin_view_render(&draft, seed.binding.placement)
        .unwrap();
    let patch = crate::authoring::prepare_window_placement_authoring_patch(
        route, attempt, &mut app, window, bounds, &draft, &snapshot,
    )
    .unwrap();
    let candidate = shell
        .compose(&app, &mut frame_scope, patch, Some(&mut construction))
        .unwrap();
    let product = candidate.build.product.as_ref().unwrap();
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    let after = Input::capture(&product.candidate, &product.placement_authoring_seeds);
    before.assert_same_shape(&after);
    assert_eq!(
        (root_renders.get(), local_renders.get(), clean_renders.get()),
        (1, 2, 1)
    );
    assert_eq!(
        construction.frame_record_writes as usize,
        before.records.len()
    );
    assert!(construction.preserved_record_clones as usize > rows * 4);

    let changed = Some(seed.binding.placement);
    for (input, expected_text) in [(&before, "panel 0"), (&after, "panel 1")] {
        let texts: Vec<_> = input
            .owners
            .iter()
            .zip(&input.records)
            .filter_map(|(owner, description)| match &description.record.instance {
                ElementInstance::Text(props) if *owner == changed => Some(props.text.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            [expected_text],
            "the dirty placement must publish its new text"
        );
    }
    let replacements: Vec<_> = after
        .owners
        .iter()
        .zip(&after.records)
        .filter_map(|(owner, record)| (*owner == changed).then_some(record))
        .collect();
    assert!(!replacements.is_empty());
    let replacement_map: HashMap<_, _> = replacements
        .iter()
        .map(|record| (record.record.element, *record))
        .collect();
    let (new_blocks, block_work) =
        patch_blocks(&blocks, &HashMap::from([(changed, replacements.clone())]));
    let (new_pages, page_work) = patch_pages(&pages, &before, &replacement_map);
    assert_descriptions_match(
        new_blocks.iter().flat_map(|(_, block)| block.iter()),
        &after,
    );
    assert_descriptions_match(new_pages.iter().flat_map(|page| page.iter()), &after);
    assert_eq!(block_work.clean_payload_clones, 0);
    assert!(page_work.clean_payload_clones > 0);
    for ((owner, previous), (_, next)) in blocks.iter().zip(&new_blocks) {
        assert_eq!(Arc::ptr_eq(previous, next), *owner != changed);
    }
    // This is fully dirty representation replacement over the same authored inputs, rather
    // than a measured global authoring/layout frame. Neither scheme copies obsolete payloads.
    let mut all_blocks: HashMap<Owner, Vec<&Description>> = HashMap::new();
    for (&owner, record) in after.owners.iter().zip(&after.records) {
        all_blocks.entry(owner).or_default().push(record);
    }
    let all_records = after
        .records
        .iter()
        .map(|record| (record.record.element, record))
        .collect();
    let (all_new_blocks, all_block_work) = patch_blocks(&blocks, &all_blocks);
    let (all_new_pages, all_page_work) = patch_pages(&pages, &before, &all_records);
    assert_eq!(all_block_work.payload_clones, before.records.len());
    assert_eq!(all_page_work.payload_clones, before.records.len());
    assert_eq!(all_page_work.clean_payload_clones, 0);
    assert_descriptions_match(
        all_new_blocks.iter().flat_map(|(_, block)| block.iter()),
        &after,
    );
    assert_descriptions_match(all_new_pages.iter().flat_map(|page| page.iter()), &after);
    let report = serde_json::json!({
        "requested_rows": rows,
        "actual_records": before.records.len(),
        "replacement_records": replacements.len(),
        "preserved_record_clones_in_current_path": construction.preserved_record_clones,
        "current_path_record_writes": construction.frame_record_writes,
        "page_records": PAGE_RECORDS,
        "block_patch": block_work,
        "page_patch": page_work,
        "fully_dirty_block_replacement": all_block_work,
        "fully_dirty_page_replacement": all_page_work,
        "block_candidate_directory_capacity_bytes": new_blocks.capacity() * size_of::<(Owner, Arc<[Description]>)>(),
        "page_candidate_directory_capacity_bytes": new_pages.capacity() * size_of::<Arc<[Description]>>(),
    });
    // Abort must release only the extra references; the original descriptions stay identical.
    drop(new_blocks);
    drop(new_pages);
    assert!(
        blocks
            .iter()
            .all(|(_, block)| Arc::strong_count(block) == 1)
    );
    assert!(pages.iter().all(|page| Arc::strong_count(page) == 1));
    drop(candidate);
    drop(draft);
    frame_scope.finish().unwrap();
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
    assert_descriptions_match(blocks.iter().flat_map(|(_, block)| block.iter()), &before);
    windows.shutdown(&mut app).unwrap();
    report
}

#[test]
fn description_candidates_share_clean_payloads_or_report_page_copies() {
    run_experiment(16);
}

#[test]
#[ignore = "manual representation-only evidence; does not measure a complete frame"]
fn u27_description_storage_scaling_experiment() {
    let reports: Vec<_> = [100, 1_000, 10_000]
        .into_iter()
        .map(run_experiment)
        .collect();
    println!("{}", serde_json::to_string(&reports).unwrap());
}
