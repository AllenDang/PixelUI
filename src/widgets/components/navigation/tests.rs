use super::*;
use crate::{
    input::{Input, InputState, Key, Phase, PointerButton},
    layout::{MeasuredLayout, Scale},
    scene::{FocusDirection, PointPx},
    widgets::{Theme, WidgetMessage},
};

struct Test {
    scene: Scene,
    widgets: Widgets,
    input: InputState,
}

impl Test {
    fn new() -> Self {
        let mut test = Self {
            scene: Scene::new(RectPx {
                left: 0,
                top: 0,
                right: 1000,
                bottom: 500,
            })
            .unwrap(),
            widgets: Widgets::new(Theme::default()).unwrap(),
            input: InputState::default(),
        };
        test.dispatch(Input::WindowFocused { focused: true });
        test
    }

    fn arrange(&mut self, layout: LayoutNode<'_>, size: Option<LogicalSize>) {
        let measured = MeasuredLayout::measure(&layout).unwrap();
        for placement in measured
            .arrange(
                size.unwrap_or_else(|| measured.preferred()),
                Scale::new(1.).unwrap(),
            )
            .unwrap()
        {
            self.scene
                .set_bounds(placement.node, placement.bounds)
                .unwrap();
        }
    }

    fn dispatch(&mut self, input: Input) -> Option<WidgetEvent> {
        let routing = self
            .input
            .apply_filtered(&mut self.scene, input, |scene, node| {
                self.widgets.accepts_input_owner(scene, node)
            });
        self.widgets
            .dispatch(&mut self.scene, input, routing, self.input.pointer(), 1.)
            .unwrap()
            .map(|event| {
                let WidgetMessage::Control(event) = event else {
                    panic!("unexpected event: {event:?}")
                };
                event
            })
    }

    fn key(&mut self, key: Key) -> Option<WidgetEvent> {
        assert_eq!(
            self.dispatch(Input::Key {
                key,
                phase: Phase::Pressed
            }),
            None
        );
        self.dispatch(Input::Key {
            key,
            phase: Phase::Released,
        })
    }

    fn point_at(&mut self, node: NodeId) {
        let bounds = self.scene.widget_bounds(node).unwrap();
        self.dispatch(Input::PointerMoved {
            position: PointPx {
                x: bounds.left + 1,
                y: bounds.top + 1,
            },
        });
    }

    fn pointer(&mut self, phase: Phase) -> Option<WidgetEvent> {
        self.dispatch(Input::PointerButton {
            button: PointerButton::Primary,
            phase,
        })
    }

    fn open_dialog(&mut self) -> (NodeId, NodeId) {
        let dialog = bind(
            &mut self.scene,
            &mut self.widgets,
            None,
            false,
            Widget::Overlay(crate::widgets::OverlayKind::Dialog),
        )
        .unwrap();
        let inside = control(
            &mut self.scene,
            &mut self.widgets,
            Some(dialog),
            ControlId(100),
            ControlKind::Button(ButtonStyle::Primary),
            "Dismiss",
            true,
        )
        .unwrap();
        let bounds = RectPx {
            left: 100,
            top: 100,
            right: 240,
            bottom: 160,
        };
        self.scene.set_bounds(dialog, bounds).unwrap();
        self.scene.set_bounds(inside, bounds).unwrap();
        self.scene.set_visible(dialog, false).unwrap();
        self.widgets.open_overlay(&mut self.scene, dialog).unwrap();
        (dialog, inside)
    }

    fn pagination(&mut self, count: usize, current: usize, mode: PaginationMode) -> Pagination {
        self.pagination_in(None, count, current, mode)
    }

    fn pagination_in(
        &mut self,
        parent: Option<NodeId>,
        count: usize,
        current: usize,
        mode: PaginationMode,
    ) -> Pagination {
        let ids: Vec<_> = (0..mode.control_count(count) as u32)
            .map(ControlId)
            .collect();
        let pagination = Pagination::mount(
            &mut self.scene,
            &mut self.widgets,
            parent,
            count,
            current,
            mode,
            &ids,
        )
        .unwrap();
        pagination.with_layout(|layout| self.arrange(layout, None));
        pagination
    }
}

