use std::fmt::Write;
use std::sync::Arc;

use mlua::{AnyUserData, Error, FromLua, FromLuaMulti, Function, IntoLua, IntoLuaMulti, Lua, LuaString, MultiValue, Table, Value};

use super::alloc_raw::{self, Bridge, Call, Count, MethodSpec, Node, View};
use super::ray_api::Ray;
use crate::alloc::{
    Class, Core, Fault, Item, Kind, Layout, Ledger, MAX_BYTES, MAX_DEPTH, MAX_FIELDS, MAX_FIXED_COUNT, MAX_LANES, MAX_NAME, RECORD_SLOT, Schema, SchemaField, ValueFault, number_text,
    process_totals,
};
use crate::datatypes::{CFrame, Color3, Rect, UDim, UDim2, Vector2, Vector3};
use crate::enums::{Allocation, EnumItem, ShadeEnum};

const PRESSURE_FLOOR: usize = 16 << 20;
const PINS_KEY: &str = "shade.alloc.pins";

pub(crate) struct AllocState {
    pins: Table,
    ledger: Arc<Ledger>,
}

fn failure(message: impl Into<String>) -> Error {
    Error::runtime(message.into())
}

fn fault(fault: Fault) -> Error {
    Error::runtime(fault.message())
}

fn internal() -> Error {
    Error::runtime("internal Alloc error: layout mismatch")
}

fn state(lua: &Lua) -> mlua::Result<(Table, Arc<Ledger>)> {
    let state = lua.app_data_ref::<AllocState>().ok_or_else(|| failure("Alloc is not available in this runtime"))?;
    Ok((state.pins.clone(), state.ledger.clone()))
}

fn type_of(value: &Value) -> String {
    match value {
        Value::UserData(data) => data.type_name().map(|name| name.to_string_lossy()).unwrap_or_else(|_| String::from("userdata")),
        Value::Integer(_) | Value::Number(_) => String::from("number"),
        other => other.type_name().to_string(),
    }
}

fn key_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.to_string_lossy(),
        Value::Integer(number) => number.to_string(),
        Value::Number(number) => number_text(*number),
        other => type_of(other),
    }
}

fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => Some(*number),
        Value::Integer(number) => Some(*number as f64),
        _ => None,
    }
}

fn whole(value: &Value, label: &str, what: &str) -> mlua::Result<usize> {
    match number_of(value) {
        Some(number) if number.fract() == 0.0 && number >= 0.0 && number <= MAX_BYTES as f64 => Ok(number as usize),
        Some(number) => Err(failure(format!("{label} expects {what} to be a whole number from 0, got {}", number_text(number)))),
        None => Err(failure(format!("{label} expects {what} to be a number, got {}", type_of(value)))),
    }
}

fn charge(lua: &Lua, ledger: &Ledger, bytes: usize) {
    if bytes == 0 {
        return;
    }
    crate::gc::note_debt(bytes / crate::gc::INSTANCE_BYTES as usize);
    let threshold = lua.used_memory().max(PRESSURE_FLOOR);
    if let Some(pending) = ledger.charge(bytes, threshold) {
        alloc_raw::gc_step(lua, pending / 1024);
    }
}

fn lanes_of(kind: Kind, value: &Value) -> mlua::Result<[f32; MAX_LANES]> {
    let mismatch = || failure(format!("{} expects a {}, got {}", kind.item_name(), kind.value_type(), type_of(value)));
    let Value::UserData(data) = value else {
        return Err(mismatch());
    };
    let mut lanes = [0f32; MAX_LANES];
    let mut put = |values: &[f32]| lanes[..values.len()].copy_from_slice(values);
    match kind {
        Kind::Vector2 => {
            let v = *data.borrow::<Vector2>().map_err(|_| mismatch())?;
            put(&[v.x, v.y]);
        }
        Kind::Vector3 => {
            let v = *data.borrow::<Vector3>().map_err(|_| mismatch())?;
            put(&[v.x, v.y, v.z]);
        }
        Kind::Color3 => {
            let c = *data.borrow::<Color3>().map_err(|_| mismatch())?;
            put(&[c.r, c.g, c.b]);
        }
        Kind::CFrame => {
            let c = *data.borrow::<CFrame>().map_err(|_| mismatch())?;
            put(&c.components());
        }
        Kind::UDim => {
            let u = *data.borrow::<UDim>().map_err(|_| mismatch())?;
            put(&[u.scale, u.offset]);
        }
        Kind::UDim2 => {
            let u = *data.borrow::<UDim2>().map_err(|_| mismatch())?;
            put(&[u.x.scale, u.x.offset, u.y.scale, u.y.offset]);
        }
        Kind::Rect => {
            let r = *data.borrow::<Rect>().map_err(|_| mismatch())?;
            put(&[r.min.x, r.min.y, r.max.x, r.max.y]);
        }
        Kind::Ray => {
            let r = *data.borrow::<Ray>().map_err(|_| mismatch())?;
            put(&[r.origin.x, r.origin.y, r.origin.z, r.direction.x, r.direction.y, r.direction.z]);
        }
        _ => return Err(mismatch()),
    }
    Ok(lanes)
}

fn data_value(lua: &Lua, kind: Kind, l: &[f32; MAX_LANES]) -> mlua::Result<Value> {
    match kind {
        Kind::Vector2 => Vector2 { x: l[0], y: l[1] }.into_lua(lua),
        Kind::Vector3 => Vector3::new(l[0], l[1], l[2]).into_lua(lua),
        Kind::Color3 => Color3 { r: l[0], g: l[1], b: l[2] }.into_lua(lua),
        Kind::CFrame => CFrame::from_array(*l).into_lua(lua),
        Kind::UDim => UDim { scale: l[0], offset: l[1] }.into_lua(lua),
        Kind::UDim2 => UDim2 { x: UDim { scale: l[0], offset: l[1] }, y: UDim { scale: l[2], offset: l[3] } }.into_lua(lua),
        Kind::Rect => Rect { min: Vector2 { x: l[0], y: l[1] }, max: Vector2 { x: l[2], y: l[3] } }.into_lua(lua),
        Kind::Ray => Ray::new(Vector3::new(l[0], l[1], l[2]), Vector3::new(l[3], l[4], l[5])).into_lua(lua),
        _ => Ok(Value::Nil),
    }
}

