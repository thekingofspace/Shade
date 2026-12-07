use std::ffi::{CStr, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Arc;

use mlua::{AnyUserData, Function, Lua, MultiValue, Table, Value, ffi};

use crate::alloc::{Class, Component, Core, Fault, Item, Kind, MAX_LANES, Store, ValueFault, number_text};

pub(crate) const NODE_TAG: c_int = 87;
const STATE_TAG: c_int = 88;

const UP_VIEWS: c_int = 1;
const UP_STATE: c_int = 2;
const UP_MAKERS: c_int = 3;
const UP_DECODERS: c_int = 4;
const UP_METHODS: c_int = 5;
const UP_ASSIGN: c_int = 6;
const BASE_UPVALUES: c_int = 6;
const UP_ARRAY_NEXT: c_int = 7;
const UP_RECORD_NEXT: c_int = 8;
const META_UPVALUES: c_int = 8;

const DEAD: &str = "attempt to use a deallocated Alloc buffer";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Count {
    Root,
    Fixed(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum View {
    Array { item: Item, base: usize, stride: usize, count: Count },
    Record { record: u32, base: usize },
}

pub(crate) struct Node {
    pub core: Arc<Core>,
    pub view: View,
    pub root: bool,
}

const _: () = assert!(std::mem::align_of::<Node>() <= 8);
const _: () = assert!(std::mem::align_of::<RawState>() <= 8);

impl Node {
    pub(crate) fn len(&self, store: &Store) -> usize {
        match self.view {
            View::Array { count: Count::Root, .. } => store.count,
            View::Array { count: Count::Fixed(count), .. } => count,
            View::Record { .. } => 0,
        }
    }

    pub(crate) fn item(&self) -> Item {
        match self.view {
            View::Array { item, .. } => item,
            View::Record { record, .. } => Item::Record(record),
        }
    }
}

pub(crate) type One = fn(&Lua, &Node, MultiValue) -> mlua::Result<MultiValue>;
pub(crate) type Two = fn(&Lua, &Node, &Node, MultiValue) -> mlua::Result<MultiValue>;

#[derive(Clone, Copy)]
pub(crate) enum Call {
    One(One),
    Two(Two),
    IsAlive,
}

pub(crate) struct MethodSpec {
    pub name: &'static str,
    pub label: &'static str,
    pub call: Call,
    pub dead_ok: bool,
    pub method: bool,
}

pub(crate) struct Bridge {
    pub makers: Table,
    pub decoders: Table,
    pub methods: Vec<MethodSpec>,
    pub assign: One,
    pub copy: Two,
    pub pins: Table,
}

struct MethodSlot {
    key: usize,
    label: &'static str,
    index: c_int,
    nodes: u32,
    dead_ok: bool,
    alive: bool,
}

struct RawState {
    methods: Vec<MethodSlot>,
    components: Vec<Vec<(usize, &'static Component)>>,
    copy: c_int,
}

#[derive(Clone, Copy)]
enum Key {
    Number(f64),
    Name(usize),
    Other(c_int),
}

#[derive(Clone, Copy)]
enum Incoming {
    Number(f64),
    Boolean(bool),
    Table,
    Node,
    Other(c_int),
}

enum Slot {
    Scalar(Kind, usize),
    Child(View),
}

enum Got {
    Number(f64),
    Boolean(bool),
    Data(Kind, [f32; MAX_LANES]),
    Child(View),
}

enum Put {
    Done,
    Data(Kind, usize),
    Child(View),
}

enum Miss {
    Fault(Fault),
    Range(f64, usize),
    Whole(f64),
    Field,
    Column(Item),
    Key(c_int),
    Numbered,
    Value(Kind, Incoming),
    Number(Kind, f64, ValueFault),
    Panic,
}

impl From<Fault> for Miss {
    fn from(fault: Fault) -> Self {
        Miss::Fault(fault)
    }
}

fn guarded<R>(f: impl FnOnce() -> Result<R, Miss>) -> Result<R, Miss> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(Err(Miss::Panic))
}

unsafe fn fail(l: *mut ffi::lua_State, message: &str) -> ! {
    let mut text: Vec<u8> = message.bytes().filter(|byte| *byte != 0).collect();
    text.push(0);
    unsafe { ffi::luaL_error(l, c"%s".as_ptr(), text.as_ptr() as *const c_char) }
}

#[inline]
unsafe fn node_at<'a>(l: *mut ffi::lua_State, index: c_int) -> Option<&'a Node> {
    unsafe { (ffi::lua_touserdatatagged(l, index, NODE_TAG) as *const Node).as_ref() }
}

#[inline]
unsafe fn self_node<'a>(l: *mut ffi::lua_State) -> &'a Node {
    unsafe {
        match node_at(l, 1) {
            Some(node) => node,
            None => fail(l, "expected an Alloc buffer"),
        }
    }
}

unsafe fn state_for<'a>(l: *mut ffi::lua_State, key: Key) -> Option<&'a RawState> {
    match key {
        Key::Name(_) => Some(unsafe { raw_state(l) }),
        _ => None,
    }
}

unsafe fn raw_state<'a>(l: *mut ffi::lua_State) -> &'a RawState {
    unsafe {
        match (ffi::lua_touserdatatagged(l, ffi::lua_upvalueindex(UP_STATE), STATE_TAG) as *const RawState).as_ref() {
            Some(state) => state,
            None => fail(l, "internal Alloc error: missing state"),
        }
    }
}

#[inline]
unsafe fn key_at(l: *mut ffi::lua_State, index: c_int) -> Key {
    unsafe {
        match ffi::lua_type(l, index) {
            ffi::LUA_TNUMBER => Key::Number(ffi::lua_tonumberx(l, index, ptr::null_mut())),
            ffi::LUA_TSTRING => Key::Name(ffi::lua_tolstring(l, index, ptr::null_mut()) as usize),
            other => Key::Other(other),
        }
    }
}

#[inline]
unsafe fn incoming_at(l: *mut ffi::lua_State, index: c_int) -> Incoming {
    unsafe {
        match ffi::lua_type(l, index) {
            ffi::LUA_TNUMBER => Incoming::Number(ffi::lua_tonumberx(l, index, ptr::null_mut())),
            ffi::LUA_TBOOLEAN => Incoming::Boolean(ffi::lua_toboolean(l, index) != 0),
            ffi::LUA_TTABLE => Incoming::Table,
            ffi::LUA_TUSERDATA if node_at(l, index).is_some() => Incoming::Node,
            other => Incoming::Other(other),
        }
    }
}

unsafe fn text_at(l: *mut ffi::lua_State, index: c_int) -> String {
    unsafe {
        if ffi::lua_type(l, index) != ffi::LUA_TSTRING {
            return String::new();
        }
        let mut len = 0usize;
        let data = ffi::lua_tolstring(l, index, &mut len);
        if data.is_null() {
            return String::new();
        }
        String::from_utf8_lossy(std::slice::from_raw_parts(data as *const u8, len)).into_owned()
    }
}

unsafe fn type_name(l: *mut ffi::lua_State, kind: c_int) -> String {
    unsafe {
        let name = ffi::lua_typename(l, kind);
        if name.is_null() { String::from("value") } else { CStr::from_ptr(name).to_string_lossy().into_owned() }
    }
}

unsafe fn userdata_name(l: *mut ffi::lua_State, index: c_int) -> String {
    unsafe {
        if ffi::luaL_getmetafield(l, index, c"__type".as_ptr()) == ffi::LUA_TNIL {
            return String::from("userdata");
        }
        let name = text_at(l, -1);
        ffi::lua_settop(l, -2);
        if name.is_empty() { String::from("userdata") } else { name }
    }
}

unsafe fn incoming_name(l: *mut ffi::lua_State, incoming: Incoming, index: c_int) -> String {
    match incoming {
        Incoming::Number(_) => "number".into(),
        Incoming::Boolean(_) => "boolean".into(),
        Incoming::Table => "table".into(),
        Incoming::Node => "Alloc".into(),
        Incoming::Other(ffi::LUA_TUSERDATA) => unsafe { userdata_name(l, index) },
        Incoming::Other(kind) => unsafe { type_name(l, kind) },
    }
}

fn short(core: &Core, item: Item) -> String {
    match item {
        Item::Scalar(kind) => kind.name().to_string(),
        other => core.layout.describe(other),
    }
}

unsafe fn fail_miss(l: *mut ffi::lua_State, node: &Node, miss: Miss, key: c_int) -> ! {
    let message = match miss {
        Miss::Fault(fault) => fault.message().to_string(),
        Miss::Range(index, len) => format!("index {} is out of range for an Alloc array of {len} elements", number_text(index)),
        Miss::Whole(index) => format!("Alloc arrays are indexed by whole numbers from 1, got {}", number_text(index)),
        Miss::Field => format!("{} is not a field of this Alloc record", unsafe { text_at(l, key) }),
        Miss::Column(item) => format!("{} is not a column of this Alloc array of {}", unsafe { text_at(l, key) }, short(&node.core, item)),
        Miss::Key(kind) => format!("Alloc buffers can't be indexed with a {}", unsafe { type_name(l, kind) }),
        Miss::Numbered => format!("Alloc records are indexed by field name, not by number ({})", short(&node.core, node.item())),
        Miss::Value(kind, incoming) => format!("{} expects a {}, got {}", kind.item_name(), kind.value_type(), unsafe { incoming_name(l, incoming, 3) }),
        Miss::Number(kind, value, ValueFault::NotInteger) => format!("{} expects a whole number, got {}", kind.item_name(), number_text(value)),
        Miss::Number(kind, value, ValueFault::Range { min, max }) => {
            format!("{} is out of range for {} ({} to {})", number_text(value), kind.item_name(), number_text(min), number_text(max))
        }
        Miss::Panic => "internal Alloc error".to_string(),
    };
    unsafe { fail(l, &message) }
}

#[inline]
fn place(core: &Core, item: Item, at: usize) -> Slot {
    match item {
        Item::Scalar(kind) => Slot::Scalar(kind, at),
        Item::Record(record) => Slot::Child(View::Record { record, base: at }),
        Item::Array(id) => {
            let (element, stride, count) = core.layout.array(id).map_or((item, 0, 0), |array| (array.item, array.stride, array.count));
            Slot::Child(View::Array { item: element, base: at, stride, count: Count::Fixed(count) })
        }
    }
}

fn column(core: &Core, state: Option<&RawState>, item: Item, key: usize) -> Option<(Item, usize)> {
    match item {
        Item::Record(record) => core.layout.field(record, key).map(|field| (field.item, field.offset)),
        Item::Scalar(kind) => state?
            .components
            .get(kind.index())?
            .iter()
            .find(|(pinned, _)| *pinned == key)
            .map(|(_, component)| (Item::Scalar(component.kind), component.offset)),
        Item::Array(_) => None,
    }
}

#[inline]
fn bad_index(index: f64, len: usize) -> Miss {
    if index.fract() != 0.0 || index.is_nan() { Miss::Whole(index) } else { Miss::Range(index, len) }
}

#[inline]
fn resolve(core: &Core, state: Option<&RawState>, view: View, len: usize, key: Key) -> Result<Slot, Miss> {
    match view {
        View::Array { item, base, stride, count } => match key {
            Key::Number(index) => {
                let position = index as usize;
                if position == 0 || position > len || position as f64 != index {
                    return Err(bad_index(index, len));
                }
                let at = base.wrapping_add((position - 1).wrapping_mul(stride));
                Ok(place(core, item, at))
            }
            Key::Name(key) => match column(core, state, item, key) {
                Some((inner, offset)) => Ok(Slot::Child(View::Array { item: inner, base: base.wrapping_add(offset), stride, count })),
                None => Err(Miss::Column(item)),
            },
            Key::Other(kind) => Err(Miss::Key(kind)),
        },
        View::Record { record, base } => match key {
            Key::Name(key) => core.layout.field(record, key).map(|field| place(core, field.item, base.wrapping_add(field.offset))).ok_or(Miss::Field),
            Key::Number(_) => Err(Miss::Numbered),
            Key::Other(kind) => Err(Miss::Key(kind)),
        },
    }
}

#[inline]
fn fetch(store: &Store, slot: Slot) -> Result<Got, Miss> {
    match slot {
        Slot::Child(view) => Ok(Got::Child(view)),
        Slot::Scalar(kind, at) => match kind.class() {
            Class::Boolean => store.bytes.get(at).map(|byte| Got::Boolean(*byte != 0)),
            Class::Data => kind.decode_lanes(&store.bytes, at).map(|lanes| Got::Data(kind, lanes)),
            _ => kind.decode_number(&store.bytes, at).map(Got::Number),
        }
        .ok_or(Miss::Fault(Fault::Bounds)),
    }
}

#[inline]
fn lookup(node: &Node, state: Option<&RawState>, key: Key) -> Result<Got, Miss> {
    node.core.read(|store| fetch(store, resolve(&node.core, state, node.view, node.len(store), key)?))?
}

#[inline]
fn assign_scalar(store: &mut Store, kind: Kind, at: usize, incoming: Incoming) -> Result<Put, Miss> {
    match (kind.class(), incoming) {
        (Class::Data, _) => Ok(Put::Data(kind, at)),
        (Class::Boolean, Incoming::Boolean(value)) => {
            *store.bytes.get_mut(at).ok_or(Fault::Bounds)? = value as u8;
            Ok(Put::Done)
        }
        (Class::Boolean, other) => Err(Miss::Value(kind, other)),
        (_, Incoming::Number(value)) => {
            let (bits, size) = kind.encode_number(value).map_err(|fault| Miss::Number(kind, value, fault))?;
            let slot = store.bytes.get_mut(at..).and_then(|rest| rest.get_mut(..size)).ok_or(Fault::Bounds)?;
            slot.copy_from_slice(&bits[..size]);
            Ok(Put::Done)
        }
        (_, other) => Err(Miss::Value(kind, other)),
    }
}

#[inline]
fn store_value(node: &Node, state: Option<&RawState>, key: Key, incoming: Incoming) -> Result<Put, Miss> {
    node.core.write(|store| match resolve(&node.core, state, node.view, node.len(store), key)? {
        Slot::Child(view) => Ok(Put::Child(view)),
        Slot::Scalar(kind, at) => assign_scalar(store, kind, at, incoming),
    })?
}

fn view_key(core: &Arc<Core>, view: &View) -> *mut c_void {
    let mix = |hash: u64, value: u64| (hash ^ value).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    let item_code = |item: Item| match item {
        Item::Scalar(kind) => kind.index() as u64,
        Item::Record(id) => (1 << 40) | id as u64,
        Item::Array(id) => (2 << 40) | id as u64,
    };
    let mut hash = mix(0x51_7CC1_B727_220A, Arc::as_ptr(core) as usize as u64);
    match *view {
        View::Array { item, base, stride, count } => {
            hash = mix(hash, 1);
            hash = mix(hash, item_code(item));
            hash = mix(hash, base as u64);
            hash = mix(hash, stride as u64);
            hash = mix(hash, match count {
                Count::Root => u64::MAX,
                Count::Fixed(count) => count as u64,
            });
        }
        View::Record { record, base } => {
            hash = mix(hash, 2);
            hash = mix(hash, record as u64);
            hash = mix(hash, base as u64);
        }
    }
    hash as usize as *mut c_void
}

unsafe fn new_node(l: *mut ffi::lua_State, node: Node) {
    unsafe {
        let data = ffi::lua_newuserdatataggedwithmetatable(l, std::mem::size_of::<Node>(), NODE_TAG) as *mut Node;
        ptr::write(data, node);
    }
}

#[inline]
unsafe fn push_view(l: *mut ffi::lua_State, parent: &Node, view: View) {
    unsafe {
        let key = view_key(&parent.core, &view);
        ffi::lua_pushlightuserdata(l, key);
        ffi::lua_rawget(l, ffi::lua_upvalueindex(UP_VIEWS));
        if let Some(found) = node_at(l, -1)
            && !found.root
            && found.view == view
            && Arc::ptr_eq(&found.core, &parent.core)
        {
            return;
        }
        ffi::lua_settop(l, -2);
        new_node(l, Node { core: parent.core.clone(), view, root: false });
        ffi::lua_pushlightuserdata(l, key);
        ffi::lua_pushvalue(l, -2);
        ffi::lua_rawset(l, ffi::lua_upvalueindex(UP_VIEWS));
    }
}

unsafe fn make(l: *mut ffi::lua_State, kind: Kind, lanes: &[f32; MAX_LANES]) {
    unsafe {
        let count = kind.lanes().min(MAX_LANES);
        ffi::lua_rawgeti(l, ffi::lua_upvalueindex(UP_MAKERS), (kind.index() + 1) as _);
        for lane in &lanes[..count] {
            ffi::lua_pushnumber(l, *lane as f64);
        }
        ffi::lua_call(l, count as c_int, 1);
    }
}

#[inline]
unsafe fn push_got(l: *mut ffi::lua_State, node: &Node, got: Got) {
    unsafe {
        match got {
            Got::Number(value) => ffi::lua_pushnumber(l, value),
            Got::Boolean(value) => ffi::lua_pushboolean(l, value as c_int),
            Got::Data(kind, lanes) => make(l, kind, &lanes),
            Got::Child(view) => push_view(l, node, view),
        }
    }
}

#[inline(always)]
fn element_at(store: &Store, base: usize, stride: usize, count: Count, index: f64) -> Result<usize, Miss> {
    let len = match count {
        Count::Root => store.count,
        Count::Fixed(count) => count,
    };
    let position = index as usize;
    if position == 0 || position > len || position as f64 != index {
        return Err(bad_index(index, len));
    }
    Ok(base.wrapping_add((position - 1).wrapping_mul(stride)))
}

#[inline(always)]
fn quick_slot(node: &Node, key: Key) -> Option<Fast> {
    match (node.view, key) {
        (View::Array { item: Item::Scalar(kind), base, stride, count }, Key::Number(index)) if kind.is_number() => {
            Some(Fast::Number(kind, Quick::Element(base, stride, count, index)))
        }
        (View::Record { record, base }, Key::Name(name)) => {
            let field = node.core.layout.field(record, name)?;
            let at = base.wrapping_add(field.offset);
            match field.item {
                Item::Scalar(kind) if kind.is_number() => Some(Fast::Number(kind, Quick::Field(at))),
                Item::Scalar(_) => None,
                item => match place(&node.core, item, at) {
                    Slot::Child(view) => Some(Fast::Child(view)),
                    Slot::Scalar(..) => None,
                },
            }
        }
        _ => None,
    }
}

enum Fast {
    Number(Kind, Quick),
    Child(View),
}

#[derive(Clone, Copy)]
enum Quick {
    Element(usize, usize, Count, f64),
    Field(usize),
}

#[inline(always)]
fn quick_offset(store: &Store, quick: Quick) -> Result<usize, Miss> {
    match quick {
        Quick::Element(base, stride, count, index) => element_at(store, base, stride, count, index),
        Quick::Field(at) => Ok(at),
    }
}

unsafe extern "C-unwind" fn index(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let node = self_node(l);
        let key = key_at(l, 2);
        match quick_slot(node, key) {
            Some(Fast::Number(kind, quick)) => {
                let read = node.core.read(|store| kind.decode_number(&store.bytes, quick_offset(store, quick)?).ok_or(Miss::Fault(Fault::Bounds)));
                match read {
                    Ok(Ok(value)) => {
                        ffi::lua_pushnumber(l, value);
                        return 1;
                    }
                    Ok(Err(miss)) => fail_miss(l, node, miss, 2),
                    Err(fault) => fail_miss(l, node, Miss::Fault(fault), 2),
                }
            }
            Some(Fast::Child(view)) => {
                if !node.core.alive() {
                    fail(l, DEAD);
                }
                push_view(l, node, view);
                return 1;
            }
            None => {}
        }
        let state = state_for(l, key);
        match guarded(|| lookup(node, state, key)) {
            Ok(got) => {
                push_got(l, node, got);
                1
            }
            Err(miss) => fail_miss(l, node, miss, 2),
        }
    }
}

unsafe fn write_data(l: *mut ffi::lua_State, node: &Node, kind: Kind, at: usize, value: c_int) {
    unsafe {
        let count = kind.lanes().min(MAX_LANES);
        let top = ffi::lua_gettop(l);
        ffi::lua_rawgeti(l, ffi::lua_upvalueindex(UP_DECODERS), (kind.index() + 1) as _);
        ffi::lua_pushvalue(l, value);
        ffi::lua_call(l, 1, count as c_int);
        let mut lanes = [0f32; MAX_LANES];
        for (offset, lane) in lanes[..count].iter_mut().enumerate() {
            *lane = ffi::lua_tonumberx(l, top + 1 + offset as c_int, ptr::null_mut()) as f32;
        }
        ffi::lua_settop(l, top);
        let written = guarded(|| {
            node.core.write(|store| {
                let slot = store.bytes.get_mut(at..).and_then(|rest| rest.get_mut(..count * 4)).ok_or(Miss::Fault(Fault::Bounds))?;
                kind.encode_lanes(&lanes, slot);
                Ok(())
            })?
        });
        if let Err(miss) = written {
            fail_miss(l, node, miss, 2);
        }
    }
}

unsafe fn assign_child(l: *mut ffi::lua_State, node: &Node, view: View, incoming: Incoming, value: c_int) {
    unsafe {
        match incoming {
            Incoming::Table => {
                push_view(l, node, view);
                let child = ffi::lua_touserdatatagged(l, -1, NODE_TAG);
                ffi::lua_pushvalue(l, ffi::lua_upvalueindex(UP_ASSIGN));
                ffi::lua_pushlightuserdata(l, child);
                ffi::lua_pushvalue(l, value);
                ffi::lua_pushvalue(l, 2);
                ffi::lua_call(l, 3, 0);
                ffi::lua_settop(l, -2);
            }
            Incoming::Node => {
                push_view(l, node, view);
                let child = ffi::lua_touserdatatagged(l, -1, NODE_TAG);
                let source = ffi::lua_touserdatatagged(l, value, NODE_TAG);
                ffi::lua_rawgeti(l, ffi::lua_upvalueindex(UP_METHODS), raw_state(l).copy as _);
                ffi::lua_pushlightuserdata(l, child);
                ffi::lua_pushlightuserdata(l, source);
                ffi::lua_call(l, 2, 0);
                ffi::lua_settop(l, -2);
            }
            other => {
                let target = match view {
                    View::Record { record, .. } => node.core.layout.describe(Item::Record(record)),
                    View::Array { item, count, .. } => match count {
                        Count::Fixed(count) => format!("an array of {count} {}", short(&node.core, item)),
                        Count::Root => format!("a column of {}", short(&node.core, item)),
                    },
                };
                let message = format!("this field holds {target}; assign a table to copy values into it, got {}", incoming_name(l, other, value));
                fail(l, &message);
            }
        }
    }
}

unsafe extern "C-unwind" fn newindex(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let node = self_node(l);
        let key = key_at(l, 2);
        let incoming = incoming_at(l, 3);
        if let Incoming::Number(value) = incoming
            && let Some(Fast::Number(kind, quick)) = quick_slot(node, key)
        {
            let written = node.core.write(|store| {
                let at = quick_offset(store, quick)?;
                let (bits, size) = kind.encode_number(value).map_err(|fault| Miss::Number(kind, value, fault))?;
                let slot = store.bytes.get_mut(at..).and_then(|rest| rest.get_mut(..size)).ok_or(Miss::Fault(Fault::Bounds))?;
                slot.copy_from_slice(&bits[..size]);
                Ok(())
            });
            match written {
                Ok(Ok(())) => return 0,
                Ok(Err(miss)) => fail_miss(l, node, miss, 2),
                Err(fault) => fail_miss(l, node, Miss::Fault(fault), 2),
            }
        }
        let state = state_for(l, key);
        match guarded(|| store_value(node, state, key, incoming)) {
            Ok(Put::Done) => {}
            Ok(Put::Data(kind, at)) => write_data(l, node, kind, at, 3),
            Ok(Put::Child(view)) => assign_child(l, node, view, incoming, 3),
            Err(miss) => fail_miss(l, node, miss, 2),
        }
        0
    }
}

unsafe extern "C-unwind" fn len(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let node = self_node(l);
        match guarded(|| Ok(node.core.read(|store| node.len(store))?)) {
            Ok(count) => {
                ffi::lua_pushnumber(l, count as f64);
                1
            }
            Err(miss) => fail_miss(l, node, miss, 2),
        }
    }
}

