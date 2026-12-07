use serde_json::{Map, Number, Value as Json, json};
use shade_net::{Packet, Table, Value};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 {
        return Err(String::from("hex text has an odd length"));
    }
    (0..text.len()).step_by(2).map(|index| u8::from_str_radix(&text[index..index + 2], 16).map_err(|_| String::from("invalid hex text"))).collect()
}

fn floats(values: &[f32]) -> Json {
    Json::Array(values.iter().map(|value| Number::from_f64(*value as f64).map(Json::Number).unwrap_or(Json::Null)).collect())
}

fn tagged(tag: &str, value: Json) -> Json {
    let mut map = Map::new();
    map.insert(format!("${tag}"), value);
    Json::Object(map)
}

pub fn to_json(value: &Value) -> Json {
    match value {
        Value::Nil => Json::Null,
        Value::Bool(value) => Json::Bool(*value),
        Value::Number(value) => Number::from_f64(*value).map(Json::Number).unwrap_or(Json::Null),
        Value::String(bytes) => Json::String(String::from_utf8_lossy(bytes).into_owned()),
        Value::Buffer(bytes) => tagged("buffer", Json::String(hex(bytes))),
        Value::Vector2(values) => tagged("Vector2", floats(values)),
        Value::Vector3(values) => tagged("Vector3", floats(values)),
        Value::CFrame(values) => tagged("CFrame", floats(values)),
        Value::Color3(values) => tagged("Color3", floats(values)),
        Value::UDim(values) => tagged("UDim", floats(values)),
        Value::UDim2(values) => tagged("UDim2", floats(values)),
        Value::Rect(values) => tagged("Rect", floats(values)),
        Value::Ray(values) => tagged("Ray", floats(values)),
        Value::ColorSequence(keypoints) => tagged("ColorSequence", Json::Array(keypoints.iter().map(|keypoint| floats(keypoint)).collect())),
        Value::NumberSequence(keypoints) => tagged("NumberSequence", Json::Array(keypoints.iter().map(|keypoint| floats(keypoint)).collect())),
        Value::EnumItem { enum_name, value } => tagged("EnumItem", json!([enum_name, value])),
        Value::Packet(packet) => tagged("Packet", packet.decode().map(|value| to_json(&value)).unwrap_or(Json::Null)),
        Value::Asset { id, kind, bytes } => tagged("Asset", json!([id, kind, hex(bytes)])),
        Value::Alloc { schema, count, bytes } => tagged("Alloc", json!([to_json(schema), count, hex(bytes)])),
        Value::Table(table) => {
            if table.map.is_empty() {
                return Json::Array(table.array.iter().map(to_json).collect());
            }
            if table.array.is_empty() && table.map.iter().all(|(key, _)| key.as_str().is_some_and(|key| !key.starts_with('$'))) {
                return Json::Object(table.map.iter().map(|(key, value)| (key.as_str().unwrap_or_default().to_string(), to_json(value))).collect());
            }
            tagged(
                "table",
                json!({
                    "array": table.array.iter().map(to_json).collect::<Vec<_>>(),
                    "map": table.map.iter().map(|(key, value)| json!([to_json(key), to_json(value)])).collect::<Vec<_>>(),
                }),
            )
        }
    }
}

fn float_array<const N: usize>(value: &Json, tag: &str) -> Result<[f32; N], String> {
    let items = value.as_array().filter(|items| items.len() == N).ok_or_else(|| format!("${tag} needs an array of {N} numbers"))?;
    let mut result = [0.0f32; N];
    for (slot, item) in result.iter_mut().zip(items) {
        *slot = item.as_f64().ok_or_else(|| format!("${tag} needs numbers"))? as f32;
    }
    Ok(result)
}

fn text(value: Option<&Json>, what: &str) -> Result<String, String> {
    value.and_then(Json::as_str).map(str::to_string).ok_or_else(|| format!("{what} must be a string"))
}