fn padded(values: &[f32]) -> [f32; MAX_LANES] {
    let mut lanes = [0f32; MAX_LANES];
    lanes[..values.len()].copy_from_slice(values);
    lanes
}

fn maker(lua: &Lua, kind: Kind) -> mlua::Result<Function> {
    match kind.lanes() {
        2 => lua.create_function(move |lua, (a, b): (f32, f32)| data_value(lua, kind, &padded(&[a, b]))),
        3 => lua.create_function(move |lua, (a, b, c): (f32, f32, f32)| data_value(lua, kind, &padded(&[a, b, c]))),
        4 => lua.create_function(move |lua, (a, b, c, d): (f32, f32, f32, f32)| data_value(lua, kind, &padded(&[a, b, c, d]))),
        6 => lua.create_function(move |lua, (a, b, c, d, e, f): (f32, f32, f32, f32, f32, f32)| data_value(lua, kind, &padded(&[a, b, c, d, e, f]))),
        _ => lua.create_function(move |lua, args: mlua::Variadic<f32>| data_value(lua, kind, &padded(&args[..args.len().min(MAX_LANES)]))),
    }
}

fn decoder(lua: &Lua, kind: Kind) -> mlua::Result<Function> {
    match kind.lanes() {
        2 => lua.create_function(move |_, value: Value| lanes_of(kind, &value).map(|l| (l[0], l[1]))),
        3 => lua.create_function(move |_, value: Value| lanes_of(kind, &value).map(|l| (l[0], l[1], l[2]))),
        4 => lua.create_function(move |_, value: Value| lanes_of(kind, &value).map(|l| (l[0], l[1], l[2], l[3]))),
        6 => lua.create_function(move |_, value: Value| lanes_of(kind, &value).map(|l| (l[0], l[1], l[2], l[3], l[4], l[5]))),
        _ => lua.create_function(move |_, value: Value| lanes_of(kind, &value).map(|l| mlua::Variadic::from_iter(l))),
    }
}

fn encode_scalar(kind: Kind, value: &Value, out: &mut [u8], path: &str) -> mlua::Result<()> {
    let out = out.get_mut(..kind.size()).ok_or_else(internal)?;
    let mismatch = || failure(format!("{path}: {} expects a {}, got {}", kind.item_name(), kind.value_type(), type_of(value)));
    match kind.class() {
        Class::Boolean => match value {
            Value::Boolean(flag) => {
                out[0] = *flag as u8;
                Ok(())
            }
            _ => Err(mismatch()),
        },
        Class::Data => {
            let lanes = lanes_of(kind, value).map_err(|_| mismatch())?;
            kind.encode_lanes(&lanes, out);
            Ok(())
        }
        _ => {
            let number = number_of(value).ok_or_else(mismatch)?;
            let (bits, size) = kind.encode_number(number).map_err(|problem| match problem {
                ValueFault::NotInteger => failure(format!("{path}: {} expects a whole number, got {}", kind.item_name(), number_text(number))),
                ValueFault::Range { min, max } => failure(format!(
                    "{path}: {} is out of range for {} ({} to {})",
                    number_text(number),
                    kind.item_name(),
                    number_text(min),
                    number_text(max)
                )),
            })?;
            out.copy_from_slice(&bits[..size]);
            Ok(())
        }
    }
}

fn encode(layout: &Layout, item: Item, value: &Value, out: &mut [u8], path: &mut String) -> mlua::Result<()> {
    match item {
        Item::Scalar(kind) => encode_scalar(kind, value, out, path),
        Item::Record(id) => {
            let record = layout.record(id).ok_or_else(internal)?;
            let Value::Table(table) = value else {
                return Err(failure(format!("{path} expects a table of fields, got {}", type_of(value))));
            };
            layout.write_default(item, out);
            for pair in table.pairs::<Value, Value>() {
                let (key, element) = pair?;
                let field = match &key {
                    Value::String(name) => record.fields.iter().find(|field| field.name.as_bytes() == &*name.as_bytes()),
                    _ => None,
                };
                let Some(field) = field else {
                    return Err(failure(format!("{} is not a field of {path}", key_text(&key))));
                };
                let mark = path.len();
                path.push('.');
                path.push_str(&field.name);
                encode(layout, field.item, &element, out.get_mut(field.offset..).ok_or_else(internal)?, path)?;
                path.truncate(mark);
            }
            Ok(())
        }
        Item::Array(id) => {
            let array = layout.array(id).ok_or_else(internal)?;
            encode_list(layout, array.item, array.stride, array.count, value, out, path)
        }
    }
}

fn encode_list(layout: &Layout, item: Item, stride: usize, count: usize, value: &Value, out: &mut [u8], path: &mut String) -> mlua::Result<()> {
    let Value::Table(table) = value else {
        return Err(failure(format!("{path} expects a table of up to {count} values, got {}", type_of(value))));
    };
    if layout.zero_default(item) {
        out.get_mut(..count * stride).ok_or_else(internal)?.fill(0);
    } else {
        for index in 0..count {
            layout.write_default(item, out.get_mut(index * stride..).ok_or_else(internal)?);
        }
    }
    for pair in table.pairs::<Value, Value>() {
        let (key, element) = pair?;
        let Some(index) = number_of(&key).filter(|index| index.fract() == 0.0 && *index >= 1.0) else {
            return Err(failure(format!("{path} takes a list of values; {} is not an index", key_text(&key))));
        };
        if index > count as f64 {
            return Err(failure(format!("{path} has room for {count} values, got index {}", number_text(index))));
        }
        let position = index as usize - 1;
        let mark = path.len();
        let _ = write!(path, "[{index}]");
        encode(layout, item, &element, out.get_mut(position * stride..).ok_or_else(internal)?, path)?;
        path.truncate(mark);
    }
    Ok(())
}

