use std::collections::HashMap;
use std::sync::LazyLock;

use parking_lot::Mutex;

use super::parse::{ClassError, is_identifier};
use super::shape::intern;
use crate::enums::{EnumDescriptor, EnumItemDescriptor};

pub const ENUM_EXTENSION: &str = "enum";
pub const RESERVED_ITEMS: &[&str] = &["GetEnumItems", "FromName", "FromValue"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemDecl {
    pub name: String,
    pub value: u32,
    pub line: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnumDecl {
    pub name: String,
    pub line: u32,
    pub items: Vec<ItemDecl>,
}

fn parse_value(text: &str) -> Option<u32> {
    let text = text.trim().replace('_', "");
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

pub fn parse(source: &str) -> Result<EnumDecl, Vec<ClassError>> {
    let mut decl = EnumDecl::default();
    let mut errors = Vec::new();
    let mut named = false;
    let mut next: Option<u64> = Some(0);
    for (index, raw) in source.lines().enumerate() {
        let line = index as u32 + 1;
        let text = raw.split("--").next().unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if let Some(rest) = text.strip_prefix("enum").filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            let name = rest.trim();
            if named {
                errors.push(ClassError::new(line, format!("`enum` appears twice (first on line {})", decl.line)));
            } else if !is_identifier(name) {
                errors.push(ClassError::new(line, format!("\"{name}\" is not a valid enum name (use letters, digits and _, starting with a letter)")));
                named = true;
            } else {
                decl.name = name.to_string();
                decl.line = line;
                named = true;
            }
            continue;
        }
        if !named {
            errors.push(ClassError::new(line, "an .enum file starts with `enum <Name>`"));
            named = true;
            continue;
        }
        let (name, value) = match text.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (text, None),
        };
        if !is_identifier(name) {
            errors.push(ClassError::new(line, format!("\"{name}\" is not a valid item name; items look like `Name` or `Name = 3`")));
            continue;
        }
        if RESERVED_ITEMS.contains(&name) {
            errors.push(ClassError::new(line, format!("{name} is a method of every enum; pick another item name")));
            continue;
        }
        let value = match value {
            Some(text) => match parse_value(text) {
                Some(value) => value,
                None => {
                    errors.push(ClassError::new(line, format!("{name} = {text}: item values are whole numbers from 0 to {}", u32::MAX)));
                    continue;
                }
            },
            None => match next.filter(|value| *value <= u32::MAX as u64) {
                Some(value) => value as u32,
                None => {
                    errors.push(ClassError::new(line, format!("{name} has no value: the previous item already has the largest possible value; give it one with `{name} = <number>`")));
                    continue;
                }
            },
        };
        next = Some(value as u64 + 1);
        if let Some(existing) = decl.items.iter().find(|item| item.name == name) {
            errors.push(ClassError::new(line, format!("{name} is declared twice (first on line {})", existing.line)));
            continue;
        }
        if let Some(existing) = decl.items.iter().find(|item| item.value == value) {
            errors.push(ClassError::new(line, format!("{name} has the value {value}, which {} (line {}) already uses", existing.name, existing.line)));
            continue;
        }
        decl.items.push(ItemDecl { name: name.to_string(), value, line });
    }
    if !named {
        errors.push(ClassError::new(1, "missing `enum <Name>`"));
    } else if errors.is_empty() && decl.items.is_empty() {
        errors.push(ClassError::new(decl.line, format!("enum {} has no items; list at least one on the lines below", decl.name)));
    }
    if errors.is_empty() {
        Ok(decl)
    } else {
        errors.sort_by_key(|error| error.line);
        Err(errors)
    }
}

static DESCRIPTORS: LazyLock<Mutex<HashMap<String, &'static EnumDescriptor>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn descriptor(decl: &EnumDecl) -> &'static EnumDescriptor {
    let key = std::iter::once(decl.name.clone()).chain(decl.items.iter().map(|item| format!("{}={}", item.name, item.value))).collect::<Vec<_>>().join("|");
    let mut descriptors = DESCRIPTORS.lock();
    if let Some(existing) = descriptors.get(&key) {
        return existing;
    }
    let items: Vec<EnumItemDescriptor> = decl.items.iter().map(|item| EnumItemDescriptor { name: intern(&item.name), value: item.value }).collect();
    let descriptor: &'static EnumDescriptor = Box::leak(Box::new(EnumDescriptor { name: intern(&decl.name), items: Box::leak(items.into_boxed_slice()) }));
    descriptors.insert(key, descriptor);
    descriptor
}

pub fn template(name: &str) -> String {
    format!("enum {name}\nFirst\nSecond\nThird\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errors(source: &str) -> Vec<(u32, String)> {
        parse(source).expect_err("source should not parse").into_iter().map(|error| (error.line, error.message)).collect()
    }

    fn values(source: &str) -> Vec<(String, u32)> {
        parse(source).unwrap().items.into_iter().map(|item| (item.name, item.value)).collect()
    }

    #[test]
    fn numbers_items_from_zero_and_after_explicit_values() {
        let decl = parse("-- rarity tiers\nenum Rarity\nCommon\nRare = 5\nEpic -- after rare\n\nLegendary = 10\nMythic\n").unwrap();
        assert_eq!(decl.name, "Rarity");
        assert_eq!(decl.line, 2);
        assert_eq!(values("enum Rarity\nCommon\nRare = 5\nEpic\nLegendary = 10\nMythic"), [("Common".into(), 0), ("Rare".into(), 5), ("Epic".into(), 6), ("Legendary".into(), 10), ("Mythic".into(), 11)]);
        assert_eq!(decl.items[2].line, 5);
        assert_eq!(values("enum Flags\nA = 0x10\nB\nC = 1_000"), [("A".into(), 16), ("B".into(), 17), ("C".into(), 1000)]);
        assert_eq!(values("enum Down\nHigh = 9\nLow = 2\nMid"), [("High".into(), 9), ("Low".into(), 2), ("Mid".into(), 3)]);
    }

    #[test]
    fn reports_every_error_with_its_line() {
        assert_eq!(errors(""), [(1, String::from("missing `enum <Name>`"))]);
        assert_eq!(errors("Common\nRare"), [(1, String::from("an .enum file starts with `enum <Name>`"))]);
        assert!(errors("enum 2Fast\nA")[0].1.contains("not a valid enum name"));
        assert_eq!(errors("enum A\nX\nenum B")[0], (3, String::from("`enum` appears twice (first on line 1)")));
        assert_eq!(errors("enum Empty\n\n-- nothing"), [(1, String::from("enum Empty has no items; list at least one on the lines below"))]);
        assert_eq!(errors("enum A\nGood\nbad item"), [(3, String::from("\"bad item\" is not a valid item name; items look like `Name` or `Name = 3`"))]);
        assert_eq!(errors("enum A\nX\nY\nX"), [(4, String::from("X is declared twice (first on line 2)"))]);
        assert_eq!(errors("enum A\nX = 1\nY = 1"), [(3, String::from("Y has the value 1, which X (line 2) already uses"))]);
        assert_eq!(errors("enum A\nX\nY = 0"), [(3, String::from("Y has the value 0, which X (line 2) already uses"))]);
        assert_eq!(errors("enum A\nX = 2\nY = 0\nZ\nW"), [(5, String::from("W has the value 2, which X (line 2) already uses"))]);
        assert!(errors("enum A\nX = -1")[0].1.contains("whole numbers from 0"));
        assert!(errors("enum A\nX = 1.5")[0].1.contains("whole numbers from 0"));
        assert!(errors("enum A\nX = 4294967296")[0].1.contains("whole numbers from 0"));
        assert!(errors("enum A\nX = 4294967295\nY")[0].1.contains("largest possible"));
        assert_eq!(errors("enum A\nFromName"), [(2, String::from("FromName is a method of every enum; pick another item name"))]);
        let several = errors("enum A\n1x\nY = q\nY\nZ = 0");
        assert_eq!(several.iter().map(|(line, _)| *line).collect::<Vec<_>>(), [2, 3, 5]);
    }

    #[test]
    fn identical_declarations_share_a_descriptor() {
        let first = descriptor(&parse("enum SharedTiers\nLow\nHigh = 4").unwrap());
        let second = descriptor(&parse("enum SharedTiers\nLow\nHigh = 4").unwrap());
        let changed = descriptor(&parse("enum SharedTiers\nLow\nHigh = 5").unwrap());
        assert!(std::ptr::eq(first, second));
        assert!(!std::ptr::eq(first, changed));
        assert_eq!(first.item_by_name("High").unwrap().value(), 4);
        assert_eq!(first.item_by_name("High"), changed.item_by_name("High"), "items compare by enum and item name across versions");
    }
}
