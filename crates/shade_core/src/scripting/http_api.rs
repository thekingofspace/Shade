use std::fmt::Write as _;

use mlua::{Error, Function, IntoLua, Lua, Table, Value};
use serde_json::Value as Json;

use crate::enums::{HttpContentType, ShadeEnum};
use crate::http::{HttpRequest, HttpResponse, clamp_timeout};
use crate::instance::Instance;
use crate::instance::classes::HttpServiceState;

pub const MAX_JSON_DEPTH: usize = 128;

enum PathPart {
    Key(String),
    Index(usize),
}

fn describe_path(path: &[PathPart]) -> String {
    let mut out = String::from("value");
    for part in path {
        match part {
            PathPart::Index(index) => {
                let _ = write!(out, "[{index}]");
            }
            PathPart::Key(key) => {
                let plain = key.chars().next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_') && key.chars().all(|character| character.is_ascii_alphanumeric() || character == '_');
                if plain {
                    let _ = write!(out, ".{key}");
                } else {
                    let _ = write!(out, "[{key:?}]");
                }
            }
        }
    }
    out
}

fn kind_of(lua: &Lua, value: &Value) -> String {
    lua.globals()
        .get::<Function>("typeof")
        .and_then(|typeof_function| typeof_function.call::<String>(value.clone()))
        .unwrap_or_else(|_| value.type_name().to_string())
}

fn with_article(word: &str) -> String {
    let vowel = word.chars().next().is_some_and(|first| "AEIOUaeiou".contains(first));
    format!("{} {word}", if vowel { "an" } else { "a" })
}

fn encode_error(path: &[PathPart], message: impl std::fmt::Display) -> Error {
    Error::runtime(format!("HttpService:JSONEncode: {}: {message}", describe_path(path)))
}

fn json_number(value: f64, path: &[PathPart]) -> mlua::Result<Json> {
    if !value.is_finite() {
        return Err(encode_error(path, "JSON can't hold NaN or infinity"));
    }
    if value.fract() == 0.0 && value.abs() < 9.007_199_254_740_992e15 {
        return Ok(Json::from(value as i64));
    }
    serde_json::Number::from_f64(value).map(Json::Number).ok_or_else(|| encode_error(path, "JSON can't hold this number"))
}

fn array_index(key: &Value) -> Option<usize> {
    match key {
        Value::Integer(index) if *index >= 1 => Some(*index as usize),
        Value::Number(index) if *index >= 1.0 && index.fract() == 0.0 && *index < 9.007_199_254_740_992e15 => Some(*index as usize),
        _ => None,
    }
}

fn encode_table(lua: &Lua, table: &Table, path: &mut Vec<PathPart>, seen: &mut Vec<*const std::ffi::c_void>) -> mlua::Result<Json> {
    let table = super::unproxy(table);
    let pointer = table.to_pointer();
    if seen.contains(&pointer) {
        return Err(encode_error(path, "the table refers back to itself (a cycle)"));
    }
    if seen.len() >= MAX_JSON_DEPTH {
        return Err(encode_error(path, format!("tables are nested more than {MAX_JSON_DEPTH} levels deep")));
    }
    let mut count = 0usize;
    let mut highest = 0usize;
    let mut has_keys = false;
    for pair in table.pairs::<Value, Value>() {
        let (key, _) = pair?;
        count += 1;
        match &key {
            Value::String(_) => has_keys = true,
            other => match array_index(other) {
                Some(index) => highest = highest.max(index),
                None => {
                    let shown = match other {
                        Value::Integer(number) => number.to_string(),
                        Value::Number(number) => number.to_string(),
                        _ => with_article(&kind_of(lua, other)),
                    };
                    return Err(encode_error(path, format!("tables need string keys or array indices 1..n, found the key {shown}")));
                }
            },
        }
    }
    if has_keys && highest > 0 {
        return Err(encode_error(path, "a table can't mix array items with string keys"));
    }
    seen.push(pointer);
    let result = if has_keys {
        let mut map = serde_json::Map::new();
        for pair in table.pairs::<Value, Value>() {
            let (key, item) = pair?;
            let Value::String(key) = key else { continue };
            let key = match key.to_str() {
                Ok(key) => key.to_string(),
                Err(_) => return Err(encode_error(path, "a key isn't valid UTF-8")),
            };
            path.push(PathPart::Key(key.clone()));
            let encoded = encode_value(lua, &item, path, seen);
            path.pop();
            map.insert(key, encoded?);
        }
        Ok(Json::Object(map))
    } else if highest != count {
        let missing = (1..=highest).find(|index| table.raw_get::<Value>(*index).map(|value| value.is_nil()).unwrap_or(true)).unwrap_or(1);
        Err(encode_error(path, format!("the array has a hole: index {missing} is nil")))
    } else {
        let mut items = Vec::with_capacity(count);
        for index in 1..=count {
            path.push(PathPart::Index(index));
            let encoded = encode_value(lua, &table.raw_get::<Value>(index)?, path, seen);
            path.pop();
            items.push(encoded?);
        }
        Ok(Json::Array(items))
    };
    seen.pop();
    result
}

