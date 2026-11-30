use std::sync::Arc;

use mlua::{AnyUserData, Function, Lua, MetaMethod, MultiValue, Table, Thread, UserData, UserDataFields, UserDataMethods, Value};
use regex::Regex;
use serde_json::{Map, Value as Json};

use super::datastore_api::{json_to_lua, root_of};
use super::runtime_handle;
use super::scheduler::ResumeArgs;
use crate::datasection::{Change, Condition, Filter, FindOptions, Projection, Section, Update, UpdateResult};

const MAX_DEPTH: usize = 64;
const METHODS_KEY: &str = "shade.datasection.methods";

#[derive(Clone, Debug)]
pub enum Node {
    Value(Json),
    Array(Vec<Node>),
    Table(Vec<(String, Node)>),
    Op(Arc<Op>),
}

#[derive(Clone, Debug)]
pub enum Op {
    NoValue,
    Eq(Json),
    Ne(Json),
    Gt(Json),
    Gte(Json),
    Lt(Json),
    Lte(Json),
    In(Vec<Json>),
    NotIn(Vec<Json>),
    Exists(bool),
    Contains(Json),
    ContainsAll(Vec<Json>),
    Size(usize),
    ElemMatch(Node),
    StartsWith(String),
    EndsWith(String),
    Includes(String),
    Match(Regex),
    Not(Node),
    And(Vec<Node>),
    Or(Vec<Node>),
    Nor(Vec<Node>),
    Inc(f64),
    Mul(f64),
    Min(Json),
    Max(Json),
    Push(Vec<Json>),
    AddToSet(Vec<Json>),
    Pull(Node),
    PopFirst,
    PopLast,
}

impl Op {
    fn name(&self) -> &'static str {
        match self {
            Op::NoValue => "NoValue",
            Op::Eq(_) => "Eq",
            Op::Ne(_) => "Ne",
            Op::Gt(_) => "Gt",
            Op::Gte(_) => "Gte",
            Op::Lt(_) => "Lt",
            Op::Lte(_) => "Lte",
            Op::In(_) => "In",
            Op::NotIn(_) => "NotIn",
            Op::Exists(_) => "Exists",
            Op::Contains(_) => "Contains",
            Op::ContainsAll(_) => "ContainsAll",
            Op::Size(_) => "Size",
            Op::ElemMatch(_) => "ElemMatch",
            Op::StartsWith(_) => "StartsWith",
            Op::EndsWith(_) => "EndsWith",
            Op::Includes(_) => "Includes",
            Op::Match(_) => "Match",
            Op::Not(_) => "Not",
            Op::And(_) => "And",
            Op::Or(_) => "Or",
            Op::Nor(_) => "Nor",
            Op::Inc(_) => "Inc",
            Op::Mul(_) => "Mul",
            Op::Min(_) => "Min",
            Op::Max(_) => "Max",
            Op::Push(_) => "Push",
            Op::AddToSet(_) => "AddToSet",
            Op::Pull(_) => "Pull",
            Op::PopFirst => "PopFirst",
            Op::PopLast => "PopLast",
        }
    }
}

pub struct QueryOp(pub Arc<Op>);

impl UserData for QueryOp {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "DataQueryOperator");
        fields.add_field_method_get("Kind", |_, this| Ok(this.0.name()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("DataQuery.{}", this.0.name())));
    }
}

fn error(message: impl Into<String>) -> mlua::Error {
    mlua::Error::runtime(message.into())
}