unsafe extern "C-unwind" fn iter(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let node = self_node(l);
        if !node.core.alive() {
            fail(l, DEAD);
        }
        match node.view {
            View::Array { .. } => {
                ffi::lua_pushvalue(l, ffi::lua_upvalueindex(UP_ARRAY_NEXT));
                ffi::lua_pushvalue(l, 1);
                ffi::lua_pushnumber(l, 0.0);
            }
            View::Record { .. } => {
                ffi::lua_pushvalue(l, ffi::lua_upvalueindex(UP_RECORD_NEXT));
                ffi::lua_pushvalue(l, 1);
                ffi::lua_pushnil(l);
            }
        }
        3
    }
}

unsafe extern "C-unwind" fn array_next(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let node = self_node(l);
        let position = ffi::lua_tonumberx(l, 2, ptr::null_mut()) + 1.0;
        let step = guarded(|| {
            node.core.read(|store| {
                let len = node.len(store);
                if !(position >= 1.0 && position <= len as f64) {
                    return Ok(None);
                }
                fetch(store, resolve(&node.core, None, node.view, len, Key::Number(position))?).map(Some)
            })?
        });
        match step {
            Ok(Some(got)) => {
                ffi::lua_pushnumber(l, position);
                push_got(l, node, got);
                2
            }
            Ok(None) => 0,
            Err(miss) => fail_miss(l, node, miss, 2),
        }
    }
}