#[test]
fn breadcrumb_links_navigate_but_current_and_chevrons_are_passive_inside_wrapping_parts() {
    let mut t = Test::new();
    let path = Breadcrumb::mount(
        &mut t.scene,
        &mut t.widgets,
        None,
        &[
            BreadcrumbItem {
                control: ControlId(10),
                label: "Home",
                width: 46,
                icon: None,
                enabled: true,
            },
            BreadcrumbItem {
                control: ControlId(11),
                label: "Settings",
                width: 56,
                icon: None,
                enabled: false,
            },
        ],
        "Appearance",
        76,
    )
    .unwrap();
    path.with_layout(|layout| {
        t.arrange(
            layout,
            Some(LogicalSize {
                width: 120,
                height: 100,
            }),
        )
    });
    let (home, home_id) = path.ancestors[0];
    let (settings, _) = path.ancestors[1];
    t.point_at(home);
    assert_eq!(t.pointer(Phase::Pressed), None);
    let event = t.pointer(Phase::Released).unwrap();
    assert_eq!(
        path.action(event),
        Some(BreadcrumbAction::Navigate(home_id))
    );
    assert_eq!(t.key(Key::Enter), Some(event));
    t.point_at(settings);
    assert_eq!(t.pointer(Phase::Pressed), None);
    assert_eq!(t.pointer(Phase::Released), None);
    let current = path.current_node();
    let chevron = leaf_id(&path.parts[2][0]);
    let rect = t.scene.widget_bounds(current).unwrap();
    assert_eq!(t.scene.widget_bounds(chevron).unwrap().top, rect.top);
    assert!(rect.top > t.scene.widget_bounds(home).unwrap().top);
    for node in [chevron, current] {
        t.point_at(node);
        assert_eq!(t.pointer(Phase::Pressed), None);
        assert_eq!(t.pointer(Phase::Released), None);
        assert!(!t.scene.widget_spec(node).unwrap().focusable);
    }
}

#[test]
fn pagination_keeps_ends_and_current_and_only_omits_multiple_pages() {
    for count in 2..50 {
        for siblings in 0..=6 {
            for current in 0..count {
                let items: Vec<_> = page_items(current, count, siblings).collect();
                assert_eq!(items.len(), count.min(2 * siblings.min(MAX_SIBLINGS) + 5));
                let mut page = None;
                let mut gap = false;
                let mut currents = 0;
                for item in items {
                    let number = match item {
                        PageItem::Gap => {
                            assert!(page.is_some() && !gap);
                            gap = true;
                            continue;
                        }
                        PageItem::Current(value) => {
                            assert_eq!(value, current);
                            currents += 1;
                            value
                        }
                        PageItem::Page(value) => value,
                    };
                    match page {
                        None => assert_eq!(number, 0),
                        Some(previous) if gap => assert!(number >= previous + 3),
                        Some(previous) => assert_eq!(number, previous + 1),
                    }
                    page = Some(number);
                    gap = false;
                }
                assert_eq!(currents, 1);
                assert_eq!(page, Some(count - 1));
                assert!(!gap);
            }
        }
    }
    assert_eq!(
        page_items(usize::MAX - 1, usize::MAX, usize::MAX).last(),
        Some(PageItem::Current(usize::MAX - 1))
    );
}

#[test]
fn pagination_recycled_slots_cancel_pointer_and_key_presses_and_keep_geometry() {
    let mut t = Test::new();
    let mut pagination = t.pagination(20, 7, PaginationMode::Numbered { siblings: 1 });
    let node = pagination.slots[2].button.node;
    let bounds = t.scene.widget_bounds(node).unwrap();
    t.point_at(node);
    assert_eq!(t.pointer(Phase::Pressed), None);
    assert_eq!(t.scene.capture_owner(), Some(node));
    pagination
        .set_current(&mut t.scene, &mut t.widgets, 8)
        .unwrap();
    assert_eq!(t.scene.capture_owner(), None);
    assert_ne!(t.scene.focus(), Some(node));
    assert_eq!(t.pointer(Phase::Released), None);
    assert_eq!(t.scene.widget_bounds(node), Some(bounds));
    t.widgets.focus_widget(&mut t.scene, Some(node)).unwrap();
    assert_eq!(
        t.dispatch(Input::Key {
            key: Key::Space,
            phase: Phase::Pressed
        }),
        None
    );
    pagination
        .set_current(&mut t.scene, &mut t.widgets, 9)
        .unwrap();
    assert_eq!(
        t.dispatch(Input::Key {
            key: Key::Space,
            phase: Phase::Released
        }),
        None
    );
    t.point_at(node);
    assert_eq!(t.pointer(Phase::Pressed), None);
    let event = t.pointer(Phase::Released).unwrap();
    assert_eq!(
        pagination.action(event),
        Some(PaginationAction::SelectPage(8))
    );
    assert_eq!(pagination.current(), Some(9));
    for slot in pagination
        .slots
        .iter()
        .filter(|slot| !matches!(slot.item, Some(PageItem::Page(_))))
    {
        assert!(!t.scene.widget_spec(slot.button.node).unwrap().visible);
        assert!(!t.scene.widget_spec(slot.passive).unwrap().hit_testable);
    }
}