pub fn node_from_lua(value: &Value, depth: usize) -> Result<Node, String> {
    if depth > MAX_DEPTH {
        return Err(String::from("the query is nested too deeply"));
    }
    Ok(match value {
        Value::Nil => Node::Value(Json::Null),
        Value::Boolean(flag) => Node::Value(Json::Bool(*flag)),
        Value::Integer(number) => Node::Value(Json::from(*number)),
        Value::Number(number) => {
            if !number.is_finite() {
                return Err(String::from("NaN and infinity can't be stored or queried"));
            }
            Node::Value(if number.fract() == 0.0 && number.abs() < 9.0e15 { Json::from(*number as i64) } else { Json::from(*number) })
        }
        Value::String(text) => Node::Value(Json::String(text.to_str().map_err(|_| String::from("strings must be valid UTF-8"))?.to_string())),
        Value::UserData(data) => match data.borrow::<QueryOp>() {
            Ok(op) => Node::Op(op.0.clone()),
            Err(_) => return Err(String::from("only DataQuery operators, plain values and tables can be used in a DataSection")),
        },
        Value::Table(table) => {
            let table = &super::unproxy(table);
            let length = table.raw_len();
            let count = table.clone().pairs::<Value, Value>().count();
            if length > 0 && count == length {
                let mut items = Vec::with_capacity(length);
                for index in 1..=length {
                    items.push(node_from_lua(&table.raw_get::<Value>(index).map_err(|error| error.to_string())?, depth + 1)?);
                }
                Node::Array(items)
            } else {
                let mut pairs = Vec::with_capacity(count);
                for pair in table.clone().pairs::<Value, Value>() {
                    let (key, item) = pair.map_err(|error| error.to_string())?;
                    let key = match key {
                        Value::String(key) => key.to_str().map_err(|_| String::from("keys must be valid UTF-8"))?.to_string(),
                        _ => return Err(String::from("tables in a DataSection must use string keys or be arrays")),
                    };
                    pairs.push((key, node_from_lua(&item, depth + 1)?));
                }
                pairs.sort_by(|a, b| a.0.cmp(&b.0));
                Node::Table(pairs)
            }
        }
        other => return Err(format!("a {} can't be stored in a DataSection", other.type_name())),
    })
}

pub fn node_json(node: &Node) -> Result<Json, String> {
    Ok(match node {
        Node::Value(value) => value.clone(),
        Node::Array(items) => Json::Array(items.iter().map(node_json).collect::<Result<_, _>>()?),
        Node::Table(pairs) => {
            let mut map = Map::new();
            for (key, item) in pairs {
                map.insert(key.clone(), node_json(item)?);
            }
            Json::Object(map)
        }
        Node::Op(op) => return Err(format!("DataQuery.{} can't be used as a value here", op.name())),
    })
}

fn has_ops(node: &Node) -> bool {
    match node {
        Node::Op(_) => true,
        Node::Array(items) => items.iter().any(has_ops),
        Node::Table(pairs) => pairs.iter().any(|(_, item)| has_ops(item)),
        Node::Value(_) => false,
    }
}

pub fn filter_from_node(node: &Node) -> Result<Filter, String> {
    match node {
        Node::Value(Json::Null) => Ok(Filter::All),
        Node::Table(pairs) => {
            let mut list = Vec::with_capacity(pairs.len());
            for (path, value) in pairs {
                list.push(Filter::Field(path.clone(), condition_from_node(value)?));
            }
            Ok(match list.len() {
                0 => Filter::All,
                1 => list.remove(0),
                _ => Filter::And(list),
            })
        }
        Node::Array(items) if items.is_empty() => Ok(Filter::All),
        Node::Op(op) => match &**op {
            Op::And(items) => Ok(Filter::And(items.iter().map(filter_from_node).collect::<Result<_, _>>()?)),
            Op::Or(items) => Ok(Filter::Or(items.iter().map(filter_from_node).collect::<Result<_, _>>()?)),
            Op::Nor(items) => Ok(Filter::Nor(items.iter().map(filter_from_node).collect::<Result<_, _>>()?)),
            Op::Not(inner) => Ok(Filter::Not(Box::new(filter_from_node(inner)?))),
            other => Err(format!("DataQuery.{} needs a field: use {{ field = DataQuery.{}(...) }}", other.name(), other.name())),
        },
        _ => Err(String::from("a filter must be a table of fields, DataQuery.And/Or/Nor/Not, or nil")),
    }
}

fn values(items: &[Json]) -> Vec<Json> {
    items.to_vec()
}