unsafe extern "C-unwind" fn record_next(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let node = self_node(l);
        let View::Record { record, base } = node.view else {
            return 0;
        };
        let Some(layout) = node.core.layout.record(record) else {
            return 0;
        };
        let next = match key_at(l, 2) {
            Key::Name(key) => layout.fields.iter().position(|field| field.key == key).map_or(layout.fields.len(), |position| position + 1),
            _ => 0,
        };
        let Some(field) = layout.fields.get(next) else {
            return 0;
        };
        let step = guarded(|| node.core.read(|store| fetch(store, place(&node.core, field.item, base.wrapping_add(field.offset))))?);
        match step {
            Ok(got) => {
                ffi::lua_pushlstring(l, field.name.as_ptr() as *const c_char, field.name.len());
                push_got(l, node, got);
                2
            }
            Err(miss) => fail_miss(l, node, miss, 2),
        }
    }
}

unsafe fn forward(l: *mut ffi::lua_State, nodes: u32, dead_ok: bool, label: &str) -> c_int {
    unsafe {
        let function = ffi::lua_gettop(l);
        let count = function - 1;
        let mut pointers: [*const Node; 2] = [ptr::null(); 2];
        for (position, pointer) in pointers.iter_mut().enumerate() {
            if nodes & (1 << position) == 0 {
                continue;
            }
            let argument = position as c_int + 1;
            match node_at(l, argument) {
                Some(node) => {
                    if !dead_ok && !node.core.alive() {
                        fail(l, DEAD);
                    }
                    *pointer = node;
                }
                None => {
                    let got = if argument > count { String::from("nothing") } else { type_name(l, ffi::lua_type(l, argument)) };
                    let message = format!("{label} expects an Alloc buffer as argument #{argument}, got {got}");
                    fail(l, &message);
                }
            }
        }
        ffi::luaL_checkstack(l, count + 2, c"too many arguments to an Alloc function".as_ptr());
        ffi::lua_pushvalue(l, function);
        for argument in 1..=count {
            match pointers.get(argument as usize - 1) {
                Some(pointer) if !pointer.is_null() => ffi::lua_pushlightuserdata(l, *pointer as *mut c_void),
                _ => ffi::lua_pushvalue(l, argument),
            }
        }
        ffi::lua_call(l, count, ffi::LUA_MULTRET);
        ffi::lua_gettop(l) - function
    }
}

