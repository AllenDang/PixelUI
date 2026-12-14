//! GIO transport experiment. Role, focus, geometry and action semantics come
//! from AccessKit's Unix model; only the bus-visible records are copied here.
use accesskit::{ActionHandler, Rect, TreeUpdate};
use accesskit_atspi_common::{
    Adapter, AdapterCallback, AppContext, CoordType, Event as ModelEvent, FullNodeId, InterfaceSet,
    NodeIdOrRoot, ObjectEvent, PlatformNode, Role, State, WindowBounds,
};
use atspi_common::Interface;
use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr::{NonNull, null_mut},
    rc::Rc,
    sync::{Arc, Mutex, RwLock},
};

const ROOT: u64 = 0;
const ABSENT: u64 = u64::MAX;
// Private wire protocol: Accessible is always provided for a live object.
const ACTION: u32 = 1;
const COMPONENT: u32 = 2;
const APPLICATION: u32 = 4;
const VALUE: u32 = 8;
const SELECTION: u32 = 16;
const TEXT: u32 = 32;
const EDITABLE_TEXT: u32 = 64;

#[repr(C)]
struct Wire {
    parent: u64,
    states: u64,
    children: *const u64,
    child_count: usize,
    title: *const c_char,
    description: *const c_char,
    action: *const c_char,
    role_name: *const c_char,
    role: u32,
    interfaces: u32,
    index: i32,
    numbers: [f64; 4],
}

type RelationSink = unsafe extern "C" fn(*mut c_void, u32, *const u64, usize);
type TextSink = unsafe extern "C" fn(*mut c_void, *const c_char);

#[repr(C)]
struct Hooks {
    query: unsafe extern "C" fn(*const Mutex<Registry>, u64, *mut Wire) -> *const Record,
    release: unsafe extern "C" fn(*const Record),
    act: unsafe extern "C" fn(*const Mutex<Registry>, u64, c_int) -> c_int,
    rect: unsafe extern "C" fn(*const Mutex<Registry>, u64, u32, *mut i32) -> c_int,
    component: unsafe extern "C" fn(*const Mutex<Registry>, u64, u32, u32, i32, i32) -> u64,
    set_value: unsafe extern "C" fn(*const Mutex<Registry>, u64, f64) -> c_int,
    selection: unsafe extern "C" fn(*const Mutex<Registry>, u64, u32, i32, *mut u64) -> c_int,
    relations: unsafe extern "C" fn(*const Mutex<Registry>, u64, RelationSink, *mut c_void),
    text_measure: unsafe extern "C" fn(*const Record, u32) -> i32,
    text_selection: unsafe extern "C" fn(*const Record, i32, *mut i32),
    read_text: unsafe extern "C" fn(*const Record, i32, i32, TextSink, *mut c_void),
    replace_text: unsafe extern "C" fn(*const Record, *const c_char) -> c_int,
}

unsafe extern "C" {
    #[link_name = "pixelui_gallery_ax_open"]
    fn open(cookie: *const c_void, hooks: *const Hooks) -> *mut c_void;
    #[link_name = "pixelui_gallery_ax_close"]
    fn close(bus: *mut c_void);
    #[link_name = "pixelui_gallery_ax_changed"]
    fn changed(
        bus: *mut c_void,
        node: u64,
        change: u32,
        detail: *const c_char,
        value: i32,
        child: u64,
    );
}

struct Record {
    parent: u64,
    states: accesskit_atspi_common::StateSet,
    children: Vec<u64>,
    title: CString,
    description: CString,
    action: CString,
    role_name: CString,
    role: Role,
    index: i32,
    interfaces: u32,
    screen: bool,
    numbers: [f64; 4],
    node: Option<PlatformNode>,
}

impl Record {
    fn wire(&self) -> Wire {
        Wire {
            parent: self.parent,
            states: self.states.bits(),
            children: self.children.as_ptr(),
            child_count: self.children.len(),
            title: self.title.as_ptr(),
            description: self.description.as_ptr(),
            action: self.action.as_ptr(),
            role_name: self.role_name.as_ptr(),
            role: self.role as u32,
            interfaces: self.interfaces,
            index: self.index,
            numbers: self.numbers,
        }
    }
}

type RecordSlot = (u64, Option<Arc<Record>>);