fn encode_value(lua: &Lua, value: &Value, path: &mut Vec<PathPart>, seen: &mut Vec<*const std::ffi::c_void>) -> mlua::Result<Json> {
    match value {
        Value::Nil => Ok(Json::Null),
        Value::Boolean(flag) => Ok(Json::Bool(*flag)),
        Value::Integer(number) => Ok(Json::from(*number)),
        Value::Number(number) => json_number(*number, path),
        Value::String(text) => match text.to_str() {
            Ok(text) => Ok(Json::String(text.to_string())),
            Err(_) => Err(encode_error(path, "the string isn't valid UTF-8")),
        },
        Value::Table(table) => encode_table(lua, table, path, seen),
        other => Err(encode_error(
            path,
            format!("JSON can't hold {}; convert it to a table, string, number or boolean first", with_article(&kind_of(lua, other))),
        )),
    }
}

pub fn encode_json(lua: &Lua, value: &Value) -> mlua::Result<String> {
    let json = encode_value(lua, value, &mut Vec::new(), &mut Vec::new())?;
    serde_json::to_string(&json).map_err(|error| Error::runtime(format!("HttpService:JSONEncode: {error}")))
}

pub fn decode_json(lua: &Lua, text: &[u8]) -> mlua::Result<Value> {
    let json: Json = serde_json::from_slice(text).map_err(|error| Error::runtime(format!("HttpService:JSONDecode: {error}")))?;
    super::datastore_api::json_to_lua(lua, &json)
}

fn http_enabled(service: &Instance) -> mlua::Result<()> {
    if service.with_state(|state: &HttpServiceState| state.http_enabled).unwrap_or(true) {
        Ok(())
    } else {
        Err(Error::runtime("Http requests are not enabled. Set HttpService.HttpEnabled to true to allow them"))
    }
}

fn bytes_of(value: &Value, what: &str) -> mlua::Result<Vec<u8>> {
    match value {
        Value::String(text) => Ok(text.as_bytes().to_vec()),
        Value::Buffer(buffer) => Ok(buffer.to_vec()),
        Value::Integer(_) | Value::Number(_) => Ok(value.to_string()?.into_bytes()),
        other => Err(Error::runtime(format!("{what} must be a string or buffer, got {}", other.type_name()))),
    }
}

fn read_headers(table: &Table, request: &mut HttpRequest) -> mlua::Result<()> {
    let table = super::unproxy(table);
    for pair in table.pairs::<Value, Value>() {
        let (name, value) = pair?;
        let Value::String(name) = name else {
            return Err(Error::runtime(format!("Headers keys must be strings, got {}", name.type_name())));
        };
        let name = name.to_str()?.to_string();
        let value = match value {
            Value::String(text) => text.to_str()?.to_string(),
            Value::Integer(_) | Value::Number(_) | Value::Boolean(_) => value.to_string()?,
            other => return Err(Error::runtime(format!("the value of header \"{name}\" must be a string, got {}", other.type_name()))),
        };
        request.headers.retain(|(existing, _)| !existing.eq_ignore_ascii_case(&name));
        request.headers.push((name, value));
    }
    Ok(())
}

fn headers_argument(value: &Value, request: &mut HttpRequest) -> mlua::Result<()> {
    match value {
        Value::Nil => Ok(()),
        Value::Table(table) => read_headers(table, request),
        other => Err(Error::runtime(format!("headers must be a table of strings, got {}", other.type_name()))),
    }
}