pub fn from_json(value: &Json) -> Result<Value, String> {
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(value) => Value::Bool(*value),
        Json::Number(number) => Value::Number(number.as_f64().unwrap_or(0.0)),
        Json::String(text) => Value::String(text.as_bytes().to_vec()),
        Json::Array(items) => Value::Table(Table::array(items.iter().map(from_json).collect::<Result<_, _>>()?)),
        Json::Object(map) => {
            if map.len() == 1
                && let Some((key, inner)) = map.iter().next()
                && let Some(tag) = key.strip_prefix('$')
            {
                return Ok(match tag {
                    "buffer" => Value::Buffer(unhex(inner.as_str().ok_or("$buffer needs hex text")?)?),
                    "Vector2" => Value::Vector2(float_array(inner, tag)?),
                    "Vector3" => Value::Vector3(float_array(inner, tag)?),
                    "CFrame" => Value::CFrame(float_array(inner, tag)?),
                    "Color3" => Value::Color3(float_array(inner, tag)?),
                    "UDim" => Value::UDim(float_array(inner, tag)?),
                    "UDim2" => Value::UDim2(float_array(inner, tag)?),
                    "Rect" => Value::Rect(float_array(inner, tag)?),
                    "Ray" => Value::Ray(float_array(inner, tag)?),
                    "ColorSequence" => Value::ColorSequence(
                        inner.as_array().ok_or("$ColorSequence needs an array")?.iter().map(|item| float_array(item, tag)).collect::<Result<_, _>>()?,
                    ),
                    "NumberSequence" => Value::NumberSequence(
                        inner.as_array().ok_or("$NumberSequence needs an array")?.iter().map(|item| float_array(item, tag)).collect::<Result<_, _>>()?,
                    ),
                    "EnumItem" => {
                        let items = inner.as_array().filter(|items| items.len() == 2).ok_or("$EnumItem needs [enumName, value]")?;
                        Value::EnumItem { enum_name: text(items.first(), "the enum name")?, value: items[1].as_u64().ok_or("the enum value must be a number")? as u32 }
                    }
                    "Packet" => Value::Packet(Packet::encode(&from_json(inner)?).map_err(|error| error.0)?),
                    "Asset" => {
                        let items = inner.as_array().filter(|items| items.len() == 3).ok_or("$Asset needs [id, kind, hex]")?;
                        Value::Asset { id: text(items.first(), "the asset id")?, kind: text(items.get(1), "the asset kind")?, bytes: unhex(&text(items.get(2), "the asset bytes")?)? }
                    }
                    "table" => {
                        let array = inner.get("array").and_then(Json::as_array).map(|items| items.iter().map(from_json).collect::<Result<Vec<_>, _>>()).transpose()?;
                        let mut pairs = Vec::new();
                        for pair in inner.get("map").and_then(Json::as_array).into_iter().flatten() {
                            let pair = pair.as_array().filter(|pair| pair.len() == 2).ok_or("$table map entries are [key, value]")?;
                            pairs.push((from_json(&pair[0])?, from_json(&pair[1])?));
                        }
                        Value::Table(Table { array: array.unwrap_or_default(), map: pairs })
                    }
                    other => return Err(format!("unknown tag ${other}")),
                });
            }
            Value::Table(Table { array: Vec::new(), map: map.iter().map(|(key, value)| Ok((Value::from(key.as_str()), from_json(value)?))).collect::<Result<_, String>>()? })
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trips_data_types() {
        let value = Value::Table(
            Table::new()
                .with("Name", "Crate")
                .with("Position", Value::Vector3([1.0, 2.0, 3.0]))
                .with("Bytes", Value::Buffer(vec![0, 255]))
                .with("Kind", Value::EnumItem { enum_name: "Material".into(), value: 2 })
                .with("List", Table::array(vec![Value::Number(1.0), Value::Bool(false)])),
        );
        let text = to_json(&value).to_string();
        let back = from_json(&serde_json::from_str(&text).unwrap()).unwrap();
        let table = back.as_table().unwrap();
        assert_eq!(table.get("Position"), Some(&Value::Vector3([1.0, 2.0, 3.0])));
        assert_eq!(table.get("Bytes"), Some(&Value::Buffer(vec![0, 255])));
        assert_eq!(table.get("Kind"), Some(&Value::EnumItem { enum_name: "Material".into(), value: 2 }));
        let mixed = Value::Table(Table::array(vec![Value::Number(1.0)]).with("x", 2));
        assert_eq!(from_json(&to_json(&mixed)).unwrap(), mixed);
    }
}