#[cfg(feature = "accessibility")]
#[test]
fn pagination_recycled_slots_reject_queued_accessibility_clicks() {
    use accesskit::{Action, ActionRequest, TreeId};

    let mut t = Test::new();
    let mut pagination = t.pagination(20, 7, PaginationMode::Numbered { siblings: 1 });
    let page_id = |t: &mut Test, label| {
        let viewport = t.scene.widget_viewport();
        t.widgets
            .ax_project(&mut t.scene, "Pagination", viewport, 1.)
            .nodes
            .into_iter()
            .find_map(|(id, node)| (node.label() == Some(label)).then_some(id))
            .unwrap()
    };
    let click = |t: &mut Test, target_node| {
        t.widgets.ax_action(
            &mut t.scene,
            ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node,
                data: None,
            },
            1.,
        )
    };
    let stale = page_id(&mut t, "Page 7");
    let unchanged = page_id(&mut t, "Page 1");
    pagination
        .set_current(&mut t.scene, &mut t.widgets, 8)
        .unwrap();
    assert_eq!(click(&mut t, stale), None);
    let replacement = page_id(&mut t, "Page 8");
    assert_ne!(stale, replacement);
    assert_eq!(unchanged, page_id(&mut t, "Page 1"));
    assert_eq!(click(&mut t, stale), None);
    let Some(WidgetMessage::Control(event)) = click(&mut t, replacement) else {
        panic!("the newly published page must accept a click");
    };
    assert_eq!(
        pagination.action(event),
        Some(PaginationAction::SelectPage(7))
    );
}

#[test]
fn pagination_remaps_modal_return_focus_across_recycled_slots() {
    let mut t = Test::new();
    let mut pagination = t.pagination(20, 2, PaginationMode::Numbered { siblings: 1 });
    let original = pagination.slots[3].button.node;
    assert_eq!(pagination.slots[3].item, Some(PageItem::Page(3)));
    t.widgets
        .focus_widget(&mut t.scene, Some(original))
        .unwrap();
    let (dialog, inside) = t.open_dialog();
    for (current, slot) in [(4, 2), (2, 3), (4, 2)] {
        pagination
            .set_current(&mut t.scene, &mut t.widgets, current)
            .unwrap();
        assert_eq!(t.scene.focus(), Some(inside));
        assert_eq!(
            t.scene.modal_return_focus(),
            Some(pagination.slots[slot].button.node)
        );
    }
    assert_eq!(pagination.slots[3].item, Some(PageItem::Current(4)));
    t.widgets.close_overlay(&mut t.scene, dialog).unwrap();
    assert_eq!(t.scene.focus(), Some(pagination.slots[2].button.node));
    assert_eq!(
        pagination.action(t.key(Key::Enter).unwrap()),
        Some(PaginationAction::SelectPage(3))
    );
}

#[test]
fn pagination_modal_return_uses_edge_when_saved_page_leaves_window() {
    let mut t = Test::new();
    let mut pagination = t.pagination(20, 7, PaginationMode::Numbered { siblings: 1 });
    let original = pagination.slots[2].button.node;
    t.widgets
        .focus_widget(&mut t.scene, Some(original))
        .unwrap();
    let (dialog, inside) = t.open_dialog();
    pagination
        .set_current(&mut t.scene, &mut t.widgets, 8)
        .unwrap();
    assert_eq!(t.scene.focus(), Some(inside));
    assert_eq!(pagination.slots[2].item, Some(PageItem::Page(7)));
    t.widgets.close_overlay(&mut t.scene, dialog).unwrap();
    assert_eq!(t.scene.focus(), Some(pagination.edges.unwrap().1.node));
    assert_eq!(
        pagination.action(t.key(Key::Enter).unwrap()),
        Some(PaginationAction::SelectPage(9))
    );
}