fn decode(lua: &Lua, layout: &Layout, item: Item, bytes: &[u8]) -> mlua::Result<Value> {
    match item {
        Item::Scalar(kind) => match kind.class() {
            Class::Boolean => Ok(Value::Boolean(*bytes.first().ok_or_else(internal)? != 0)),
            Class::Data => data_value(lua, kind, &kind.decode_lanes(bytes, 0).ok_or_else(internal)?),
            _ => Ok(Value::Number(kind.decode_number(bytes, 0).ok_or_else(internal)?)),
        },
        Item::Record(id) => {
            let record = layout.record(id).ok_or_else(internal)?;
            let table = lua.create_table_with_capacity(0, record.fields.len())?;
            for field in record.fields.iter() {
                table.raw_set(&*field.name, decode(lua, layout, field.item, bytes.get(field.offset..).ok_or_else(internal)?)?)?;
            }
            Ok(Value::Table(table))
        }
        Item::Array(id) => {
            let array = layout.array(id).ok_or_else(internal)?;
            let table = lua.create_table_with_capacity(array.count, 0)?;
            for index in 0..array.count {
                table.raw_set(index + 1, decode(lua, layout, array.item, bytes.get(index * array.stride..).ok_or_else(internal)?)?)?;
            }
            Ok(Value::Table(table))
        }
    }
}

fn count(node: &Node) -> mlua::Result<usize> {
    node.core.read(|store| node.len(store)).map_err(fault)
}

fn read_bytes(node: &Node, base: usize, size: usize) -> mlua::Result<Vec<u8>> {
    node.core
        .read(|store| store.bytes.get(base..).and_then(|rest| rest.get(..size)).map(<[u8]>::to_vec).ok_or(Fault::Bounds))
        .and_then(|bytes| bytes)
        .map_err(fault)
}

fn write_bytes(node: &Node, base: usize, bytes: &[u8]) -> mlua::Result<()> {
    node.core
        .write(|store| match store.bytes.get_mut(base..).and_then(|rest| rest.get_mut(..bytes.len())) {
            Some(slot) => {
                slot.copy_from_slice(bytes);
                Ok(())
            }
            None => Err(Fault::Bounds),
        })
        .and_then(|done| done)
        .map_err(fault)
}

fn gather(node: &Node, base: usize, stride: usize, size: usize, first: usize, count: usize) -> mlua::Result<Vec<u8>> {
    node.core
        .read(|store| {
            let mut out = Vec::new();
            out.try_reserve_exact(count * size).map_err(|_| Fault::OutOfMemory)?;
            for index in first..first + count {
                let at = base + index * stride;
                out.extend_from_slice(store.bytes.get(at..).and_then(|rest| rest.get(..size)).ok_or(Fault::Bounds)?);
            }
            Ok(out)
        })
        .and_then(|bytes| bytes)
        .map_err(fault)
}

fn scatter(node: &Node, base: usize, stride: usize, size: usize, first: usize, bytes: &[u8]) -> mlua::Result<()> {
    if size == 0 {
        return Ok(());
    }
    node.core
        .write(|store| {
            for (offset, chunk) in bytes.chunks_exact(size).enumerate() {
                let at = base + (first + offset) * stride;
                store.bytes.get_mut(at..).and_then(|rest| rest.get_mut(..size)).ok_or(Fault::Bounds)?.copy_from_slice(chunk);
            }
            Ok(())
        })
        .and_then(|done| done)
        .map_err(fault)
}

fn zeroed(len: usize) -> mlua::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(|_| fault(Fault::OutOfMemory))?;
    bytes.resize(len, 0);
    Ok(bytes)
}

fn first_arg(args: MultiValue) -> Value {
    args.into_iter().next().unwrap_or(Value::Nil)
}

fn nothing() -> mlua::Result<MultiValue> {
    Ok(MultiValue::new())
}

fn assign(_: &Lua, node: &Node, args: MultiValue) -> mlua::Result<MultiValue> {
    let mut args = args.into_iter();
    let value = args.next().unwrap_or(Value::Nil);
    let mut path = match args.next() {
        Some(Value::String(name)) => name.to_string_lossy(),
        Some(key @ (Value::Number(_) | Value::Integer(_))) => format!("[{}]", key_text(&key)),
        _ => String::from("Alloc.Assign"),
    };
    let layout = &node.core.layout;
    match node.view {
        View::Record { record, base } => {
            let item = Item::Record(record);
            let mut bytes = vec![0u8; layout.size(item)];
            encode(layout, item, &value, &mut bytes, &mut path)?;
            write_bytes(node, base, &bytes)?;
        }
        View::Array { item, base, stride, .. } => {
            let len = count(node)?;
            let size = layout.size(item);
            let mut bytes = zeroed(len * size)?;
            encode_list(layout, item, size, len, &value, &mut bytes, &mut path)?;
            scatter(node, base, stride, size, 0, &bytes)?;
        }
    }
    nothing()
}

fn fill(_: &Lua, node: &Node, args: MultiValue) -> mlua::Result<MultiValue> {
    let value = first_arg(args);
    let View::Array { item, base, stride, .. } = node.view else {
        return Err(failure("Alloc.Fill works on arrays; use Assign to set a record"));
    };
    let layout = &node.core.layout;
    let size = layout.size(item);
    let mut one = vec![0u8; size];
    encode(layout, item, &value, &mut one, &mut String::from("Alloc.Fill"))?;
    paint(node, base, stride, &one)?;
    nothing()
}

fn paint(node: &Node, base: usize, stride: usize, one: &[u8]) -> mlua::Result<()> {
    let size = one.len();
    if size == 0 {
        return Ok(());
    }
    node.core
        .write(|store| {
            let len = node.len(store);
            if stride == size {
                let span = store.bytes.get_mut(base..).and_then(|rest| rest.get_mut(..len * size)).ok_or(Fault::Bounds)?;
                for chunk in span.chunks_exact_mut(size) {
                    chunk.copy_from_slice(one);
                }
            } else {
                for index in 0..len {
                    let at = base + index * stride;
                    store.bytes.get_mut(at..).and_then(|rest| rest.get_mut(..size)).ok_or(Fault::Bounds)?.copy_from_slice(one);
                }
            }
            Ok(())
        })
        .and_then(|done| done)
        .map_err(fault)
}