#[derive(Default)]
struct Registry {
    application_name: CString,
    next: u64,
    keys: HashMap<(usize, FullNodeId), u64>,
    // Path keys are monotonic, including placeholders for references seen
    // before their own records. A sorted dense table needs no second hash.
    nodes: Vec<RecordSlot>,
    // First snapshots can arrive out of order; keep the application children
    // ordered by stable window ID, not snapshot completion time.
    roots: Vec<(usize, u64)>,
}

impl Registry {
    fn publish_root(&mut self, window: usize, key: u64) -> Option<usize> {
        match self.roots.binary_search_by_key(&window, |&(id, _)| id) {
            Ok(rank) => {
                self.roots[rank].1 = key;
                None
            }
            Err(rank) => {
                self.roots.insert(rank, (window, key));
                Some(rank)
            }
        }
    }

    fn remove_root(&mut self, window: usize) -> Option<u64> {
        let rank = self
            .roots
            .binary_search_by_key(&window, |&(id, _)| id)
            .ok()?;
        Some(self.roots.remove(rank).1)
    }

    fn key(&mut self, window: usize, node: FullNodeId) -> u64 {
        match self.keys.entry((window, node)) {
            std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let key = reserve_record(&mut self.next, &mut self.nodes);
                entry.insert(key);
                key
            }
        }
    }

    fn record_index(&self, key: u64) -> Option<usize> {
        self.nodes
            .binary_search_by_key(&key, |&(path, _)| path)
            .ok()
    }

    fn record(&self, key: u64) -> Option<&Arc<Record>> {
        self.nodes[self.record_index(key)?].1.as_ref()
    }

    fn set_record(&mut self, key: u64, record: Record) {
        let index = self.record_index(key).expect("reserved AT-SPI path");
        self.nodes[index].1 = Some(Arc::new(record));
    }

    fn retire_missing(&mut self, window: usize, live: &[u64]) -> Vec<u64> {
        let mut gone = Vec::new();
        self.keys.retain(|&(owner, _), key| {
            let stale = owner == window && live.binary_search(key).is_err();
            if stale {
                gone.push(*key);
            }
            !stale
        });
        if !gone.is_empty() {
            gone.sort_unstable();
            self.remove_records(&gone);
        }
        gone
    }

    fn remove_records(&mut self, sorted: &[u64]) {
        let mut remaining = sorted;
        self.nodes.retain(|(key, _)| {
            if let Some((&first, rest)) = remaining.split_first()
                && first == *key
            {
                remaining = rest;
                return false;
            }
            true
        });
        debug_assert!(remaining.is_empty());
    }

    fn root(&self) -> Record {
        Record {
            parent: ABSENT,
            states: Default::default(),
            children: self.roots.iter().map(|&(_, key)| key).collect(),
            title: self.application_name.clone(),
            description: CString::default(),
            action: CString::default(),
            role_name: c"application".into(),
            role: Role::Application,
            index: -1,
            interfaces: APPLICATION,
            screen: false,
            numbers: [0.; 4],
            node: None,
        }
    }

    fn live_record(&self, adapter: usize, id: FullNodeId) -> Option<(u64, &Record)> {
        let &key = self.keys.get(&(adapter, id))?;
        Some((key, self.record(key)?))
    }

    fn live_key(&self, adapter: usize, id: FullNodeId) -> Option<u64> {
        self.live_record(adapter, id).map(|(key, _)| key)
    }
}

fn reserve_record(next: &mut u64, nodes: &mut Vec<RecordSlot>) -> u64 {
    *next = next
        .checked_add(1)
        .filter(|&n| n != ABSENT)
        .expect("AT-SPI path space exhausted");
    nodes.push((*next, None));
    *next
}

fn borrow_record(registry: &Mutex<Registry>, key: u64) -> Option<Arc<Record>> {
    registry.lock().unwrap().record(key).cloned()
}

// C borrows a detached record until release. Never call a platform-node method
// while holding the registry lock: the model can be updating on the UI thread.
unsafe extern "C" fn query(
    cookie: *const Mutex<Registry>,
    key: u64,
    out: *mut Wire,
) -> *const Record {
    // SAFETY: C keeps the bus's cookie alive and provides one writable Wire.
    let registry = unsafe { &*cookie }.lock().unwrap();
    let record = if key == ROOT {
        Some(Arc::new(registry.root()))
    } else {
        registry.record(key).cloned()
    };
    drop(registry);
    let Some(record) = record else {
        return null_mut();
    };
    unsafe { out.write(record.wire()) };
    Arc::into_raw(record)
}