fn request_options(options: &Table) -> mlua::Result<HttpRequest> {
    let options = super::unproxy(options);
    let url = match options.get::<Value>("Url")? {
        Value::String(text) => text.to_str()?.to_string(),
        Value::Nil => return Err(Error::runtime("RequestAsync needs a Url")),
        other => return Err(Error::runtime(format!("Url must be a string, got {}", other.type_name()))),
    };
    let method = match options.get::<Value>("Method")? {
        Value::Nil => String::from("GET"),
        Value::String(text) => text.to_str()?.to_string(),
        other => return Err(Error::runtime(format!("Method must be a string, got {}", other.type_name()))),
    };
    let mut request = HttpRequest::new(&method, url);
    match options.get::<Value>("Headers")? {
        Value::Nil => {}
        Value::Table(table) => read_headers(&table, &mut request)?,
        other => return Err(Error::runtime(format!("Headers must be a table, got {}", other.type_name()))),
    }
    match options.get::<Value>("Body")? {
        Value::Nil => {}
        body => request.body = Some(bytes_of(&body, "Body")?),
    }
    match options.get::<Value>("Timeout")? {
        Value::Nil => {}
        Value::Integer(seconds) => request.timeout = clamp_timeout(seconds as f64),
        Value::Number(seconds) => request.timeout = clamp_timeout(seconds),
        other => return Err(Error::runtime(format!("Timeout must be a number of seconds, got {}", other.type_name()))),
    }
    crate::http::validate(&request).map_err(|message| Error::runtime(format!("RequestAsync: {message}")))?;
    Ok(request)
}

fn content_type(value: &Value) -> mlua::Result<String> {
    match value {
        Value::Nil => Ok(HttpContentType::ApplicationJson.mime().to_string()),
        Value::String(text) => Ok(text.to_str()?.to_string()),
        Value::UserData(data) => {
            let item = data.borrow::<super::enum_api::LuaEnumItem>().map_err(|_| Error::runtime("content type must be an Enum.HttpContentType item or a MIME type string"))?.0;
            HttpContentType::from_item(item)
                .map(|kind| kind.mime().to_string())
                .ok_or_else(|| Error::runtime(format!("content type must be an Enum.HttpContentType item, got {item}")))
        }
        other => Err(Error::runtime(format!("content type must be an Enum.HttpContentType item or a MIME type string, got {}", other.type_name()))),
    }
}

struct ResponseValue(HttpResponse);

impl IntoLua for ResponseValue {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let response = self.0;
        let table = lua.create_table()?;
        table.raw_set("Success", response.success())?;
        table.raw_set("StatusCode", response.status)?;
        table.raw_set("StatusMessage", response.status_message)?;
        let headers = lua.create_table_with_capacity(0, response.headers.len())?;
        for (name, value) in response.headers {
            headers.raw_set(name, value)?;
        }
        table.raw_set("Headers", headers)?;
        table.raw_set("Body", lua.create_string(&response.body)?)?;
        Ok(Value::Table(table))
    }
}

struct BodyValue(Vec<u8>);

impl IntoLua for BodyValue {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        lua.create_string(&self.0).map(Value::String)
    }
}

async fn body_of(request: mlua::Result<HttpRequest>, method: &'static str) -> mlua::Result<BodyValue> {
    let request = request?;
    let response = crate::http::send(request).await.map_err(|message| Error::runtime(format!("{method}: {message}")))?;
    if !response.success() {
        return Err(Error::runtime(format!("HTTP {} ({})", response.status, response.status_message)));
    }
    Ok(BodyValue(response.body))
}

fn get_request(this: &Instance, url: String, nocache: Value, headers: Value) -> mlua::Result<HttpRequest> {
    http_enabled(this)?;
    let mut request = HttpRequest::new("GET", url);
    match nocache {
        Value::Nil | Value::Boolean(_) => headers_argument(&headers, &mut request)?,
        table @ Value::Table(_) => headers_argument(&table, &mut request)?,
        other => return Err(Error::runtime(format!("GetAsync's second argument is nocache (boolean) or headers (table), got {}", other.type_name()))),
    }
    crate::http::validate(&request).map_err(|message| Error::runtime(format!("GetAsync: {message}")))?;
    Ok(request)
}