fn clear(_: &Lua, node: &Node, _: MultiValue) -> mlua::Result<MultiValue> {
    let defaults = node.core.layout.default_bytes(node.item());
    match node.view {
        View::Record { base, .. } => write_bytes(node, base, &defaults)?,
        View::Array { base, stride, .. } => paint(node, base, stride, &defaults)?,
    }
    nothing()
}

fn copy_from(lua: &Lua, target: &Node, source: &Node, args: MultiValue) -> mlua::Result<MultiValue> {
    let (source_start, target_start, amount): (Option<Value>, Option<Value>, Option<Value>) = FromLuaMulti::from_lua_multi(args, lua)?;
    match (target.view, source.view) {
        (View::Record { record: a, base: to }, View::Record { record: b, base: from }) => {
            if !target.core.layout.same(Item::Record(a), &source.core.layout, Item::Record(b)) {
                return Err(failure("Alloc.CopyFrom needs two records with the same fields"));
            }
            let bytes = read_bytes(source, from, source.core.layout.size(Item::Record(b)))?;
            write_bytes(target, to, &bytes)?;
        }
        (View::Array { item: a, base: to, stride: target_stride, .. }, View::Array { item: b, base: from, stride: source_stride, .. }) => {
            if !target.core.layout.same(a, &source.core.layout, b) {
                return Err(failure(format!(
                    "Alloc.CopyFrom needs arrays of the same kind, got {} and {}",
                    target.core.layout.describe(a),
                    source.core.layout.describe(b)
                )));
            }
            let source_len = count(source)?;
            let target_len = count(target)?;
            let start = |value: Option<Value>, what: &str| -> mlua::Result<usize> {
                match value {
                    None | Some(Value::Nil) => Ok(1),
                    Some(value) => whole(&value, "Alloc.CopyFrom", what).and_then(|index| {
                        if index >= 1 { Ok(index) } else { Err(failure(format!("Alloc.CopyFrom expects {what} to start at 1 or later"))) }
                    }),
                }
            };
            let source_start = start(source_start, "the source start")?;
            let target_start = start(target_start, "the destination start")?;
            let source_room = (source_len + 1).saturating_sub(source_start);
            let target_room = (target_len + 1).saturating_sub(target_start);
            let amount = match amount {
                None | Some(Value::Nil) => source_room.min(target_room),
                Some(value) => {
                    let amount = whole(&value, "Alloc.CopyFrom", "the count")?;
                    if amount > source_room || amount > target_room {
                        return Err(failure(format!(
                            "Alloc.CopyFrom can't copy {amount} elements: the source has {source_room} from index {source_start} and the destination has room for {target_room} from index {target_start}"
                        )));
                    }
                    amount
                }
            };
            let size = target.core.layout.size(a);
            let bytes = gather(source, from, source_stride, size, source_start - 1, amount)?;
            scatter(target, to, target_stride, size, target_start - 1, &bytes)?;
        }
        _ => return Err(failure("Alloc.CopyFrom copies an array into an array or a record into a record")),
    }
    nothing()
}

fn to_table(lua: &Lua, node: &Node, _: MultiValue) -> mlua::Result<MultiValue> {
    let layout = &node.core.layout;
    let value = match node.view {
        View::Record { record, base } => {
            let item = Item::Record(record);
            decode(lua, layout, item, &read_bytes(node, base, layout.size(item))?)?
        }
        View::Array { item, base, stride, .. } => {
            let len = count(node)?;
            let size = layout.size(item);
            let bytes = gather(node, base, stride, size, 0, len)?;
            let table = lua.create_table_with_capacity(len, 0)?;
            for index in 0..len {
                table.raw_set(index + 1, decode(lua, layout, item, bytes.get(index * size..).ok_or_else(internal)?)?)?;
            }
            Value::Table(table)
        }
    };
    value.into_lua_multi(lua)
}

fn clone_node(lua: &Lua, node: &Node, _: MultiValue) -> mlua::Result<MultiValue> {
    let (_, ledger) = state(lua)?;
    let layout = node.core.layout.clone();
    let (core, view, bytes) = match node.view {
        View::Record { record, base } => {
            let item = Item::Record(record);
            let bytes = read_bytes(node, base, layout.size(item))?;
            let core = Core::new(layout, item, 1, false, ledger.clone()).map_err(fault)?;
            (core, View::Record { record, base: 0 }, bytes)
        }
        View::Array { item, base, stride, .. } => {
            let len = count(node)?;
            let size = layout.size(item);
            let bytes = gather(node, base, stride, size, 0, len)?;
            let core = Core::new(layout, item, len, true, ledger.clone()).map_err(fault)?;
            (core, View::Array { item, base: 0, stride: size, count: Count::Root }, bytes)
        }
    };
    let total = bytes.len();
    let clone = Node { core, view, root: true };
    write_bytes(&clone, 0, &bytes)?;
    let handle = alloc_raw::push_node(lua, clone)?;
    charge(lua, &ledger, total);
    handle.into_lua_multi(lua)
}

fn resize(lua: &Lua, node: &Node, args: MultiValue) -> mlua::Result<MultiValue> {
    let size = whole(&first_arg(args), "Alloc.Resize", "the new size")?;
    if !node.root || !matches!(node.view, View::Array { .. }) {
        return Err(fault(Fault::Fixed));
    }
    let (before, after) = node.core.resize(size).map_err(fault)?;
    let (_, ledger) = state(lua)?;
    if after > before {
        charge(lua, &ledger, after - before);
    } else {
        ledger.refund(before - after);
        crate::gc::refund_debt((before - after) / crate::gc::INSTANCE_BYTES as usize);
    }
    nothing()
}