unsafe extern "C" fn release(record: *const Record) {
    // SAFETY: exactly one release for each non-null query result.
    unsafe { drop(Arc::from_raw(record)) };
}

unsafe extern "C" fn act(cookie: *const Mutex<Registry>, key: u64, action: c_int) -> c_int {
    // SAFETY: C holds the cookie for the duration of the callback.
    let record = borrow_record(unsafe { &*cookie }, key);
    let Some(record) = record else { return 0 };
    let Some(node) = record.node.as_ref() else {
        return 0;
    };
    let result = match action {
        -1 if record.interfaces & COMPONENT != 0 => node.grab_focus(),
        0 if record.interfaces & ACTION != 0 => node.do_action(action),
        _ => return 0,
    };
    result.unwrap_or(false).into()
}

unsafe extern "C" fn rect(
    cookie: *const Mutex<Registry>,
    key: u64,
    coord: u32,
    out: *mut i32,
) -> c_int {
    // SAFETY: C holds the cookie for the duration of the callback.
    let Some(record) = borrow_record(unsafe { &*cookie }, key) else {
        return 0;
    };
    let (Some(node), Some(coord)) = (record.component(), coordinate(&record, coord)) else {
        return 0;
    };
    let Ok(bounds) = node.extents(coord) else {
        return 0;
    };
    // SAFETY: C supplies a writable array of four i32s.
    unsafe {
        out.cast::<[i32; 4]>()
            .write([bounds.x, bounds.y, bounds.width, bounds.height])
    };
    1
}

impl Record {
    fn component(&self) -> Option<&PlatformNode> {
        self.node
            .as_ref()
            .filter(|_| self.interfaces & COMPONENT != 0)
    }
}

fn coordinate(record: &Record, coord: u32) -> Option<CoordType> {
    match coord {
        0 if record.screen => Some(CoordType::Screen),
        1 => Some(CoordType::Window),
        2 => Some(CoordType::Parent),
        _ => None,
    }
}

unsafe extern "C" fn component(
    cookie: *const Mutex<Registry>,
    key: u64,
    op: u32,
    coord: u32,
    x: i32,
    y: i32,
) -> u64 {
    // SAFETY: C holds the cookie; drop the registry lock before model queries.
    let registry = unsafe { &*cookie };
    let record = borrow_record(registry, key);
    let Some((record, node)) = record.as_deref().and_then(|r| Some((r, r.component()?))) else {
        return if op == 1 { ABSENT } else { 0 };
    };
    if op == 2 {
        return node.layer().map_or(0, |layer| layer as u64);
    }
    let Some(coord) = coordinate(record, coord) else {
        return if op == 1 { ABSENT } else { 0 };
    };
    if op == 0 {
        return u64::from(node.contains(x, y, coord).unwrap_or(false));
    }
    let Some(id) = node.accessible_at_point(x, y, coord).ok().flatten() else {
        return ABSENT;
    };
    registry
        .lock()
        .unwrap()
        .live_key(node.adapter_id(), id)
        .unwrap_or(ABSENT)
}

unsafe extern "C" fn set_value(cookie: *const Mutex<Registry>, key: u64, value: f64) -> c_int {
    // SAFETY: C holds the cookie for the duration of the callback.
    let record = borrow_record(unsafe { &*cookie }, key);
    let Some(record) = record else { return 0 };
    if !value.is_finite()
        || record.interfaces & VALUE == 0
        || record
            .states
            .contains(accesskit_atspi_common::State::ReadOnly)
    {
        return 0;
    }
    c_int::from(
        record
            .node
            .as_ref()
            .is_some_and(|node| node.set_current_value(value).is_ok()),
    )
}