unsafe extern "C-unwind" fn namecall(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let name = ffi::lua_namecallatom(l, ptr::null_mut());
        let node = self_node(l);
        let state = raw_state(l);
        let Some(slot) = state.methods.iter().find(|slot| slot.key == name as usize) else {
            let text = if name.is_null() { String::from("?") } else { CStr::from_ptr(name).to_string_lossy().into_owned() };
            let message = format!("{text} is not a valid method of Alloc");
            fail(l, &message);
        };
        if slot.alive {
            ffi::lua_pushboolean(l, node.core.alive() as c_int);
            return 1;
        }
        ffi::lua_rawgeti(l, ffi::lua_upvalueindex(UP_METHODS), slot.index as _);
        forward(l, slot.nodes, slot.dead_ok, slot.label)
    }
}

unsafe extern "C-unwind" fn library_shim(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let nodes = ffi::lua_tonumberx(l, ffi::lua_upvalueindex(2), ptr::null_mut()) as u32;
        let dead_ok = ffi::lua_toboolean(l, ffi::lua_upvalueindex(3)) != 0;
        let mut len = 0usize;
        let label = ffi::lua_tolstring(l, ffi::lua_upvalueindex(4), &mut len);
        let label = if label.is_null() { "Alloc" } else { std::str::from_utf8(std::slice::from_raw_parts(label as *const u8, len)).unwrap_or("Alloc") };
        ffi::lua_pushvalue(l, ffi::lua_upvalueindex(1));
        forward(l, nodes, dead_ok, label)
    }
}