fn dealloc(_: &Lua, node: &Node, _: MultiValue) -> mlua::Result<MultiValue> {
    if !node.root {
        return Err(failure("Dealloc expects the buffer returned by Alloc, not a view into it"));
    }
    let released = node.core.free().map_err(fault)?;
    crate::gc::refund_debt(released / crate::gc::INSTANCE_BYTES as usize);
    nothing()
}

fn size_of(lua: &Lua, node: &Node, _: MultiValue) -> mlua::Result<MultiValue> {
    let bytes = match node.view {
        _ if node.root => node.core.byte_len().map_err(fault)?,
        View::Record { record, .. } => {
            count(node)?;
            node.core.layout.size(Item::Record(record))
        }
        View::Array { item, .. } => count(node)? * node.core.layout.size(item),
    };
    (bytes as f64).into_lua_multi(lua)
}

fn kind_of(lua: &Lua, node: &Node, _: MultiValue) -> mlua::Result<MultiValue> {
    match node.view {
        View::Array { item: Item::Scalar(kind), .. } => kind.to_item().into_lua_multi(lua),
        _ => Value::Nil.into_lua_multi(lua),
    }
}

fn stats(lua: &Lua) -> mlua::Result<Table> {
    let (_, ledger) = state(lua)?;
    let stats = ledger.stats();
    let (live, bytes) = process_totals();
    let table = lua.create_table()?;
    table.raw_set("Live", stats.live)?;
    table.raw_set("Bytes", stats.bytes)?;
    table.raw_set("ProcessLive", live)?;
    table.raw_set("ProcessBytes", bytes)?;
    table.raw_set("Records", stats.slots[RECORD_SLOT])?;
    let kinds = lua.create_table()?;
    for kind in Kind::ALL {
        let live = stats.slots[kind.index()];
        if live > 0 {
            kinds.raw_set(kind.to_item(), live)?;
        }
    }
    table.raw_set("Kinds", kinds)?;
    Ok(table)
}

fn hint(text: &LuaString) -> Error {
    let name = text.to_string_lossy();
    let lowered = name.to_ascii_lowercase();
    let alias = match lowered.as_str() {
        "bool" => Some(Kind::Boolean),
        "double" | "float64" => Some(Kind::F64),
        "float" | "float32" | "single" => Some(Kind::F32),
        "int" | "integer" | "int32" => Some(Kind::I32),
        "byte" | "uint8" => Some(Kind::U8),
        _ => Kind::ALL.into_iter().find(|kind| kind.name().eq_ignore_ascii_case(&name)),
    };
    match alias {
        Some(kind) => failure(format!("\"{name}\" is not an allocation kind; use {}", kind.item_name())),
        None => failure(format!("\"{name}\" is not an allocation kind; use an Enum.Allocation item such as Enum.Allocation.Number")),
    }
}

fn kind_from(lua: &Lua, value: &Value, path: &str) -> mlua::Result<Kind> {
    let item = EnumItem::from_lua(value.clone(), lua)
        .map_err(|_| failure(format!("{path}: expected an Enum.Allocation item or a schema table, got {}", type_of(value))))?;
    Allocation::from_item(item).ok_or_else(|| failure(format!("{path}: {item} is not an Enum.Allocation item")))
}

fn parse(lua: &Lua, pins: &Table, value: &Value, depth: usize, path: &mut String) -> mlua::Result<Schema> {
    if depth > MAX_DEPTH {
        return Err(failure(format!("{path}: schemas can nest at most {MAX_DEPTH} levels deep")));
    }
    match value {
        Value::String(text) => Err(hint(text)),
        Value::Table(table) => parse_table(lua, pins, table, depth, path),
        Value::UserData(_) => kind_from(lua, value, path).map(Schema::Kind),
        other => Err(failure(format!("{path}: expected an Enum.Allocation item or a schema table, got {}", type_of(other)))),
    }
}

fn parse_table(lua: &Lua, pins: &Table, table: &Table, depth: usize, path: &mut String) -> mlua::Result<Schema> {
    let mut named: Vec<(LuaString, Value)> = Vec::new();
    let mut numbered = 0usize;
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        match key {
            Value::String(name) => named.push((name, value)),
            Value::Integer(_) | Value::Number(_) => numbered += 1,
            other => return Err(failure(format!("{path}: schema keys must be field names, got a {} key", type_of(&other)))),
        }
    }
    if !named.is_empty() && numbered > 0 {
        return Err(failure(format!(
            "{path} mixes named fields with array entries; a schema table is either a record {{ Name = kind }} or a fixed array {{ kind, count }}"
        )));
    }
    if named.is_empty() && numbered == 0 {
        return Err(failure(format!("{path} is an empty schema table")));
    }
    if !named.is_empty() {
        if named.len() > MAX_FIELDS {
            return Err(failure(format!("{path} has {} fields; a record can have at most {MAX_FIELDS}", named.len())));
        }
        let mut fields = Vec::with_capacity(named.len());
        for (name, value) in named {
            let text = name.to_str().map_err(|_| failure(format!("{path}: field names must be valid UTF-8")))?.to_string();
            if text.is_empty() || text.len() > MAX_NAME {
                return Err(failure(format!("{path}: field names must be 1 to {MAX_NAME} bytes long")));
            }
            pins.raw_set(&name, true)?;
            let key = name.as_bytes().as_ptr() as usize;
            let mark = path.len();
            path.push('.');
            path.push_str(&text);
            let schema = parse(lua, pins, &value, depth + 1, path)?;
            path.truncate(mark);
            fields.push(SchemaField { name: text, key, schema });
        }
        return Ok(Schema::Record(fields));
    }
    let element: Value = table.raw_get(1)?;
    let count: Value = table.raw_get(2)?;
    if numbered != 2 || element.is_nil() || number_of(&count).is_none() {
        return Err(failure(format!("{path}: a fixed array is written {{ kind, count }}, for example {{ Enum.Allocation.U16, 32 }}")));
    }
    let count = number_of(&count).unwrap_or(0.0);
    if count.fract() != 0.0 || count < 1.0 || count > MAX_FIXED_COUNT as f64 {
        return Err(failure(format!("{path}: a fixed array needs a whole count from 1 to {MAX_FIXED_COUNT}, got {}", number_text(count))));
    }
    let mark = path.len();
    path.push_str("[]");
    let element = parse(lua, pins, &element, depth + 1, path)?;
    path.truncate(mark);
    Ok(Schema::Array(Box::new(element), count as usize))
}