unsafe extern "C" fn selection(
    cookie: *const Mutex<Registry>,
    key: u64,
    operation: u32,
    index: i32,
    out: *mut u64,
) -> c_int {
    // SAFETY: C holds the cookie for the duration of this call. No registry
    // lock is held when reading the AccessKit model or queueing an action.
    let registry = unsafe { &*cookie };
    let record = borrow_record(registry, key);
    let Some(record) = record.filter(|record| record.interfaces & SELECTION != 0) else {
        return 0;
    };
    let Some(node) = record.node.as_ref() else {
        return 0;
    };
    if operation == 0 {
        return node.n_selected_children().unwrap_or(0);
    }
    if operation == 6 {
        return c_int::from(node.select_all().unwrap_or(false));
    }
    if operation == 7 {
        return c_int::from(node.clear_selection().unwrap_or(false));
    }
    let Ok(index) = usize::try_from(index) else {
        return 0;
    };
    if operation == 1 {
        let Some(id) = node.selected_child(index).ok().flatten() else {
            return 0;
        };
        let Some(key) = registry.lock().unwrap().live_key(node.adapter_id(), id) else {
            return 0;
        };
        // SAFETY: GetSelectedChild supplies a writable u64 output.
        unsafe { out.write(key) };
        return 1;
    }
    let result = match operation {
        2 => node.select_child(index),
        3 => node.deselect_selected_child(index),
        4 => node.is_child_selected(index),
        5 => node.deselect_child(index),
        _ => return 0,
    };
    c_int::from(result.unwrap_or(false))
}

unsafe extern "C" fn relations(
    cookie: *const Mutex<Registry>,
    key: u64,
    sink: RelationSink,
    data: *mut c_void,
) {
    // SAFETY: C holds the cookie and the synchronous sink data for the call.
    let registry = unsafe { &*cookie };
    let record = borrow_record(registry, key);
    let Some(node) = record.as_deref().and_then(|r| r.node.as_ref()) else {
        return;
    };
    let Ok(relations) = node.relation_set(|id| id) else {
        return;
    };
    for (kind, targets) in relations {
        let mut live = Vec::with_capacity(targets.len());
        {
            let registry = registry.lock().unwrap();
            live.extend(
                targets
                    .into_iter()
                    .filter_map(|id| registry.live_key(node.adapter_id(), id)),
            );
        }
        if !live.is_empty() {
            // SAFETY: the sink copies these IDs before the vector is dropped.
            unsafe { sink(data, kind as u32, live.as_ptr(), live.len()) };
        }
    }
}

static HOOKS: Hooks = Hooks {
    query,
    release,
    act,
    rect,
    component,
    set_value,
    selection,
    relations,
    text_measure,
    text_selection,
    read_text,
    replace_text,
};

#[derive(Clone)]
pub(super) struct Transport {
    scope: Rc<Scope>,
}

struct Scope {
    bus: Option<NonNull<c_void>>,
    registry: Box<Mutex<Registry>>,
    app: Arc<RwLock<AppContext>>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        if let Some(bus) = self.bus {
            // SAFETY: `close` joins the GIO dispatcher before the cookie drops.
            unsafe { close(bus.as_ptr()) };
        }
    }
}

impl Scope {
    fn send(&self, node: u64, code: u32, detail: &CStr, value: i32, child: u64) {
        if let Some(bus) = self.bus {
            // SAFETY: the bus is live; C copies the arguments into a bus event.
            unsafe { changed(bus.as_ptr(), node, code, detail.as_ptr(), value, child) };
        }
    }

    fn forget(&self, id: usize) {
        let mut registry = self.registry.lock().unwrap();
        let root = registry.remove_root(id);
        let gone = registry.retire_missing(id, &[]);
        drop(registry);
        if let Some(root) = root {
            self.send(ROOT, 2, c"remove", -1, root);
        }
        for path in gone {
            self.send(path, 3, c"", 0, 0);
        }
    }
}

impl Transport {
    pub(super) fn new(application_name: &str) -> Self {
        let application_name = text(application_name.into());
        let app = AppContext::new(Some(application_name.to_string_lossy().into_owned()));
        let registry = Box::new(Mutex::new(Registry {
            application_name,
            ..Registry::default()
        }));
        // SAFETY: the boxed cookie has a stable address through close/join.
        let bus =
            NonNull::new(unsafe { open((&*registry as *const Mutex<Registry>).cast(), &HOOKS) });
        Self {
            scope: Rc::new(Scope { bus, registry, app }),
        }
    }