#[test]
fn pagination_invalidates_modal_return_when_only_recycled_slot_is_visible() {
    let mut t = Test::new();
    let parent = label(&mut t.scene, &mut t.widgets, None, "").unwrap();
    let mut pagination = t.pagination_in(
        Some(parent),
        20,
        7,
        PaginationMode::Numbered { siblings: 1 },
    );
    let original = pagination.slots[2].button.node;
    let bounds = t.scene.widget_bounds(original).unwrap();
    t.scene.set_bounds(parent, bounds).unwrap();
    t.widgets
        .focus_widget(&mut t.scene, Some(original))
        .unwrap();
    let (dialog, _) = t.open_dialog();
    for current in [8, 7] {
        pagination
            .set_current(&mut t.scene, &mut t.widgets, current)
            .unwrap();
        assert_eq!(t.scene.widget_clip(original), Some(bounds));
        assert_eq!(t.scene.modal_return_focus(), None);
    }
    t.widgets.close_overlay(&mut t.scene, dialog).unwrap();
    assert_eq!(t.scene.focus(), None);
}

#[test]
fn pagination_focus_uses_visible_number_when_preferred_edge_is_clipped() {
    let mut t = Test::new();
    let parent = label(&mut t.scene, &mut t.widgets, None, "").unwrap();
    let mut pagination =
        t.pagination_in(Some(parent), 3, 1, PaginationMode::Numbered { siblings: 1 });
    let (prev, next) = pagination.edges.unwrap();
    let next_bounds = t.scene.widget_bounds(next.node).unwrap();
    t.scene
        .set_bounds(
            parent,
            RectPx {
                left: 0,
                right: next_bounds.left,
                ..next_bounds
            },
        )
        .unwrap();
    assert_eq!(t.scene.widget_clip(next.node), None);
    t.widgets
        .focus_widget(&mut t.scene, Some(prev.node))
        .unwrap();
    assert_eq!(
        pagination.action(t.key(Key::Enter).unwrap()),
        Some(PaginationAction::SelectPage(0))
    );
    pagination
        .set_current(&mut t.scene, &mut t.widgets, 0)
        .unwrap();
    assert_eq!(t.scene.focus(), Some(pagination.slots[1].button.node));
    assert_eq!(
        pagination.action(t.key(Key::Enter).unwrap()),
        Some(PaginationAction::SelectPage(1))
    );
}

#[test]
fn pagination_tab_order_follows_visible_left_to_right_controls() {
    let mut t = Test::new();
    let pagination = t.pagination(3, 1, PaginationMode::Numbered { siblings: 1 });
    let (prev, next) = pagination.edges.unwrap();
    for node in [
        prev.node,
        pagination.slots[0].button.node,
        pagination.slots[2].button.node,
        next.node,
    ] {
        assert_eq!(t.key(Key::Tab(FocusDirection::Forward)), None);
        assert_eq!(t.scene.focus(), Some(node));
    }
}

#[test]
fn pagination_simple_bounds_keyboard_focus_and_small_datasets() {
    let mut t = Test::new();
    let mut pagination = t.pagination(3, 0, PaginationMode::Simple);
    let (prev, next) = pagination.edges.unwrap();
    assert!(!t.widgets.state(prev.id).unwrap().enabled);
    t.widgets
        .focus_widget(&mut t.scene, Some(next.node))
        .unwrap();
    assert_eq!(
        pagination.action(t.key(Key::Enter).unwrap()),
        Some(PaginationAction::SelectPage(1))
    );
    assert_eq!(pagination.current(), Some(0));
    pagination
        .set_current(&mut t.scene, &mut t.widgets, usize::MAX)
        .unwrap();
    assert_eq!(pagination.current(), Some(2));
    assert_eq!(t.scene.focus(), Some(prev.node));
    assert!(!t.widgets.state(next.id).unwrap().enabled);
    assert!(
        matches!(t.widgets.widget(&t.scene, leaf_id(pagination.summary.as_ref().unwrap())), Some(Widget::Label { text }) if text == "3 / 3")
    );
    assert_eq!(
        pagination.action(t.key(Key::Enter).unwrap()),
        Some(PaginationAction::SelectPage(1))
    );
    for (count, expected) in [(0, None), (1, Some(0))] {
        let pagination = t.pagination(count, 17, PaginationMode::Numbered { siblings: 1 });
        assert_eq!(pagination.current(), expected);
        assert!(pagination.edges.is_none() && pagination.slots.is_empty());
    }
}