fn compile(lua: &Lua, pins: &Table, value: &Value, label: &str) -> mlua::Result<(Layout, Item)> {
    let mut path = String::from(label);
    let schema = parse(lua, pins, value, 0, &mut path)?;
    Layout::build(schema).map_err(|problem| failure(format!("{label}: {problem}")))
}

fn construct(lua: &Lua, first: Value, amount: Value) -> mlua::Result<AnyUserData> {
    let (pins, ledger) = state(lua)?;
    let (layout, item) = compile(lua, &pins, &first, "Alloc")?;
    let layout = Arc::new(layout);
    let (element, len, view, resizable) = match (item, amount.is_nil()) {
        (Item::Record(record), true) => (item, 1, View::Record { record, base: 0 }, false),
        (Item::Array(id), true) => {
            let array = layout.array(id).ok_or_else(internal)?;
            (array.item, array.count, View::Array { item: array.item, base: 0, stride: array.stride, count: Count::Root }, true)
        }
        (Item::Scalar(kind), true) => return Err(failure(format!("Alloc({}, count) needs a count", kind.item_name()))),
        (_, false) => {
            let len = whole(&amount, "Alloc", "the count")?;
            (item, len, View::Array { item, base: 0, stride: layout.size(item), count: Count::Root }, true)
        }
    };
    let core = Core::new(layout, element, len, resizable, ledger.clone()).map_err(fault)?;
    let bytes = core.byte_len().map_err(fault)?;
    let handle = alloc_raw::push_node(lua, Node { core, view, root: true })?;
    charge(lua, &ledger, bytes);
    Ok(handle)
}

fn from_table(lua: &Lua, spec: Value, list: Value) -> mlua::Result<AnyUserData> {
    let (pins, ledger) = state(lua)?;
    let Value::Table(table) = &list else {
        return Err(failure(format!("Alloc.FromTable expects a table of values as argument #2, got {}", type_of(&list))));
    };
    let (layout, item) = compile(lua, &pins, &spec, "Alloc.FromTable")?;
    let len = table.raw_len();
    let size = layout.size(item);
    let total = size.checked_mul(len).filter(|total| *total <= MAX_BYTES).ok_or_else(|| fault(Fault::TooLarge))?;
    let mut bytes = zeroed(total)?;
    encode_list(&layout, item, size, len, &list, &mut bytes, &mut String::from("Alloc.FromTable"))?;
    let core = Core::new(Arc::new(layout), item, len, true, ledger.clone()).map_err(fault)?;
    let node = Node { core, view: View::Array { item, base: 0, stride: size, count: Count::Root }, root: true };
    write_bytes(&node, 0, &bytes)?;
    let handle = alloc_raw::push_node(lua, node)?;
    charge(lua, &ledger, total);
    Ok(handle)
}

fn schema_value(layout: &Layout, item: Item) -> shade_net::Value {
    match item {
        Item::Scalar(kind) => shade_net::Value::EnumItem { enum_name: String::from("Allocation"), value: kind.value() },
        Item::Record(id) => {
            let mut table = shade_net::Table::new();
            if let Some(record) = layout.record(id) {
                for field in record.fields.iter() {
                    table.map.push((shade_net::Value::String(field.name.as_bytes().to_vec()), schema_value(layout, field.item)));
                }
            }
            shade_net::Value::Table(table)
        }
        Item::Array(id) => match layout.array(id) {
            Some(array) => shade_net::Value::Table(shade_net::Table::array(vec![schema_value(layout, array.item), shade_net::Value::Number(array.count as f64)])),
            None => shade_net::Value::Nil,
        },
    }
}

pub(crate) fn net_snapshot(lua: &Lua, value: &Value) -> Option<mlua::Result<shade_net::Value>> {
    let node = alloc_raw::node_of(lua, value)?;
    Some((|| {
        let layout = node.core.layout.clone();
        match node.view {
            View::Record { record, base } => {
                let size = layout.size(Item::Record(record));
                let bytes = read_bytes(&node, base, size)?;
                Ok(shade_net::Value::Alloc { schema: Box::new(schema_value(&layout, Item::Record(record))), count: 0, bytes })
            }
            View::Array { item, base, stride, .. } => {
                let len = count(&node)?;
                let size = layout.size(item);
                let bytes = gather(&node, base, stride, size, 0, len)?;
                Ok(shade_net::Value::Alloc { schema: Box::new(schema_value(&layout, item)), count: len as u64 + 1, bytes })
            }
        }
    })())
}

pub(crate) fn net_restore(lua: &Lua, schema: Value, count: u64, bytes: &[u8]) -> mlua::Result<AnyUserData> {
    let amount = if count == 0 { Value::Nil } else { Value::Number((count - 1) as f64) };
    let handle = construct(lua, schema, amount)?;
    let node = alloc_raw::node_of(lua, &Value::UserData(handle.clone())).ok_or_else(internal)?;
    let expected = node.core.byte_len().map_err(fault)?;
    if expected != bytes.len() {
        return Err(failure(format!("the Alloc data is {} bytes but its schema needs {expected}", bytes.len())));
    }
    write_bytes(&node, 0, bytes)?;
    Ok(handle)
}

fn spec(name: &'static str, label: &'static str, call: Call, dead_ok: bool, method: bool) -> MethodSpec {
    MethodSpec { name, label, call, dead_ok, method }
}