    pub(super) fn window<A>(
        &self,
        action_handler: A,
        request_snapshot: impl FnOnce(&A),
    ) -> Window<A> {
        if self.scope.bus.is_some() {
            request_snapshot(&action_handler);
        }
        Window {
            scope: self.scope.clone(),
            action_handler: Some(action_handler),
            common: None,
            bounds: None,
            layout_changed: false,
            text_deltas: TextDeltas::default(),
        }
    }
}

pub(super) struct Window<A> {
    scope: Rc<Scope>,
    action_handler: Option<A>,
    common: Option<Adapter>,
    bounds: Option<WindowBounds>,
    layout_changed: bool,
    text_deltas: TextDeltas,
}

impl<A: ActionHandler + Send + 'static> Window<A> {
    pub(super) fn bounds(&mut self, rect: Rect) {
        self.bounds = Some(WindowBounds::new(rect, rect));
        self.layout_changed = true;
    }

    /// The platform owner supplies a retained snapshot only on demand. This
    /// transport has no dependency on the native window or its painter.
    pub(super) fn update(
        &mut self,
        focused: bool,
        changed: bool,
        snapshot: impl FnOnce() -> Option<TreeUpdate>,
    ) {
        if self.scope.bus.is_none() {
            return;
        }
        let force = std::mem::take(&mut self.layout_changed);
        let adapter = if let Some(adapter) = &mut self.common {
            let focus = adapter.is_window_focused() != focused;
            if !force && !focus && !changed {
                return;
            }
            if let Some(update) = snapshot() {
                adapter.update(update);
            }
            if focus {
                adapter.update_window_focus_state(focused);
            }
            if force && let Some(bounds) = self.bounds {
                adapter.set_root_window_bounds(bounds);
            }
            adapter
        } else {
            let Some(tree) = snapshot() else {
                return;
            };
            self.common.insert(Adapter::new(
                &self.scope.app,
                self.text_deltas.clone(),
                tree,
                focused,
                self.bounds.unwrap_or_default(),
                self.action_handler.take().expect("initial action handler"),
            ))
        };
        publish(&self.scope, adapter, self.bounds.is_some());
        self.text_deltas.publish(&self.scope, adapter.id());
    }
}

impl<A> Drop for Window<A> {
    fn drop(&mut self) {
        if let Some(adapter) = self.common.take() {
            self.scope.forget(adapter.id());
        }
    }
}

// Reuse AccessKit's text delta semantics, including scalar offsets and the
// exact removed/inserted substrings. Dispatch only after publishing the tree.
#[derive(Default, Clone)]
struct TextDeltas(Arc<Mutex<Vec<TextDelta>>>);

struct TextDelta {
    target: FullNodeId,
    kind: u32,
    offset: i32,
    length: i32,
    content: String,
}

impl TextDeltas {
    fn publish(&self, scope: &Scope, adapter: usize) {
        let deltas = std::mem::take(&mut *self.0.lock().unwrap());
        for d in deltas {
            let key = {
                let registry = scope.registry.lock().unwrap();
                registry
                    .live_record(adapter, d.target)
                    .filter(|(_, node)| node.interfaces & TEXT != 0)
                    .map(|(key, _)| key)
            };
            if let Some(key) = key {
                scope.send(key, d.kind, &text(d.content), d.offset, d.length as u64);
            }
        }
    }
}

impl AdapterCallback for TextDeltas {
    fn register_interfaces(&self, _: &Adapter, _: FullNodeId, _: InterfaceSet) {}
    fn unregister_interfaces(&self, _: &Adapter, _: FullNodeId, _: InterfaceSet) {}
    fn emit_event(&self, _: &Adapter, event: ModelEvent) {
        let ModelEvent::Object {
            target: NodeIdOrRoot::Node(target),
            event,
        } = event
        else {
            return;
        };
        let (kind, offset, length, content) = match event {
            ObjectEvent::TextInserted {
                start_index,
                length,
                content,
            } => (6, start_index, length, content),
            ObjectEvent::TextRemoved {
                start_index,
                length,
                content,
            } => (7, start_index, length, content),
            ObjectEvent::CaretMoved(offset) => (8, offset, 0, String::new()),
            ObjectEvent::TextSelectionChanged => (9, 0, 0, String::new()),
            _ => return,
        };
        self.0.lock().unwrap().push(TextDelta {
            target,
            kind,
            offset,
            length,
            content,
        });
    }
}