unsafe extern "C-unwind" fn alive_shim(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let alive = node_at(l, 1).is_some_and(|node| node.core.alive());
        ffi::lua_pushboolean(l, alive as c_int);
        1
    }
}

fn describe(node: &Node) -> String {
    match node.core.read(|store| node.len(store)) {
        Err(_) => String::from("Alloc (deallocated)"),
        Ok(len) => match node.view {
            View::Array { item, .. } => format!("Alloc<{}>[{len}]", short(&node.core, item)),
            View::Record { record, .. } => format!("Alloc<{}>", node.core.layout.describe(Item::Record(record))),
        },
    }
}

unsafe extern "C-unwind" fn tostring(l: *mut ffi::lua_State) -> c_int {
    unsafe {
        let node = self_node(l);
        let text = catch_unwind(AssertUnwindSafe(|| describe(node))).unwrap_or_else(|_| String::from("Alloc"));
        ffi::lua_pushlstring(l, text.as_ptr() as *const c_char, text.len());
        1
    }
}

unsafe extern "C" fn drop_node(_: *mut ffi::lua_State, data: *mut c_void) {
    unsafe { ptr::drop_in_place(data as *mut Node) }
}

unsafe extern "C" fn drop_state(_: *mut ffi::lua_State, data: *mut c_void) {
    unsafe { ptr::drop_in_place(data as *mut RawState) }
}