pub fn install(lua: &Lua) -> mlua::Result<()> {
    let pins = lua.create_table()?;
    lua.set_named_registry_value(PINS_KEY, &pins)?;
    lua.set_app_data(AllocState { pins: pins.clone(), ledger: Arc::new(Ledger::default()) });
    let makers = lua.create_table()?;
    let decoders = lua.create_table()?;
    for kind in Kind::ALL.into_iter().filter(|kind| kind.class() == Class::Data) {
        makers.raw_set(kind.index() + 1, maker(lua, kind)?)?;
        decoders.raw_set(kind.index() + 1, decoder(lua, kind)?)?;
    }
    let methods = vec![
        spec("Resize", "Alloc.Resize", Call::One(resize), false, true),
        spec("Fill", "Alloc.Fill", Call::One(fill), false, true),
        spec("Clear", "Alloc.Clear", Call::One(clear), false, true),
        spec("Assign", "Alloc.Assign", Call::One(assign), false, true),
        spec("CopyFrom", "Alloc.CopyFrom", Call::Two(copy_from), false, true),
        spec("ToTable", "Alloc.ToTable", Call::One(to_table), false, true),
        spec("Clone", "Alloc.Clone", Call::One(clone_node), false, true),
        spec("SizeOf", "Alloc.SizeOf", Call::One(size_of), false, true),
        spec("KindOf", "Alloc.KindOf", Call::One(kind_of), false, true),
        spec("IsAlive", "Alloc.IsAlive", Call::IsAlive, true, true),
        spec("Dealloc", "Dealloc", Call::One(dealloc), false, false),
    ];
    let library_names: Vec<&'static str> = methods.iter().filter(|spec| spec.method).map(|spec| spec.name).collect();
    let shims = alloc_raw::install(lua, Bridge { makers, decoders, methods, assign, copy: copy_from, pins })?;
    let library = lua.create_table()?;
    for name in library_names {
        library.raw_set(name, shims.raw_get::<Function>(name)?)?;
    }
    library.raw_set("Stats", lua.create_function(|lua, ()| stats(lua))?)?;
    library.raw_set("FromTable", lua.create_function(|lua, (spec, list): (Value, Value)| from_table(lua, spec, list))?)?;
    let meta = lua.create_table()?;
    meta.raw_set("__call", lua.create_function(|lua, (_, first, amount): (Value, Value, Value)| construct(lua, first, amount))?)?;
    meta.raw_set("__metatable", "The metatable is locked")?;
    meta.set_readonly(true);
    library.set_metatable(Some(meta))?;
    library.set_readonly(true);
    let globals = lua.globals();
    globals.set("Alloc", library)?;
    globals.set("Dealloc", shims.raw_get::<Function>("Dealloc")?)?;
    Ok(())
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 45, r#"
export type AllocArray<T> = {
	[number]: T,
	Resize: (self: AllocArray<T>, size: number) -> (),
	Fill: (self: AllocArray<T>, value: T) -> (),
	Clear: (self: AllocArray<T>) -> (),
	Assign: (self: AllocArray<T>, values: { T }) -> (),
	CopyFrom: (self: AllocArray<T>, source: AllocArray<T>, sourceStart: number?, targetStart: number?, count: number?) -> (),
	ToTable: (self: AllocArray<T>) -> { T },
	Clone: (self: AllocArray<T>) -> AllocArray<T>,
	SizeOf: (self: AllocArray<T>) -> number,
	KindOf: (self: AllocArray<T>) -> EnumAllocation?,
	IsAlive: (self: AllocArray<T>) -> boolean,
}

export type AllocRecord = {
	[string]: any,
	Clear: (self: AllocRecord) -> (),
	Assign: (self: AllocRecord, values: { [string]: any }) -> (),
	CopyFrom: (self: AllocRecord, source: AllocRecord) -> (),
	ToTable: (self: AllocRecord) -> { [string]: any },
	Clone: (self: AllocRecord) -> AllocRecord,
	SizeOf: (self: AllocRecord) -> number,
	IsAlive: (self: AllocRecord) -> boolean,
}

export type AllocRecords = AllocArray<AllocRecord> & { [string]: any }
export type AllocVector2Array = AllocArray<Vector2> & { X: AllocArray<number>, Y: AllocArray<number> }
export type AllocVector3Array = AllocArray<Vector3> & { X: AllocArray<number>, Y: AllocArray<number>, Z: AllocArray<number> }
export type AllocColor3Array = AllocArray<Color3> & { R: AllocArray<number>, G: AllocArray<number>, B: AllocArray<number> }
export type AllocUDimArray = AllocArray<UDim> & { Scale: AllocArray<number>, Offset: AllocArray<number> }
export type AllocUDim2Array = AllocArray<UDim2> & { X: AllocUDimArray, Y: AllocUDimArray }
export type AllocRectArray = AllocArray<Rect> & { Min: AllocVector2Array, Max: AllocVector2Array }
export type AllocRayArray = AllocArray<Ray> & { Origin: AllocVector3Array, Direction: AllocVector3Array }
export type AllocCFrameArray = AllocArray<CFrame> & {
	Position: AllocVector3Array,
	X: AllocArray<number>,
	Y: AllocArray<number>,
	Z: AllocArray<number>,
	R00: AllocArray<number>,
	R01: AllocArray<number>,
	R02: AllocArray<number>,
	R10: AllocArray<number>,
	R11: AllocArray<number>,
	R12: AllocArray<number>,
	R20: AllocArray<number>,
	R21: AllocArray<number>,
	R22: AllocArray<number>,
}
export type AllocBuffer = AllocArray<any> | AllocRecord
export type AllocSchema = { [any]: any }

export type AllocStats = {
	Live: number,
	Bytes: number,
	ProcessLive: number,
	ProcessBytes: number,
	Records: number,
	Kinds: { [EnumAllocation]: number },
}

export type AllocNumberKind = EnumAllocation_Number | EnumAllocation_F64 | EnumAllocation_F32 | EnumAllocation_I8 | EnumAllocation_I16 | EnumAllocation_I32 | EnumAllocation_U8 | EnumAllocation_U16 | EnumAllocation_U32
export type AllocOtherKind = EnumAllocation_UDim | EnumAllocation_UDim2 | EnumAllocation_Rect | EnumAllocation_Ray
export type AllocDataArray = AllocArray<any> & { [string]: any }

export type AllocConstructor = ((kind: AllocNumberKind, count: number) -> AllocArray<number>)
	& ((kind: EnumAllocation_Boolean, count: number) -> AllocArray<boolean>)
	& ((kind: EnumAllocation_Vector2, count: number) -> AllocVector2Array)
	& ((kind: EnumAllocation_Vector3, count: number) -> AllocVector3Array)
	& ((kind: EnumAllocation_Color3, count: number) -> AllocColor3Array)
	& ((kind: EnumAllocation_CFrame, count: number) -> AllocCFrameArray)
	& ((kind: AllocOtherKind, count: number) -> AllocDataArray)
	& ((schema: AllocSchema) -> AllocRecord)
	& ((schema: AllocSchema, count: number) -> AllocRecords)

export type AllocFromTable = ((kind: AllocNumberKind, values: { number }) -> AllocArray<number>)
	& ((kind: EnumAllocation_Boolean, values: { boolean }) -> AllocArray<boolean>)
	& ((kind: EnumAllocation_Vector2, values: { Vector2 }) -> AllocVector2Array)
	& ((kind: EnumAllocation_Vector3, values: { Vector3 }) -> AllocVector3Array)
	& ((kind: EnumAllocation_Color3, values: { Color3 }) -> AllocColor3Array)
	& ((kind: EnumAllocation_CFrame, values: { CFrame }) -> AllocCFrameArray)
	& ((kind: AllocOtherKind, values: { any }) -> AllocDataArray)
	& ((schema: AllocSchema, values: { { [string]: any } }) -> AllocRecords)

export type AllocLibrary = {
	Resize: (buffer: AllocBuffer, size: number) -> (),
	Fill: (buffer: AllocBuffer, value: any) -> (),
	Clear: (buffer: AllocBuffer) -> (),
	Assign: (buffer: AllocBuffer, values: { [any]: any }) -> (),
	CopyFrom: (target: AllocBuffer, source: AllocBuffer, sourceStart: number?, targetStart: number?, count: number?) -> (),
	ToTable: (buffer: AllocBuffer) -> { [any]: any },
	Clone: (buffer: AllocBuffer) -> AllocBuffer,
	SizeOf: (buffer: AllocBuffer) -> number,
	KindOf: (buffer: AllocBuffer) -> EnumAllocation?,
	IsAlive: (value: any) -> boolean,
	Stats: () -> AllocStats,
	FromTable: AllocFromTable,
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 45, r#"
declare Alloc: AllocLibrary & AllocConstructor
declare function Dealloc(buffer: AllocBuffer): ()
"#);

#[derive(Debug)]
pub struct AllocSnapshot {
    layout: Arc<Layout>,
    item: Item,
    len: usize,
    array: bool,
    bytes: Vec<u8>,
}

impl AllocSnapshot {
    pub fn size(&self) -> usize {
        self.bytes.len()
    }
}

fn schema_of(layout: &Layout, item: Item) -> mlua::Result<Schema> {
    Ok(match item {
        Item::Scalar(kind) => Schema::Kind(kind),
        Item::Record(id) => {
            let record = layout.record(id).ok_or_else(internal)?;
            let mut fields = Vec::with_capacity(record.fields.len());
            for field in record.fields.iter() {
                fields.push(SchemaField { name: field.name.to_string(), key: 0, schema: schema_of(layout, field.item)? });
            }
            Schema::Record(fields)
        }
        Item::Array(id) => {
            let array = layout.array(id).ok_or_else(internal)?;
            Schema::Array(Box::new(schema_of(layout, array.item)?), array.count)
        }
    })
}

fn pin_schema(lua: &Lua, pins: &Table, schema: &mut Schema) -> mlua::Result<()> {
    match schema {
        Schema::Kind(_) => {}
        Schema::Array(element, _) => pin_schema(lua, pins, element)?,
        Schema::Record(fields) => {
            for field in fields {
                let name = lua.create_string(&field.name)?;
                pins.raw_set(&name, true)?;
                field.key = name.as_bytes().as_ptr() as usize;
                pin_schema(lua, pins, &mut field.schema)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn snapshot(lua: &Lua, value: &Value) -> Option<mlua::Result<AllocSnapshot>> {
    let node = alloc_raw::node_of(lua, value)?;
    let layout = node.core.layout.clone();
    Some(match node.view {
        View::Record { record, base } => {
            let item = Item::Record(record);
            read_bytes(&node, base, layout.size(item)).map(|bytes| AllocSnapshot { layout, item, len: 1, array: false, bytes })
        }
        View::Array { item, base, stride, .. } => count(&node).and_then(|len| {
            let size = layout.size(item);
            gather(&node, base, stride, size, 0, len).map(|bytes| AllocSnapshot { layout, item, len, array: true, bytes })
        }),
    })
}

pub(crate) fn restore(lua: &Lua, snapshot: &AllocSnapshot) -> mlua::Result<Value> {
    let (pins, ledger) = state(lua)?;
    let mut schema = schema_of(&snapshot.layout, snapshot.item)?;
    pin_schema(lua, &pins, &mut schema)?;
    let (layout, item) = Layout::build(schema).map_err(failure)?;
    let view = if snapshot.array { View::Array { item, base: 0, stride: layout.size(item), count: Count::Root } } else { View::Record { record: record_id(item)?, base: 0 } };
    let core = Core::new(Arc::new(layout), item, snapshot.len, snapshot.array, ledger.clone()).map_err(fault)?;
    let node = Node { core, view, root: true };
    write_bytes(&node, 0, &snapshot.bytes)?;
    let handle = alloc_raw::push_node(lua, node)?;
    charge(lua, &ledger, snapshot.bytes.len());
    Ok(Value::UserData(handle))
}

fn record_id(item: Item) -> mlua::Result<u32> {
    match item {
        Item::Record(id) => Ok(id),
        _ => Err(internal()),
    }
}