// The bus owns a query record throughout each callback. No widget state is
// touched on the GIO thread, and only committed, non-password text is exposed.
unsafe extern "C" fn text_measure(record: *const Record, measure: u32) -> i32 {
    let record = unsafe { &*record };
    let Some(node) = record.text_node(TEXT) else {
        return -1;
    };
    match measure {
        0 => node.character_count(),
        1 => node.caret_offset(),
        _ => node.n_selections(),
    }
    .unwrap_or(-1)
}

unsafe extern "C" fn text_selection(record: *const Record, index: i32, out: *mut i32) {
    let record = unsafe { &*record };
    let (start, end) = record
        .text_node(TEXT)
        .and_then(|node| node.selection(index).ok())
        .unwrap_or((-1, -1));
    // SAFETY: the caller supplies a two-element buffer.
    unsafe { out.cast::<[i32; 2]>().write([start, end]) };
}

unsafe extern "C" fn read_text(
    record: *const Record,
    start: i32,
    end: i32,
    sink: TextSink,
    data: *mut c_void,
) {
    let record = unsafe { &*record };
    let Some(value) = record
        .text_node(TEXT)
        .and_then(|node| node.text(0, -1).ok())
    else {
        return;
    };
    let Some(value) = scalar_slice(&value, start, end).and_then(|text| CString::new(text).ok())
    else {
        return;
    };
    // SAFETY: the synchronous sink copies the bytes before value is dropped.
    unsafe { sink(data, value.as_ptr()) };
}

// A read range is measured in scalars, not in the larger grapheme units that
// the model uses for caret/selection. A read cannot move the caret into a cluster.
fn scalar_slice(text: &str, start: i32, end: i32) -> Option<&str> {
    let start = usize::try_from(start).ok()?;
    let mut indices = text
        .char_indices()
        .map(|(index, _)| index)
        .chain([text.len()]);
    let from = indices.nth(start)?;
    let to = if end == -1 {
        text.len()
    } else {
        let length = usize::try_from(end).ok()?.checked_sub(start)?;
        if length == 0 {
            from
        } else {
            indices.nth(length - 1)?
        }
    };
    text.get(from..to)
}

unsafe extern "C" fn replace_text(record: *const Record, value: *const c_char) -> c_int {
    let record = unsafe { &*record };
    let Some(node) = record.text_node(EDITABLE_TEXT) else {
        return 0;
    };
    // SAFETY: the pointer is borrowed from a GVariant string for this call.
    let Ok(value) = unsafe { CStr::from_ptr(value) }.to_str() else {
        return 0;
    };
    node.set_text_contents(value).unwrap_or(false).into()
}

impl Record {
    fn text_node(&self, interface: u32) -> Option<&PlatformNode> {
        self.node
            .as_ref()
            .filter(|_| self.interfaces & interface != 0 && self.role != Role::PasswordText)
    }
}

fn text(value: String) -> CString {
    CString::new(value).unwrap_or_default()
}

// These interfaces are already computed in AccessKit's cache record. Do not
// resolve the same live node again for each capability we expose on the bus.
fn wire_interfaces(interfaces: InterfaceSet, role: Role, read_only: bool) -> u32 {
    let mut flags = 0;
    for (interface, bit) in [
        (Interface::Action, ACTION),
        (Interface::Component, COMPONENT),
        (Interface::Selection, SELECTION),
        (Interface::Value, VALUE),
    ] {
        if interfaces.contains(interface) {
            flags |= bit;
        }
    }
    if role != Role::PasswordText && interfaces.contains(Interface::Text) {
        flags |= TEXT;
        if !read_only && interfaces.contains(Interface::EditableText) {
            flags |= EDITABLE_TEXT;
        }
    }
    flags
}