pub fn condition_from_node(node: &Node) -> Result<Condition, String> {
    let Node::Op(op) = node else {
        if has_ops(node) {
            return Err(String::from("DataQuery operators can't be nested inside a value; put them directly on a field"));
        }
        return Ok(Condition::Eq(node_json(node)?));
    };
    Ok(match &**op {
        Op::NoValue => Condition::Exists(false),
        Op::Eq(value) => Condition::Eq(value.clone()),
        Op::Ne(value) => Condition::Ne(value.clone()),
        Op::Gt(value) => Condition::Gt(value.clone()),
        Op::Gte(value) => Condition::Gte(value.clone()),
        Op::Lt(value) => Condition::Lt(value.clone()),
        Op::Lte(value) => Condition::Lte(value.clone()),
        Op::In(items) => Condition::In(values(items)),
        Op::NotIn(items) => Condition::NotIn(values(items)),
        Op::Exists(flag) => Condition::Exists(*flag),
        Op::Contains(value) => Condition::Contains(value.clone()),
        Op::ContainsAll(items) => Condition::ContainsAll(values(items)),
        Op::Size(size) => Condition::Size(*size),
        Op::ElemMatch(inner) => match inner {
            Node::Table(_) => Condition::ElemMatch(Box::new(filter_from_node(inner)?)),
            other => Condition::ElemIs(Box::new(condition_from_node(other)?)),
        },
        Op::StartsWith(text) => Condition::StartsWith(text.clone()),
        Op::EndsWith(text) => Condition::EndsWith(text.clone()),
        Op::Includes(text) => Condition::Includes(text.clone()),
        Op::Match(pattern) => Condition::Match(pattern.clone()),
        Op::Not(inner) => Condition::Not(Box::new(condition_from_node(inner)?)),
        Op::And(items) => Condition::AllOf(items.iter().map(condition_from_node).collect::<Result<_, _>>()?),
        Op::Or(items) => Condition::AnyOf(items.iter().map(condition_from_node).collect::<Result<_, _>>()?),
        Op::Nor(items) => Condition::NoneOf(items.iter().map(condition_from_node).collect::<Result<_, _>>()?),
        other => return Err(format!("DataQuery.{} changes a value; use it in an update, not a filter", other.name())),
    })
}

pub fn update_from_node(node: &Node) -> Result<Update, String> {
    let Node::Table(pairs) = node else {
        return Err(String::from("an update must be a table of fields"));
    };
    if pairs.is_empty() {
        return Err(String::from("the update has no fields"));
    }
    let mut changes = Vec::with_capacity(pairs.len());
    for (path, value) in pairs {
        let change = match value {
            Node::Op(op) => match &**op {
                Op::NoValue => Change::Unset,
                Op::Inc(amount) => Change::Inc(*amount),
                Op::Mul(amount) => Change::Mul(*amount),
                Op::Min(value) => Change::Min(value.clone()),
                Op::Max(value) => Change::Max(value.clone()),
                Op::Push(items) => Change::Push(values(items)),
                Op::AddToSet(items) => Change::AddToSet(values(items)),
                Op::Pull(inner) => Change::Pull(condition_from_node(inner)?),
                Op::PopFirst => Change::PopFirst,
                Op::PopLast => Change::PopLast,
                other => return Err(format!("DataQuery.{} is a filter; in an update use a value or Inc, Mul, Min, Max, Push, AddToSet, Pull, PopFirst, PopLast or NoValue", other.name())),
            },
            other => {
                if has_ops(other) {
                    return Err(format!("\"{path}\": DataQuery operators can't be nested inside a value; use a dotted field name such as \"stats.kills\""));
                }
                Change::Set(node_json(other)?)
            }
        };
        changes.push((path.clone(), change));
    }
    Ok(Update(changes))
}

fn document_from_node(node: &Node) -> Result<Map<String, Json>, String> {
    match node {
        Node::Table(_) => match node_json(node)? {
            Json::Object(map) => Ok(map),
            _ => unreachable!("tables become objects"),
        },
        Node::Array(items) if items.is_empty() => Ok(Map::new()),
        Node::Op(op) => Err(format!("DataQuery.{} can't be a document", op.name())),
        _ => Err(String::from("a document must be a table with string keys")),
    }
}

#[derive(Default)]
struct Options {
    find: FindOptions,
    upsert: bool,
    return_new: bool,
}

fn field_list(value: &Value, label: &str) -> mlua::Result<Vec<String>> {
    match value {
        Value::Nil => Ok(Vec::new()),
        Value::String(text) => Ok(vec![text.to_str()?.to_string()]),
        Value::Table(table) => super::unproxy(table).sequence_values::<String>().collect::<mlua::Result<Vec<_>>>().map_err(|_| error(format!("{label} must be a field name or an array of field names"))),
        _ => Err(error(format!("{label} must be a field name or an array of field names"))),
    }
}