fn post_request(this: &Instance, url: String, data: Value, kind: Value, compress: Value, headers: Value) -> mlua::Result<HttpRequest> {
    http_enabled(this)?;
    let mut request = HttpRequest::new("POST", url);
    let mut body = bytes_of(&data, "PostAsync data")?;
    let compress = match compress {
        Value::Nil => {
            headers_argument(&headers, &mut request)?;
            false
        }
        Value::Boolean(flag) => {
            headers_argument(&headers, &mut request)?;
            flag
        }
        table @ Value::Table(_) => {
            headers_argument(&table, &mut request)?;
            false
        }
        other => return Err(Error::runtime(format!("PostAsync's fourth argument is compress (boolean) or headers (table), got {}", other.type_name()))),
    };
    if !request.has_header("Content-Type") {
        request.headers.push((String::from("Content-Type"), content_type(&kind)?));
    }
    if compress {
        body = crate::http::gzip(&body).map_err(|message| Error::runtime(format!("PostAsync: could not compress the body: {message}")))?;
        request.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("Content-Encoding"));
        request.headers.push((String::from("Content-Encoding"), String::from("gzip")));
    }
    request.body = Some(body);
    crate::http::validate(&request).map_err(|message| Error::runtime(format!("PostAsync: {message}")))?;
    Ok(request)
}

pub fn http_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "RequestAsync",
            super::async_function(lua, |(this, options): (Instance, Table)| {
                let request = http_enabled(&this).and_then(|()| request_options(&options));
                async move {
                    let response = crate::http::send(request?).await.map_err(|message| Error::runtime(format!("RequestAsync: {message}")))?;
                    Ok(ResponseValue(response))
                }
            })?,
        ),
        (
            "GetAsync",
            super::async_function(lua, |(this, url, nocache, headers): (Instance, String, Value, Value)| body_of(get_request(&this, url, nocache, headers), "GetAsync"))?,
        ),
        (
            "PostAsync",
            super::async_function(lua, |(this, url, data, kind, compress, headers): (Instance, String, Value, Value, Value, Value)| {
                body_of(post_request(&this, url, data, kind, compress, headers), "PostAsync")
            })?,
        ),
        ("JSONEncode", lua.create_function(|lua, (_, value): (Instance, Value)| encode_json(lua, &value))?),
        (
            "JSONDecode",
            lua.create_function(|lua, (_, text): (Instance, Value)| match &text {
                Value::String(text) => decode_json(lua, &text.as_bytes()),
                other => Err(Error::runtime(format!("HttpService:JSONDecode expects a string, got {}", other.type_name()))),
            })?,
        ),
        (
            "UrlEncode",
            lua.create_function(|_, (_, text): (Instance, Value)| match &text {
                Value::String(text) => Ok(crate::http::url_encode(&text.as_bytes())),
                Value::Integer(_) | Value::Number(_) => Ok(crate::http::url_encode(text.to_string()?.as_bytes())),
                other => Err(Error::runtime(format!("HttpService:UrlEncode expects a string, got {}", other.type_name()))),
            })?,
        ),
        (
            "GenerateGUID",
            lua.create_function(|_, (_, braces): (Instance, Option<bool>)| {
                let guid = uuid::Uuid::new_v4().to_string().to_ascii_uppercase();
                Ok(if braces.unwrap_or(true) { format!("{{{guid}}}") } else { guid })
            })?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 70, r#"
export type HttpRequestOptions = {
    Url: string,
    Method: ("GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS" | string)?,
    Headers: { [string]: string }?,
    Body: (string | buffer)?,
    Timeout: number?,
}
export type HttpResponse = {
    Success: boolean,
    StatusCode: number,
    StatusMessage: string,
    Headers: { [string]: string },
    Body: string,
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("HttpService"), 0, r#"
function RequestAsync(self, options: HttpRequestOptions): HttpResponse
function GetAsync(self, url: string, nocache: (boolean | { [string]: string })?, headers: { [string]: string }?): string
function PostAsync(self, url: string, data: string | buffer, contentType: (EnumHttpContentType | string)?, compress: (boolean | { [string]: string })?, headers: { [string]: string }?): string
function JSONEncode(self, value: any): string
function JSONDecode(self, json: string): any
function UrlEncode(self, text: string): string
function GenerateGUID(self, wrapInCurlyBraces: boolean?): string
"#);