fn publish(scope: &Scope, adapter: &Adapter, screen: bool) {
    let id = adapter.id();
    let root = adapter.root_id();
    let mut pending = vec![adapter.platform_node(root)];
    let mut snapshot = Vec::new();
    while let Some(node) = pending.pop() {
        let Ok(data) = node.cache_node() else {
            continue;
        };
        let children: Vec<_> = node.map_children(|id| id).unwrap_or_default();
        pending.extend(children.iter().map(|&id| node.relative(id)));
        let flags = wire_interfaces(
            data.interfaces,
            data.role,
            data.states.contains(State::ReadOnly),
        );
        let cname = if flags & ACTION != 0 {
            node.action_name(0).unwrap_or_default()
        } else {
            String::new()
        };
        let numbers = if flags & VALUE != 0 {
            [
                node.minimum_value().unwrap_or(f64::MIN),
                node.maximum_value().unwrap_or(f64::MAX),
                node.minimum_increment().unwrap_or(0.),
                node.current_value().unwrap_or(0.),
            ]
        } else {
            [0.; 4]
        };
        snapshot.push((
            data.id,
            data.parent,
            children,
            Record {
                parent: ROOT,
                states: data.states,
                title: text(data.name),
                description: text(data.description),
                action: text(cname),
                role_name: text(node.localized_role_name().unwrap_or_default()),
                children: Vec::new(),
                role: data.role,
                index: data.index_in_parent,
                interfaces: flags,
                screen,
                numbers,
                node: Some(node),
            },
        ));
    }
    let mut changes = Vec::new();
    let mut registry = scope.registry.lock().unwrap();
    let root_key = registry.key(id, root);
    if let Some(rank) = registry.publish_root(id, root_key) {
        changes.push((ROOT, 2, c"add".into(), rank as i32, root_key));
    }
    let mut seen = Vec::with_capacity(snapshot.len());
    for (node, parent, children, mut record) in snapshot {
        let key = registry.key(id, node);
        seen.push(key);
        if let NodeIdOrRoot::Node(parent) = parent {
            record.parent = registry.key(id, parent);
        }
        record.children = children
            .into_iter()
            .map(|child| registry.key(id, child))
            .collect();
        if let Some(previous) = registry.record(key) {
            if previous.title != record.title {
                changes.push((key, 1, record.title.clone(), 0, 0));
            }
            if previous.numbers[3] != record.numbers[3] {
                changes.push((key, 4, c"".into(), 0, record.numbers[3].to_bits()));
            }
            for state in previous.states.iter().chain(record.states.iter()) {
                let active = record.states.contains(state);
                if active != previous.states.contains(state) {
                    changes.push((
                        key,
                        0,
                        text(state.to_static_str().into()),
                        i32::from(active),
                        0,
                    ));
                    if state == accesskit_atspi_common::State::Selected && record.parent != ROOT {
                        changes.push((record.parent, 5, c"".into(), 0, 0));
                    }
                }
            }
            if previous.children != record.children {
                for &child in &previous.children {
                    changes.push((key, 2, c"remove".into(), -1, child));
                }
                for (rank, &child) in record.children.iter().enumerate() {
                    changes.push((key, 2, c"add".into(), rank as i32, child));
                }
            }
        }
        registry.set_record(key, record);
    }
    seen.sort_unstable();
    for key in registry.retire_missing(id, &seen) {
        changes.push((key, 3, c"".into(), 0, 0));
    }
    drop(registry);
    for (key, code, detail, value, child) in changes {
        scope.send(key, code, &detail, value, child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::MaybeUninit;

    #[test]
    fn cached_interfaces_keep_gio_subset_and_text_privacy() {
        let mut interfaces = InterfaceSet::new(Interface::Accessible);
        for interface in [
            Interface::Action,
            Interface::Component,
            Interface::Selection,
            Interface::Value,
            Interface::Text,
            Interface::EditableText,
            Interface::Hyperlink,
        ] {
            interfaces.insert(interface);
        }
        let common = ACTION | COMPONENT | SELECTION | VALUE;
        assert_eq!(
            wire_interfaces(interfaces, Role::Text, false),
            common | TEXT | EDITABLE_TEXT
        );
        assert_eq!(wire_interfaces(interfaces, Role::Text, true), common | TEXT);
        assert_eq!(
            wire_interfaces(interfaces, Role::PasswordText, false),
            common
        );
        let orphan_editor = InterfaceSet::new(Interface::EditableText);
        assert_eq!(wire_interfaces(orphan_editor, Role::Text, false), 0);
    }

    #[test]
    fn root_children_stay_in_window_order_across_publication_and_removal() {
        let mut registry = Registry::default();
        assert_eq!(registry.publish_root(9, 101), Some(0));
        assert_eq!(registry.publish_root(1, 102), Some(0));
        assert_eq!(registry.publish_root(5, 103), Some(1));
        assert_eq!(registry.root().children, [102, 103, 101]);
        assert_eq!(registry.publish_root(5, 104), None);
        assert_eq!(registry.remove_root(5), Some(104));
        assert_eq!(registry.remove_root(5), None);
        assert_eq!(registry.root().children, [102, 101]);
        assert_eq!(registry.publish_root(11, 105), Some(2));
        assert_eq!(registry.root().children, [102, 101, 105]);
    }

    #[test]
    fn text_slice_preserves_scalar_offsets_and_rejects_invalid_ranges() {
        let sample = "前👩‍💻e\u{301}";
        assert_eq!(scalar_slice(sample, 2, 3), Some("\u{200d}"));
        assert_eq!(scalar_slice(sample, 4, -1), Some("e\u{301}"));
        assert_eq!(scalar_slice(sample, 6, -1), Some(""));
        assert_eq!(scalar_slice(sample, 6, 6), Some(""));
        for (start, end) in [(-1, 4), (4, 2), (0, -2), (0, 7), (7, -1)] {
            assert_eq!(scalar_slice(sample, start, end), None);
        }
    }

    #[test]
    fn batched_retirement_keeps_other_live_slots_in_order() {
        let mut registry = Registry::default();
        let keys = std::array::from_fn::<_, 12, _>(|_| {
            reserve_record(&mut registry.next, &mut registry.nodes)
        });
        // Placeholder references cannot be opened before publication.
        assert!(registry.record(keys[1]).is_none());
        for &key in &keys {
            registry.set_record(key, registry.root());
        }
        let retired = [keys[0], keys[4], keys[5], keys[11]];
        registry.remove_records(&retired);
        for key in keys {
            assert_eq!(registry.record(key).is_none(), retired.contains(&key));
        }
        assert_eq!(registry.nodes.len(), 8);
        assert!(reserve_record(&mut registry.next, &mut registry.nodes) > keys[11]);
    }

    #[test]
    fn foreign_query_record_survives_replacement_and_retirement() {
        let registry = Mutex::new(Registry::default());
        let cookie = &raw const registry;
        let key = {
            let mut registry = registry.lock().unwrap();
            let mut old = registry.root();
            old.title = c"original".into();
            old.children = vec![9, 12];
            let Registry { next, nodes, .. } = &mut *registry;
            let key = reserve_record(next, nodes);
            registry.set_record(key, old);
            key
        };
        let mut wire = MaybeUninit::uninit();
        // SAFETY: the cookie and output are live; explicit release below.
        let borrowed = unsafe { query(cookie, key, wire.as_mut_ptr()) };
        assert!(!borrowed.is_null());
        {
            let mut registry = registry.lock().unwrap();
            let mut replacement = registry.root();
            replacement.title = c"replacement".into();
            registry.set_record(key, replacement);
            registry.remove_records(&[key]);
            let Registry { next, nodes, .. } = &mut *registry;
            let next_key = reserve_record(next, nodes);
            assert!(next_key > key);
            let fresh = registry.root();
            registry.set_record(next_key, fresh);
        }
        // SAFETY: non-null query initialized the Wire and the retained record
        // still owns the string and child array, even though the registry does not.
        unsafe {
            let wire = wire.assume_init();
            assert_eq!(CStr::from_ptr(wire.title), c"original");
            assert_eq!(
                std::slice::from_raw_parts(wire.children, wire.child_count),
                [9, 12]
            );
            release(borrowed);
            assert!(query(cookie, key, MaybeUninit::uninit().as_mut_ptr()).is_null());
            assert_eq!(act(cookie, key, 0), 0);
        }
    }

    #[test]
    fn inactive_transport_does_not_run_the_platform_snapshot() {
        struct UnusedAction;
        impl ActionHandler for UnusedAction {
            fn do_action(&mut self, _: accesskit::ActionRequest) {
                panic!("inactive transport has no action to deliver");
            }
        }

        let transport = Transport {
            scope: Rc::new(Scope {
                bus: None,
                registry: Box::new(Mutex::new(Registry::default())),
                app: AppContext::new(None),
            }),
        };
        let mut window = transport.window(UnusedAction, |_| panic!("no active bus"));
        window.update(true, true, || panic!("no active bus"));
        assert!(window.common.is_none());
        assert!(window.action_handler.is_some());
    }
}