fn options_from(value: Option<&Value>) -> mlua::Result<Options> {
    let mut options = Options::default();
    let Some(Value::Table(table)) = value else {
        return match value {
            None | Some(Value::Nil) => Ok(options),
            Some(_) => Err(error("options must be a table")),
        };
    };
    for field in field_list(&table.raw_get::<Value>("Sort")?, "Sort")? {
        let (name, ascending) = match field.strip_prefix('-') {
            Some(name) => (name.to_string(), false),
            None => (field.strip_prefix('+').unwrap_or(&field).to_string(), true),
        };
        options.find.sort.push((name, ascending));
    }
    if let Some(limit) = table.raw_get::<Option<f64>>("Limit")? {
        if !(limit >= 0.0) {
            return Err(error("Limit must be 0 or more"));
        }
        options.find.limit = Some(limit as usize);
    }
    if let Some(skip) = table.raw_get::<Option<f64>>("Skip")? {
        if !(skip >= 0.0) {
            return Err(error("Skip must be 0 or more"));
        }
        options.find.skip = skip as usize;
    }
    let fields = field_list(&table.raw_get::<Value>("Fields")?, "Fields")?;
    if !fields.is_empty() {
        let (excluded, included): (Vec<String>, Vec<String>) = fields.into_iter().partition(|field| field.starts_with('-'));
        let excluded: Vec<String> = excluded.into_iter().map(|field| field[1..].to_string()).collect();
        options.find.fields = if included.is_empty() {
            Projection::Without(excluded)
        } else {
            if excluded.iter().any(|field| field != crate::datasection::ID) {
                return Err(error("Fields can list fields to keep or fields to leave out (with -), not both; only -_id mixes with kept fields"));
            }
            Projection::Only(included, excluded.is_empty())
        };
    }
    options.upsert = table.raw_get::<Option<bool>>("Upsert")?.unwrap_or(false);
    options.return_new = table.raw_get::<Option<bool>>("ReturnNew")?.unwrap_or(true);
    Ok(options)
}

fn filter_arg(value: Option<&Value>) -> mlua::Result<Filter> {
    let node = node_from_lua(value.unwrap_or(&Value::Nil), 0).map_err(error)?;
    filter_from_node(&node).map_err(error)
}

enum Reply {
    Documents(Vec<Json>),
    Document(Option<Json>),
    Value(Json),
    Count(usize),
    Result(UpdateResult),
    Ids(Vec<Json>),
    Nothing,
    Bool(bool),
    Indexes(Vec<crate::datasection::IndexInfo>),
}

impl Reply {
    fn into_lua(self, lua: &Lua) -> mlua::Result<MultiValue> {
        let value = match self {
            Reply::Documents(documents) | Reply::Ids(documents) => {
                let table = lua.create_table_with_capacity(documents.len(), 0)?;
                for (index, document) in documents.iter().enumerate() {
                    table.raw_set(index + 1, json_to_lua(lua, document)?)?;
                }
                Value::Table(table)
            }
            Reply::Document(document) => match document {
                Some(document) => json_to_lua(lua, &document)?,
                None => Value::Nil,
            },
            Reply::Value(value) => json_to_lua(lua, &value)?,
            Reply::Count(count) => Value::Number(count as f64),
            Reply::Result(result) => {
                let table = lua.create_table()?;
                table.set("Matched", result.matched)?;
                table.set("Modified", result.modified)?;
                if let Some(id) = &result.upserted {
                    table.set("UpsertedId", json_to_lua(lua, id)?)?;
                }
                Value::Table(table)
            }
            Reply::Nothing => Value::Nil,
            Reply::Bool(flag) => Value::Boolean(flag),
            Reply::Indexes(indexes) => {
                let table = lua.create_table()?;
                for (position, index) in indexes.iter().enumerate() {
                    let entry = lua.create_table()?;
                    entry.set("Field", index.field.as_str())?;
                    entry.set("Unique", index.unique)?;
                    table.raw_set(position + 1, entry)?;
                }
                Value::Table(table)
            }
        };
        Ok(MultiValue::from_vec(vec![value]))
    }
}

type Job = Box<dyn FnOnce(&Section) -> Result<Reply, String> + Send>;

pub struct LuaDataSection {
    name: String,
    scope: String,
    section: Arc<Section>,
}

impl UserData for LuaDataSection {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "DataSection");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| match key.as_str() {
            "Name" => Ok(Value::String(lua.create_string(&this.name)?)),
            "Scope" => Ok(Value::String(lua.create_string(&this.scope)?)),
            other => {
                let methods: Table = lua.named_registry_value(METHODS_KEY)?;
                match methods.raw_get::<Value>(other)? {
                    Value::Nil => Err(error(format!("{other} is not a valid member of DataSection"))),
                    method => Ok(method),
                }
            }
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("DataSection({})", this.name)));
    }
}

