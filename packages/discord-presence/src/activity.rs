use serde_json::{Map, Value};
use shade_core::mlua::{Error, Table, Value as LuaValue};

pub const FIELDS: &[&str] = &[
    "Details",
    "State",
    "LargeImage",
    "LargeText",
    "SmallImage",
    "SmallText",
    "StartTimestamp",
    "EndTimestamp",
    "Elapsed",
    "PartySize",
    "PartyMax",
    "Buttons",
];
const MAX_TEXT: usize = 128;
const MAX_IMAGE: usize = 256;
const MAX_LABEL: usize = 32;
const MAX_URL: usize = 512;
const MAX_BUTTONS: usize = 2;

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or_default()
}

pub fn check_application_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err(String::from(
            "Set DiscordService.ApplicationId first: create an application at https://discord.com/developers/applications and copy its Application ID",
        ));
    }
    if !id.chars().all(|character| character.is_ascii_digit()) || id.len() < 15 || id.len() > 21 {
        return Err(format!("DiscordService.ApplicationId {id:?} is not a Discord Application ID (a 17 to 20 digit number from the Developer Portal)"));
    }
    Ok(())
}

fn clip(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => text[..end].to_string(),
        None => text.to_string(),
    }
}

fn text(field: &str, value: LuaValue, limit: usize) -> Result<Option<String>, Error> {
    match value {
        LuaValue::Nil => Ok(None),
        LuaValue::String(text) => {
            let text = text.to_str()?.trim().to_string();
            Ok((!text.is_empty()).then(|| clip(&text, limit)))
        }
        LuaValue::Integer(number) => Ok(Some(number.to_string())),
        LuaValue::Number(number) => Ok(Some(number.to_string())),
        other => Err(Error::runtime(format!("activity.{field} must be a string, got {}", other.type_name()))),
    }
}

fn number(field: &str, value: LuaValue) -> Result<Option<f64>, Error> {
    match value {
        LuaValue::Nil => Ok(None),
        LuaValue::Integer(number) => Ok(Some(number as f64)),
        LuaValue::Number(number) if number.is_finite() => Ok(Some(number)),
        other => Err(Error::runtime(format!("activity.{field} must be a number, got {}", other.type_name()))),
    }
}

fn seconds(value: f64) -> u64 {
    let value = value.max(0.0);
    if value > 100_000_000_000.0 { (value / 1000.0) as u64 } else { value as u64 }
}

fn buttons(value: LuaValue) -> Result<Vec<Value>, Error> {
    let LuaValue::Table(list) = value else {
        return match value {
            LuaValue::Nil => Ok(Vec::new()),
            other => Err(Error::runtime(format!("activity.Buttons must be a list of {{ Label = ..., Url = ... }}, got {}", other.type_name()))),
        };
    };
    let mut result = Vec::new();
    for (position, entry) in list.sequence_values::<LuaValue>().enumerate() {
        let LuaValue::Table(button) = entry? else {
            return Err(Error::runtime(format!("activity.Buttons[{}] must be a table with Label and Url", position + 1)));
        };
        let label = text("Buttons.Label", button.get("Label")?, MAX_LABEL)?.ok_or_else(|| Error::runtime(format!("activity.Buttons[{}] needs a Label", position + 1)))?;
        let url: String = text("Buttons.Url", button.get("Url")?, MAX_URL * 2)?.ok_or_else(|| Error::runtime(format!("activity.Buttons[{}] needs a Url", position + 1)))?;
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) || url.len() > MAX_URL {
            return Err(Error::runtime(format!("activity.Buttons[{}].Url must be an http(s) link of at most {MAX_URL} characters", position + 1)));
        }
        result.push(serde_json::json!({ "label": label, "url": url }));
    }
    if result.len() > MAX_BUTTONS {
        return Err(Error::runtime(format!("Discord shows at most {MAX_BUTTONS} buttons, got {}", result.len())));
    }
    Ok(result)
}

pub fn from_table(table: &Table, now: u64, elapsed_start: &dyn Fn(u64) -> u64) -> Result<Value, Error> {
    let mut activity = Map::new();
    let mut assets = Map::new();
    let mut timestamps = Map::new();
    let mut elapsed = false;
    let mut party = (None, None);
    for pair in table.pairs::<LuaValue, LuaValue>() {
        let (key, value) = pair?;
        let key = match key {
            LuaValue::String(key) => key.to_str()?.to_string(),
            other => return Err(Error::runtime(format!("activity keys must be strings, got {}", other.type_name()))),
        };
        match key.as_str() {
            "Details" | "State" => {
                if let Some(text) = text(&key, value, MAX_TEXT)? {
                    activity.insert(key.to_ascii_lowercase(), Value::String(text));
                }
            }
            "LargeImage" | "SmallImage" => {
                if let Some(text) = text(&key, value, MAX_IMAGE)? {
                    let name = if key == "LargeImage" { "large_image" } else { "small_image" };
                    assets.insert(name.to_string(), Value::String(text));
                }
            }
            "LargeText" | "SmallText" => {
                if let Some(text) = text(&key, value, MAX_TEXT)? {
                    let name = if key == "LargeText" { "large_text" } else { "small_text" };
                    assets.insert(name.to_string(), Value::String(text));
                }
            }
            "StartTimestamp" | "EndTimestamp" => {
                if let Some(number) = number(&key, value)? {
                    timestamps.insert(String::from(if key == "StartTimestamp" { "start" } else { "end" }), Value::from(seconds(number)));
                }
            }
            "Elapsed" => match value {
                LuaValue::Boolean(flag) => elapsed = flag,
                LuaValue::Nil => {}
                other => return Err(Error::runtime(format!("activity.Elapsed must be a boolean, got {}", other.type_name()))),
            },
            "PartySize" => party.0 = number(&key, value)?.map(|number| number.max(0.0) as u64),
            "PartyMax" => party.1 = number(&key, value)?.map(|number| number.max(0.0) as u64),
            "Buttons" => {
                let list = buttons(value)?;
                if !list.is_empty() {
                    activity.insert(String::from("buttons"), Value::Array(list));
                }
            }
            other => return Err(Error::runtime(format!("unknown activity field {other:?}; expected one of {}", FIELDS.join(", ")))),
        }
    }
    if elapsed && !timestamps.contains_key("start") {
        timestamps.insert(String::from("start"), Value::from(elapsed_start(now)));
    }
    if !assets.is_empty() {
        activity.insert(String::from("assets"), Value::Object(assets));
    }
    if !timestamps.is_empty() {
        activity.insert(String::from("timestamps"), Value::Object(timestamps));
    }
    match party {
        (Some(size), Some(max)) if max > 0 => {
            activity.insert(String::from("party"), serde_json::json!({ "id": format!("shade-{}", std::process::id()), "size": [size.min(max), max] }));
        }
        (None, None) => {}
        _ => return Err(Error::runtime("activity.PartySize and activity.PartyMax go together, and PartyMax must be above 0")),
    }
    Ok(Value::Object(activity))
}