fn light_node<'a>(value: Option<Value>) -> mlua::Result<&'a Node> {
    match value {
        Some(Value::LightUserData(pointer)) if !pointer.0.is_null() => Ok(unsafe { &*(pointer.0 as *const Node) }),
        _ => Err(mlua::Error::runtime("internal Alloc error: missing buffer")),
    }
}

fn wrap_one(lua: &Lua, call: One) -> mlua::Result<Function> {
    lua.create_function(move |lua, mut args: MultiValue| {
        let node = light_node(args.pop_front())?;
        call(lua, node, args)
    })
}

fn wrap_two(lua: &Lua, call: Two) -> mlua::Result<Function> {
    lua.create_function(move |lua, mut args: MultiValue| {
        let target = light_node(args.pop_front())?;
        let source = light_node(args.pop_front())?;
        call(lua, target, source, args)
    })
}

struct Shim {
    name: &'static str,
    label: &'static str,
    index: c_int,
    nodes: u32,
    dead_ok: bool,
    alive: bool,
}

unsafe fn push_base(l: *mut ffi::lua_State) {
    unsafe {
        for index in [1, 6, 2, 3, 4, 5] {
            ffi::lua_pushvalue(l, index);
        }
    }
}

unsafe fn setup(l: *mut ffi::lua_State, state: RawState, shims: &[Shim]) {
    unsafe {
        ffi::lua_setuserdatadtor(l, STATE_TAG, Some(drop_state));
        ffi::lua_setuserdatadtor(l, NODE_TAG, Some(drop_node));
        let data = ffi::lua_newuserdatatagged(l, std::mem::size_of::<RawState>(), STATE_TAG) as *mut RawState;
        ptr::write(data, state);
        push_base(l);
        ffi::lua_pushcclosured(l, array_next, c"Alloc.next".as_ptr(), BASE_UPVALUES);
        push_base(l);
        ffi::lua_pushcclosured(l, record_next, c"Alloc.next".as_ptr(), BASE_UPVALUES);
        ffi::lua_createtable(l, 0, 10);
        let metatable = ffi::lua_gettop(l);
        let metamethods: [(&CStr, ffi::lua_CFunction); 6] = [
            (c"__index", index),
            (c"__newindex", newindex),
            (c"__len", len),
            (c"__iter", iter),
            (c"__namecall", namecall),
            (c"__tostring", tostring),
        ];
        for (name, function) in metamethods {
            push_base(l);
            ffi::lua_pushvalue(l, 7);
            ffi::lua_pushvalue(l, 8);
            ffi::lua_pushcclosured(l, function, name.as_ptr(), META_UPVALUES);
            ffi::lua_rawsetfield(l, metatable, name.as_ptr());
        }
        ffi::lua_pushstring(l, c"Alloc".as_ptr());
        ffi::lua_rawsetfield(l, metatable, c"__type".as_ptr());
        ffi::lua_pushstring(l, c"The metatable is locked".as_ptr());
        ffi::lua_rawsetfield(l, metatable, c"__metatable".as_ptr());
        ffi::lua_setreadonly(l, metatable, 1);
        ffi::lua_setuserdatametatable(l, NODE_TAG);
        ffi::lua_createtable(l, 0, shims.len() as c_int);
        let result = ffi::lua_gettop(l);
        for shim in shims {
            if shim.alive {
                ffi::lua_pushcclosured(l, alive_shim, c"Alloc.IsAlive".as_ptr(), 0);
            } else {
                ffi::lua_rawgeti(l, 4, shim.index as _);
                ffi::lua_pushnumber(l, shim.nodes as f64);
                ffi::lua_pushboolean(l, shim.dead_ok as c_int);
                ffi::lua_pushlstring(l, shim.label.as_ptr() as *const c_char, shim.label.len());
                ffi::lua_pushcclosured(l, library_shim, c"Alloc".as_ptr(), 4);
            }
            ffi::lua_pushlstring(l, shim.name.as_ptr() as *const c_char, shim.name.len());
            ffi::lua_insert(l, -2);
            ffi::lua_rawset(l, result);
        }
        ffi::lua_insert(l, 1);
        ffi::lua_settop(l, 1);
    }
}