fn yielding(lua: &Lua, wrap_yielding: &Function, prepare: impl Fn(&[Value]) -> mlua::Result<Job> + Send + 'static) -> mlua::Result<Function> {
    let implementation = lua.create_function(move |lua, (thread, args): (Thread, MultiValue)| {
        let args: Vec<Value> = args.into_vec();
        let section = match args.first() {
            Some(Value::UserData(data)) => data.borrow::<LuaDataSection>().map(|this| this.section.clone()).map_err(|_| error("call DataSection methods with a colon, like section:FindAsync()"))?,
            _ => return Err(error("call DataSection methods with a colon, like section:FindAsync()")),
        };
        let job = prepare(&args[1..])?;
        let remote = runtime_handle(lua)?.scheduler.remote();
        crate::tasks::spawn_blocking(move || {
            let args = match job(&section) {
                Ok(reply) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| reply.into_lua(lua)))),
                Err(message) => ResumeArgs::Failure(message),
            };
            remote.resume(thread, args);
        });
        Ok(false)
    })?;
    wrap_yielding.call(implementation)
}

fn node_arg(args: &[Value], index: usize) -> mlua::Result<Node> {
    node_from_lua(args.get(index).unwrap_or(&Value::Nil), 0).map_err(error)
}

fn methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let add = |name: &str, function: Function| table.raw_set(name, function);
    add(
        "InsertAsync",
        yielding(lua, wrap_yielding, |args| {
            let document = document_from_node(&node_arg(args, 0)?).map_err(error)?;
            Ok(Box::new(move |section: &Section| Ok(Reply::Value(section.insert_many(vec![document])?.remove(0)))))
        })?,
    )?;
    add(
        "InsertManyAsync",
        yielding(lua, wrap_yielding, |args| {
            let documents = match node_arg(args, 0)? {
                Node::Array(items) => items.iter().map(document_from_node).collect::<Result<Vec<_>, _>>().map_err(error)?,
                _ => return Err(error("InsertManyAsync takes an array of documents")),
            };
            Ok(Box::new(move |section: &Section| Ok(Reply::Ids(section.insert_many(documents)?))))
        })?,
    )?;
    add(
        "FindAsync",
        yielding(lua, wrap_yielding, |args| {
            let filter = filter_arg(args.first())?;
            let options = options_from(args.get(1))?;
            Ok(Box::new(move |section: &Section| Ok(Reply::Documents(section.find(&filter, &options.find)?))))
        })?,
    )?;
    add(
        "FindOneAsync",
        yielding(lua, wrap_yielding, |args| {
            let filter = filter_arg(args.first())?;
            let mut options = options_from(args.get(1))?;
            options.find.limit = Some(1);
            Ok(Box::new(move |section: &Section| Ok(Reply::Document(section.find(&filter, &options.find)?.into_iter().next()))))
        })?,
    )?;
    add(
        "CountAsync",
        yielding(lua, wrap_yielding, |args| {
            let filter = filter_arg(args.first())?;
            Ok(Box::new(move |section: &Section| Ok(Reply::Count(section.count(&filter)?))))
        })?,
    )?;
    add(
        "DistinctAsync",
        yielding(lua, wrap_yielding, |args| {
            let Some(Value::String(field)) = args.first() else {
                return Err(error("DistinctAsync needs a field name"));
            };
            let field = field.to_str()?.to_string();
            let filter = filter_arg(args.get(1))?;
            Ok(Box::new(move |section: &Section| Ok(Reply::Documents(section.distinct(&field, &filter)?))))
        })?,
    )?;
    for (name, many) in [("UpdateOneAsync", false), ("UpdateManyAsync", true)] {
        add(
            name,
            yielding(lua, wrap_yielding, move |args| {
                let filter = filter_arg(args.first())?;
                let update = update_from_node(&node_arg(args, 1)?).map_err(error)?;
                let options = options_from(args.get(2))?;
                Ok(Box::new(move |section: &Section| Ok(Reply::Result(section.update(&filter, &update, many, options.upsert)?))))
            })?,
        )?;
    }
    add(
        "ReplaceOneAsync",
        yielding(lua, wrap_yielding, |args| {
            let filter = filter_arg(args.first())?;
            let document = document_from_node(&node_arg(args, 1)?).map_err(error)?;
            let options = options_from(args.get(2))?;
            Ok(Box::new(move |section: &Section| Ok(Reply::Result(section.replace(&filter, document, options.upsert)?))))
        })?,
    )?;
    for (name, many) in [("DeleteOneAsync", false), ("DeleteManyAsync", true)] {
        add(
            name,
            yielding(lua, wrap_yielding, move |args| {
                let filter = filter_arg(args.first())?;
                Ok(Box::new(move |section: &Section| Ok(Reply::Count(section.delete(&filter, many)?))))
            })?,
        )?;
    }
    add(
        "FindOneAndUpdateAsync",
        yielding(lua, wrap_yielding, |args| {
            let filter = filter_arg(args.first())?;
            let update = update_from_node(&node_arg(args, 1)?).map_err(error)?;
            let options = options_from(args.get(2))?;
            Ok(Box::new(move |section: &Section| {
                Ok(Reply::Document(section.find_one_and_update(&filter, &update, &options.find.sort, options.upsert, options.return_new, &options.find.fields)?))
            }))
        })?,
    )?;
    add(
        "FindOneAndDeleteAsync",
        yielding(lua, wrap_yielding, |args| {
            let filter = filter_arg(args.first())?;
            let options = options_from(args.get(1))?;
            Ok(Box::new(move |section: &Section| Ok(Reply::Document(section.find_one_and_delete(&filter, &options.find.sort, &options.find.fields)?))))
        })?,
    )?;
    add(
        "CreateIndexAsync",
        yielding(lua, wrap_yielding, |args| {
            let Some(Value::String(field)) = args.first() else {
                return Err(error("CreateIndexAsync needs a field name"));
            };
            let field = field.to_str()?.to_string();
            let unique = match args.get(1) {
                Some(Value::Table(options)) => options.raw_get::<Option<bool>>("Unique")?.unwrap_or(false),
                _ => false,
            };
            Ok(Box::new(move |section: &Section| section.create_index(&field, unique).map(|_| Reply::Nothing)))
        })?,
    )?;
    add(
        "DropIndexAsync",
        yielding(lua, wrap_yielding, |args| {
            let Some(Value::String(field)) = args.first() else {
                return Err(error("DropIndexAsync needs a field name"));
            };
            let field = field.to_str()?.to_string();
            Ok(Box::new(move |section: &Section| Ok(Reply::Bool(section.drop_index(&field)?))))
        })?,
    )?;
    add("GetIndexesAsync", yielding(lua, wrap_yielding, |_| Ok(Box::new(|section: &Section| Ok(Reply::Indexes(section.indexes()?)))))?)?;
    Ok(table)
}