#[test]
fn steps_are_passive_and_change_status_without_replacing_nodes() {
    for axis in [StripAxis::Horizontal, StripAxis::Vertical] {
        let mut t = Test::new();
        let mut indicator = Steps::mount(
            &mut t.scene,
            &mut t.widgets,
            None,
            axis,
            &[
                StepItem {
                    title: "Account",
                    description: None,
                    width: 120,
                    icon: None,
                },
                StepItem {
                    title: "Profile",
                    description: Some("Photo and name"),
                    width: 150,
                    icon: None,
                },
                StepItem {
                    title: "Review",
                    description: None,
                    width: 120,
                    icon: None,
                },
            ],
            1,
            &[],
        )
        .unwrap();
        indicator.with_layout(|layout| t.arrange(layout, None));
        let nodes: Vec<_> = indicator.steps.iter().map(|step| step.node).collect();
        let bounds = |t: &Test, index: usize| t.scene.widget_bounds(nodes[index]).unwrap();
        match axis {
            StripAxis::Horizontal => {
                assert!(bounds(&t, 0).right < bounds(&t, 1).left);
                let assert_aligned = |t: &Test| {
                    for (i, step) in indicator.steps.iter().enumerate().skip(1) {
                        let connector = t
                            .scene
                            .widget_bounds(leaf_id(step.connector.as_ref().unwrap()))
                            .unwrap();
                        for marker in [bounds(t, i - 1), bounds(t, i)] {
                            assert_eq!(
                                (connector.top, connector.bottom),
                                (marker.top, marker.bottom)
                            );
                        }
                    }
                    let description = t
                        .scene
                        .widget_bounds(leaf_id(&indicator.steps[1].content[1]))
                        .unwrap();
                    assert!(description.top >= bounds(t, 1).bottom);
                };
                assert_aligned(&t);
                indicator.with_layout(|layout| {
                    t.arrange(
                        layout,
                        Some(LogicalSize {
                            width: 350,
                            height: control_height(&t.widgets),
                        }),
                    );
                });
                assert_aligned(&t);
                indicator.with_layout(|layout| t.arrange(layout, None));
            }
            StripAxis::Vertical => assert!(bounds(&t, 0).bottom < bounds(&t, 1).top),
        }
        assert_eq!(indicator.state(0), Some(StepState::Done));
        assert_eq!(indicator.state(1), Some(StepState::Current));
        assert_eq!(indicator.state(2), Some(StepState::Upcoming));
        assert_eq!(indicator.state(3), None);
        t.point_at(nodes[1]);
        assert_eq!(t.pointer(Phase::Pressed), None);
        assert_eq!(t.pointer(Phase::Released), None);
        let before = bounds(&t, 1);
        indicator
            .set_progress(&mut t.scene, &mut t.widgets, 10, &[1, 99])
            .unwrap();
        assert_eq!(indicator.state(1), Some(StepState::Failed));
        assert_eq!(indicator.state(2), Some(StepState::Done));
        assert_eq!(bounds(&t, 1), before);
        assert!(matches!(
            t.widgets.widget(&t.scene, nodes[1]),
            Some(Widget::Status {
                kind: StatusKind::Error,
                ..
            })
        ));
        #[cfg(feature = "accessibility")]
        {
            let viewport = t.scene.widget_viewport();
            let tree = t.widgets.ax_project(&mut t.scene, "Test", viewport, 1.);
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some("2. Profile, failed"))
            );
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.value() == Some("Photo and name"))
            );
        }
        indicator
            .set_progress(&mut t.scene, &mut t.widgets, 1, &[])
            .unwrap();
        assert_eq!(indicator.state(1), Some(StepState::Current));
    }
}

#[test]
fn pagination_validates_ids_before_registering_any_controls() {
    let mut t = Test::new();
    let duplicate = ControlId(3);
    assert!(
        matches!(Pagination::mount(&mut t.scene, &mut t.widgets, None, 2, 0, PaginationMode::Simple, &[duplicate, duplicate]), Err(WidgetError::Control(ControlError::Duplicate { control })) if control == duplicate)
    );
    assert_eq!(t.widgets.state(duplicate), None);
}