pub(crate) fn install(lua: &Lua, bridge: Bridge) -> mlua::Result<Table> {
    let pin = |name: &str| -> mlua::Result<usize> {
        let text = lua.create_string(name)?;
        bridge.pins.raw_set(&text, true)?;
        Ok(text.as_bytes().as_ptr() as usize)
    };
    let methods = lua.create_table()?;
    let mut slots = Vec::with_capacity(bridge.methods.len());
    let mut shims = Vec::with_capacity(bridge.methods.len());
    for (position, spec) in bridge.methods.iter().enumerate() {
        let index = position as c_int + 1;
        let (nodes, alive) = match spec.call {
            Call::One(call) => {
                methods.raw_set(index, wrap_one(lua, call)?)?;
                (1, false)
            }
            Call::Two(call) => {
                methods.raw_set(index, wrap_two(lua, call)?)?;
                (3, false)
            }
            Call::IsAlive => (1, true),
        };
        if spec.method {
            slots.push(MethodSlot { key: pin(spec.name)?, label: spec.label, index, nodes, dead_ok: spec.dead_ok, alive });
        }
        shims.push(Shim { name: spec.name, label: spec.label, index, nodes, dead_ok: spec.dead_ok, alive });
    }
    let copy = bridge.methods.len() as c_int + 1;
    methods.raw_set(copy, wrap_two(lua, bridge.copy)?)?;
    let mut components = Vec::with_capacity(Kind::ALL.len());
    for kind in Kind::ALL {
        let mut pinned = Vec::with_capacity(kind.components().len());
        for component in kind.components() {
            pinned.push((pin(component.name)?, component));
        }
        components.push(pinned);
    }
    let views = lua.create_table()?;
    let mode = lua.create_table()?;
    mode.raw_set("__mode", "v")?;
    views.set_metatable(Some(mode))?;
    let assign = wrap_one(lua, bridge.assign)?;
    let state = RawState { methods: slots, components, copy };
    unsafe { lua.exec_raw::<Table>((views, bridge.makers, bridge.decoders, methods, assign), move |l| setup(l, state, &shims)) }
}

pub(crate) fn node_of(lua: &Lua, value: &Value) -> Option<Node> {
    if !matches!(value, Value::UserData(_) | Value::Other(_)) {
        return None;
    }
    let mut found = None;
    let _ = unsafe {
        lua.exec_raw::<()>(value.clone(), |l| {
            if let Some(node) = node_at(l, -1) {
                found = Some(Node { core: node.core.clone(), view: node.view, root: node.root });
            }
        })
    };
    found
}

pub(crate) fn push_node(lua: &Lua, node: Node) -> mlua::Result<AnyUserData> {
    unsafe { lua.exec_raw::<AnyUserData>((), move |l| new_node(l, node)) }
}

pub(crate) fn gc_step(lua: &Lua, kilobytes: usize) {
    let kilobytes = kilobytes.clamp(1, 1 << 20) as c_int;
    let _ = unsafe {
        lua.exec_raw::<()>((), move |l| {
            ffi::lua_gc(l, ffi::LUA_GCSTEP, kilobytes);
        })
    };
}