pub fn get_data_section(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Function> {
    let methods = methods(lua, wrap_yielding)?;
    lua.set_named_registry_value(METHODS_KEY, methods)?;
    lua.create_function(|lua, (_, name, scope): (Value, String, Option<String>)| {
        let name = name.trim().to_string();
        if name.is_empty() || name.len() > 50 {
            return Err(error("DataSection names must be 1 to 50 characters"));
        }
        let scope = scope.unwrap_or_else(|| String::from("global"));
        if scope.is_empty() || scope.len() > 50 {
            return Err(error("DataSection scopes must be 1 to 50 characters"));
        }
        let section = crate::datasection::open(&root_of(lua)?, &name, &scope);
        lua.create_userdata(LuaDataSection { name, scope, section })
    })
}

fn operator(lua: &Lua, op: Op) -> mlua::Result<AnyUserData> {
    lua.create_userdata(QueryOp(Arc::new(op)))
}

fn json_arg(value: &Value) -> mlua::Result<Json> {
    node_json(&node_from_lua(value, 0).map_err(error)?).map_err(error)
}

fn list_arg(args: MultiValue, label: &str) -> mlua::Result<Vec<Json>> {
    let args = args.into_vec();
    if args.len() == 1
        && let Value::Table(_) = &args[0]
        && let Json::Array(items) = json_arg(&args[0])?
    {
        return Ok(items);
    }
    if args.is_empty() {
        return Err(error(format!("DataQuery.{label} needs at least one value")));
    }
    args.iter().map(json_arg).collect()
}

fn nodes_arg(args: MultiValue, label: &str) -> mlua::Result<Vec<Node>> {
    let args = args.into_vec();
    let nodes: Vec<Node> = if args.len() == 1 && matches!(&args[0], Value::Table(_)) {
        match node_from_lua(&args[0], 0).map_err(error)? {
            Node::Array(items) => items,
            other => vec![other],
        }
    } else {
        args.iter().map(|value| node_from_lua(value, 0)).collect::<Result<_, _>>().map_err(error)?
    };
    if nodes.is_empty() {
        return Err(error(format!("DataQuery.{label} needs at least one condition")));
    }
    Ok(nodes)
}

fn text_arg(value: Value, label: &str) -> mlua::Result<String> {
    match value {
        Value::String(text) => Ok(text.to_str()?.to_string()),
        _ => Err(error(format!("DataQuery.{label} needs a string"))),
    }
}

fn number_arg(value: Value, label: &str) -> mlua::Result<f64> {
    match value {
        Value::Integer(number) => Ok(number as f64),
        Value::Number(number) if number.is_finite() => Ok(number),
        _ => Err(error(format!("DataQuery.{label} needs a finite number"))),
    }
}

pub fn create_library(lua: &Lua) -> mlua::Result<Table> {
    let library = lua.create_table()?;
    library.set("NoValue", operator(lua, Op::NoValue)?)?;
    library.set("PopFirst", operator(lua, Op::PopFirst)?)?;
    library.set("PopLast", operator(lua, Op::PopLast)?)?;
    type Single = fn(Json) -> Op;
    let singles: [(&str, Single); 9] = [
        ("Eq", Op::Eq),
        ("Ne", Op::Ne),
        ("Gt", Op::Gt),
        ("Gte", Op::Gte),
        ("Lt", Op::Lt),
        ("Lte", Op::Lte),
        ("Contains", Op::Contains),
        ("Min", Op::Min),
        ("Max", Op::Max),
    ];
    for (name, make) in singles {
        library.set(name, lua.create_function(move |lua, value: Value| operator(lua, make(json_arg(&value)?)))?)?;
    }
    type Many = fn(Vec<Json>) -> Op;
    let lists: [(&'static str, Many); 5] = [("In", Op::In), ("NotIn", Op::NotIn), ("ContainsAll", Op::ContainsAll), ("Push", Op::Push), ("AddToSet", Op::AddToSet)];
    for (name, make) in lists {
        library.set(name, lua.create_function(move |lua, args: MultiValue| operator(lua, make(list_arg(args, name)?)))?)?;
    }
    type Logical = fn(Vec<Node>) -> Op;
    let logicals: [(&'static str, Logical); 3] = [("And", Op::And), ("Or", Op::Or), ("Nor", Op::Nor)];
    for (name, make) in logicals {
        library.set(name, lua.create_function(move |lua, args: MultiValue| operator(lua, make(nodes_arg(args, name)?)))?)?;
    }
    library.set("Not", lua.create_function(|lua, value: Value| operator(lua, Op::Not(node_from_lua(&value, 0).map_err(error)?)))?)?;
    library.set("ElemMatch", lua.create_function(|lua, value: Value| operator(lua, Op::ElemMatch(node_from_lua(&value, 0).map_err(error)?)))?)?;
    library.set("Pull", lua.create_function(|lua, value: Value| operator(lua, Op::Pull(node_from_lua(&value, 0).map_err(error)?)))?)?;
    library.set("Exists", lua.create_function(|lua, flag: Option<bool>| operator(lua, Op::Exists(flag.unwrap_or(true))))?)?;
    library.set(
        "Size",
        lua.create_function(|lua, value: Value| {
            let size = number_arg(value, "Size")?;
            if size < 0.0 || size.fract() != 0.0 {
                return Err(error("DataQuery.Size needs a whole number of 0 or more"));
            }
            operator(lua, Op::Size(size as usize))
        })?,
    )?;
    library.set("Inc", lua.create_function(|lua, value: Option<Value>| operator(lua, Op::Inc(number_arg(value.unwrap_or(Value::Integer(1)), "Inc")?)))?)?;
    library.set("Mul", lua.create_function(|lua, value: Value| operator(lua, Op::Mul(number_arg(value, "Mul")?)))?)?;
    library.set("StartsWith", lua.create_function(|lua, value: Value| operator(lua, Op::StartsWith(text_arg(value, "StartsWith")?)))?)?;
    library.set("EndsWith", lua.create_function(|lua, value: Value| operator(lua, Op::EndsWith(text_arg(value, "EndsWith")?)))?)?;
    library.set("Includes", lua.create_function(|lua, value: Value| operator(lua, Op::Includes(text_arg(value, "Includes")?)))?)?;
    library.set(
        "Match",
        lua.create_function(|lua, (pattern, flags): (Value, Option<String>)| {
            let pattern = text_arg(pattern, "Match")?;
            let pattern = match flags.as_deref() {
                Some(flags) if !flags.is_empty() => format!("(?{flags}){pattern}"),
                _ => pattern,
            };
            let regex = regex::RegexBuilder::new(&pattern).size_limit(1 << 20).build().map_err(|problem| error(format!("DataQuery.Match: {problem}")))?;
            operator(lua, Op::Match(regex))
        })?,
    )?;
    library.set_readonly(true);
    Ok(library)
}

crate::luau_types!(
    crate::typedefs::TypeSection::Declarations,
    41,
    r#"
declare extern type DataQueryOperator with
	Kind: string
end
export type DataSectionDocument = { [string]: any }
export type DataSectionOptions = {
	Sort: (string | { string })?,
	Limit: number?,
	Skip: number?,
	Fields: { string }?,
	Upsert: boolean?,
	ReturnNew: boolean?,
}
export type DataSectionResult = { Matched: number, Modified: number, UpsertedId: (string | number)? }
export type DataSectionFilter = { [string]: any } | DataQueryOperator
export type DataSection = {
	Name: string,
	Scope: string,
	InsertAsync: (self: DataSection, document: DataSectionDocument) -> string | number,
	InsertManyAsync: (self: DataSection, documents: { DataSectionDocument }) -> { string | number },
	FindAsync: (self: DataSection, filter: DataSectionFilter?, options: DataSectionOptions?) -> { DataSectionDocument },
	FindOneAsync: (self: DataSection, filter: DataSectionFilter?, options: DataSectionOptions?) -> DataSectionDocument?,
	CountAsync: (self: DataSection, filter: DataSectionFilter?) -> number,
	DistinctAsync: (self: DataSection, field: string, filter: DataSectionFilter?) -> { any },
	UpdateOneAsync: (self: DataSection, filter: DataSectionFilter?, update: { [string]: any }, options: DataSectionOptions?) -> DataSectionResult,
	UpdateManyAsync: (self: DataSection, filter: DataSectionFilter?, update: { [string]: any }, options: DataSectionOptions?) -> DataSectionResult,
	ReplaceOneAsync: (self: DataSection, filter: DataSectionFilter?, document: DataSectionDocument, options: DataSectionOptions?) -> DataSectionResult,
	DeleteOneAsync: (self: DataSection, filter: DataSectionFilter?) -> number,
	DeleteManyAsync: (self: DataSection, filter: DataSectionFilter?) -> number,
	FindOneAndUpdateAsync: (self: DataSection, filter: DataSectionFilter?, update: { [string]: any }, options: DataSectionOptions?) -> DataSectionDocument?,
	FindOneAndDeleteAsync: (self: DataSection, filter: DataSectionFilter?, options: DataSectionOptions?) -> DataSectionDocument?,
	CreateIndexAsync: (self: DataSection, field: string, options: { Unique: boolean? }?) -> (),
	DropIndexAsync: (self: DataSection, field: string) -> boolean,
	GetIndexesAsync: (self: DataSection) -> { { Field: string, Unique: boolean } },
}
declare DataQuery: {
	NoValue: DataQueryOperator,
	PopFirst: DataQueryOperator,
	PopLast: DataQueryOperator,
	Eq: (value: any) -> DataQueryOperator,
	Ne: (value: any) -> DataQueryOperator,
	Gt: (value: any) -> DataQueryOperator,
	Gte: (value: any) -> DataQueryOperator,
	Lt: (value: any) -> DataQueryOperator,
	Lte: (value: any) -> DataQueryOperator,
	In: (...any) -> DataQueryOperator,
	NotIn: (...any) -> DataQueryOperator,
	Exists: (exists: boolean?) -> DataQueryOperator,
	Contains: (value: any) -> DataQueryOperator,
	ContainsAll: (...any) -> DataQueryOperator,
	Size: (size: number) -> DataQueryOperator,
	ElemMatch: (filter: any) -> DataQueryOperator,
	StartsWith: (text: string) -> DataQueryOperator,
	EndsWith: (text: string) -> DataQueryOperator,
	Includes: (text: string) -> DataQueryOperator,
	Match: (pattern: string, flags: string?) -> DataQueryOperator,
	Not: (condition: any) -> DataQueryOperator,
	And: (...any) -> DataQueryOperator,
	Or: (...any) -> DataQueryOperator,
	Nor: (...any) -> DataQueryOperator,
	Inc: (amount: number?) -> DataQueryOperator,
	Mul: (factor: number) -> DataQueryOperator,
	Min: (value: any) -> DataQueryOperator,
	Max: (value: any) -> DataQueryOperator,
	Push: (...any) -> DataQueryOperator,
	AddToSet: (...any) -> DataQueryOperator,
	Pull: (condition: any) -> DataQueryOperator,
}
"#
);

crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("DataStoreService"),
    1,
    r#"
function GetDataSection(self, name: string, scope: string?): DataSection
"#
);
