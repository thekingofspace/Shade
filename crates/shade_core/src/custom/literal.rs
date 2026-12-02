use crate::enums::EnumDescriptor;
use crate::datatypes::{CFrame, Color3, ColorSequence, NumberSequence, Rect, UDim, UDim2, Vector2, Vector3};
use crate::instance::Variant;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Name(String),
    Symbol(char),
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let characters: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if character.is_whitespace() {
            index += 1;
            continue;
        }
        if character == '"' || character == '\'' {
            let mut text = String::new();
            index += 1;
            loop {
                let Some(&next) = characters.get(index) else {
                    return Err(String::from("unfinished string"));
                };
                index += 1;
                if next == character {
                    break;
                }
                if next == '\\' {
                    let escaped = characters.get(index).copied().ok_or_else(|| String::from("unfinished string"))?;
                    index += 1;
                    text.push(match escaped {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        '0' => '\0',
                        other => other,
                    });
                } else {
                    text.push(next);
                }
            }
            tokens.push(Token::Text(text));
            continue;
        }
        if character.is_ascii_digit() || (character == '.' && characters.get(index + 1).is_some_and(char::is_ascii_digit)) {
            let start = index;
            if character == '0' && matches!(characters.get(index + 1), Some('x' | 'X')) {
                index += 2;
                while characters.get(index).is_some_and(|next| next.is_ascii_hexdigit() || *next == '_') {
                    index += 1;
                }
                let digits: String = characters[start + 2..index].iter().filter(|digit| **digit != '_').collect();
                let value = u64::from_str_radix(&digits, 16).map_err(|_| format!("\"{}\" is not a number", characters[start..index].iter().collect::<String>()))?;
                tokens.push(Token::Number(value as f64));
                continue;
            }
            while let Some(next) = characters.get(index) {
                let exponent_sign = matches!(next, '+' | '-') && matches!(characters.get(index - 1), Some('e' | 'E'));
                if next.is_ascii_alphanumeric() || *next == '.' || *next == '_' || exponent_sign {
                    index += 1;
                } else {
                    break;
                }
            }
            let text: String = characters[start..index].iter().filter(|digit| **digit != '_').collect();
            let value: f64 = text.parse().map_err(|_| format!("\"{text}\" is not a number"))?;
            tokens.push(Token::Number(value));
            continue;
        }
        if character.is_ascii_alphabetic() || character == '_' {
            let start = index;
            while characters.get(index).is_some_and(|next| next.is_ascii_alphanumeric() || *next == '_') {
                index += 1;
            }
            tokens.push(Token::Name(characters[start..index].iter().collect()));
            continue;
        }
        if matches!(character, '(' | ')' | ',' | '.' | '-') {
            tokens.push(Token::Symbol(character));
            index += 1;
            continue;
        }
        return Err(format!("unexpected \"{character}\""));
    }
    Ok(tokens)
}

#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Value(Variant),
    Call(String, Vec<Expr>),
    Path(String),
}

struct Parser {
    tokens: Vec<Token>,
    position: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.position).cloned();
        self.position += 1;
        token
    }

    fn eat(&mut self, symbol: char) -> bool {
        if self.peek() == Some(&Token::Symbol(symbol)) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn expression(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Token::Symbol('-')) => match self.expression()? {
                Expr::Value(Variant::Number(number)) => Ok(Expr::Value(Variant::Number(-number))),
                Expr::Path(path) => match evaluate(&Expr::Path(path), &|_| None)? {
                    Variant::Number(number) => Ok(Expr::Value(Variant::Number(-number))),
                    _ => Err(String::from("only numbers can be negated")),
                },
                _ => Err(String::from("only numbers can be negated")),
            },
            Some(Token::Number(number)) => Ok(Expr::Value(Variant::Number(number))),
            Some(Token::Text(text)) => Ok(Expr::Value(Variant::String(text))),
            Some(Token::Name(name)) => match name.as_str() {
                "true" => Ok(Expr::Value(Variant::Bool(true))),
                "false" => Ok(Expr::Value(Variant::Bool(false))),
                "nil" => Ok(Expr::Value(Variant::Nil)),
                _ => {
                    let mut path = name;
                    while self.eat('.') {
                        match self.next() {
                            Some(Token::Name(part)) => {
                                path.push('.');
                                path.push_str(&part);
                            }
                            _ => return Err(format!("expected a name after \"{path}.\"")),
                        }
                    }
                    if self.eat('(') {
                        let mut arguments = Vec::new();
                        if !self.eat(')') {
                            loop {
                                arguments.push(self.expression()?);
                                if self.eat(')') {
                                    break;
                                }
                                if !self.eat(',') {
                                    return Err(format!("expected `,` or `)` in {path}(...)"));
                                }
                            }
                        }
                        Ok(Expr::Call(path, arguments))
                    } else {
                        Ok(Expr::Path(path))
                    }
                }
            },
            Some(Token::Symbol(symbol)) => Err(format!("unexpected \"{symbol}\"")),
            None => Err(String::from("missing value")),
        }
    }
}

fn numbers(name: &str, arguments: &[Expr], allowed: &[usize], enums: Lookup) -> Result<Vec<f32>, String> {
    if !allowed.contains(&arguments.len()) {
        let counts = allowed.iter().map(usize::to_string).collect::<Vec<_>>().join(" or ");
        return Err(format!("{name} takes {counts} arguments, got {}", arguments.len()));
    }
    arguments
        .iter()
        .map(|argument| match evaluate(argument, enums)? {
            Variant::Number(number) => Ok(number as f32),
            other => Err(format!("{name} expects numbers, got {}", other.type_name())),
        })
        .collect()
}

fn colors(name: &str, arguments: &[Expr], enums: Lookup) -> Result<Vec<Color3>, String> {
    if !(1..=2).contains(&arguments.len()) {
        return Err(format!("{name} takes 1 or 2 colors"));
    }
    arguments
        .iter()
        .map(|argument| match evaluate(argument, enums)? {
            Variant::Color3(color) => Ok(color),
            other => Err(format!("{name} expects Color3 values, got {}", other.type_name())),
        })
        .collect()
}

type Lookup<'a> = &'a dyn Fn(&str) -> Option<&'static EnumDescriptor>;

fn evaluate(expr: &Expr, enums: Lookup) -> Result<Variant, String> {
    match expr {
        Expr::Value(value) => Ok(value.clone()),
        Expr::Path(path) => match path.as_str() {
            "math.huge" => Ok(Variant::Number(f64::INFINITY)),
            "math.pi" => Ok(Variant::Number(std::f64::consts::PI)),
            "Vector3.zero" => Ok(Variant::Vector3(Vector3::ZERO)),
            "Vector3.one" => Ok(Variant::Vector3(Vector3::new(1.0, 1.0, 1.0))),
            "Vector2.zero" => Ok(Variant::Vector2(Vector2::ZERO)),
            "Vector2.one" => Ok(Variant::Vector2(Vector2::new(1.0, 1.0))),
            "CFrame.identity" => Ok(Variant::CFrame(CFrame::IDENTITY)),
            other => {
                let parts: Vec<&str> = other.split('.').collect();
                match parts.as_slice() {
                    ["Enum", enum_name, item] => {
                        let descriptor = enums(enum_name).ok_or_else(|| format!("Enum.{enum_name} is not an enum"))?;
                        descriptor.item_by_name(item).map(Variant::Enum).ok_or_else(|| format!("{item} is not a member of Enum.{enum_name}"))
                    }
                    _ => Err(format!("{other} can't be used as a default value")),
                }
            }
        },
        Expr::Call(name, arguments) => match name.as_str() {
            "Vector3.new" => numbers(name, arguments, &[0, 1, 2, 3], enums).map(|values| {
                let get = |index: usize| values.get(index).copied().unwrap_or(0.0);
                Variant::Vector3(Vector3::new(get(0), get(1), get(2)))
            }),
            "Vector2.new" => numbers(name, arguments, &[0, 1, 2], enums).map(|values| {
                let get = |index: usize| values.get(index).copied().unwrap_or(0.0);
                Variant::Vector2(Vector2::new(get(0), get(1)))
            }),
            "Color3.new" => numbers(name, arguments, &[0, 3], enums).map(|values| match values.as_slice() {
                [r, g, b] => Variant::Color3(Color3::new(*r, *g, *b)),
                _ => Variant::Color3(Color3::BLACK),
            }),
            "Color3.fromRGB" => numbers(name, arguments, &[3], enums).map(|values| Variant::Color3(Color3::from_rgb(values[0], values[1], values[2]))),
            "Color3.fromHSV" => numbers(name, arguments, &[3], enums).map(|values| Variant::Color3(Color3::from_hsv(values[0], values[1], values[2]))),
            "Color3.fromHex" => match arguments.as_slice() {
                [argument] => match evaluate(argument, enums)? {
                    Variant::String(hex) => Color3::from_hex(&hex).map(Variant::Color3).ok_or_else(|| format!("\"{hex}\" is not a hex color")),
                    other => Err(format!("Color3.fromHex expects a string, got {}", other.type_name())),
                },
                _ => Err(String::from("Color3.fromHex takes one string")),
            },
            "CFrame.new" => numbers(name, arguments, &[0, 3, 12], enums).map(|values| match values.len() {
                3 => Variant::CFrame(CFrame::from_position(values[0], values[1], values[2])),
                12 => Variant::CFrame(CFrame::from_array(std::array::from_fn(|index| values[index]))),
                _ => Variant::CFrame(CFrame::IDENTITY),
            }),
            "UDim.new" => numbers(name, arguments, &[0, 2], enums).map(|values| match values.as_slice() {
                [scale, offset] => Variant::UDim(UDim::new(*scale, *offset)),
                _ => Variant::UDim(UDim::ZERO),
            }),
            "UDim2.new" => numbers(name, arguments, &[0, 4], enums).map(|values| match values.as_slice() {
                [xs, xo, ys, yo] => Variant::UDim2(UDim2::from_components(*xs, *xo, *ys, *yo)),
                _ => Variant::UDim2(UDim2::ZERO),
            }),
            "UDim2.fromScale" => numbers(name, arguments, &[2], enums).map(|values| Variant::UDim2(UDim2::from_components(values[0], 0.0, values[1], 0.0))),
            "UDim2.fromOffset" => numbers(name, arguments, &[2], enums).map(|values| Variant::UDim2(UDim2::from_components(0.0, values[0], 0.0, values[1]))),
            "Rect.new" => numbers(name, arguments, &[0, 4], enums).map(|values| match values.as_slice() {
                [min_x, min_y, max_x, max_y] => Variant::Rect(Rect::from_components(*min_x, *min_y, *max_x, *max_y)),
                _ => Variant::Rect(Rect::ZERO),
            }),
            "NumberSequence.new" => numbers(name, arguments, &[1, 2], enums).map(|values| match values.as_slice() {
                [start, end] => Variant::NumberSequence(NumberSequence::between(*start, *end)),
                _ => Variant::NumberSequence(NumberSequence::constant(values[0])),
            }),
            "ColorSequence.new" => colors(name, arguments, enums).map(|values| match values.as_slice() {
                [start, end] => Variant::ColorSequence(ColorSequence::between(*start, *end)),
                _ => Variant::ColorSequence(ColorSequence::constant(values[0])),
            }),
            other => Err(format!("{other}(...) can't be used as a default value")),
        },
    }
}

pub fn parse(source: &str) -> Result<Variant, String> {
    parse_with(source, &|name| crate::enums::registry().get(name))
}

pub fn parse_with(source: &str, enums: Lookup) -> Result<Variant, String> {
    let mut parser = Parser { tokens: tokenize(source)?, position: 0 };
    let expr = parser.expression()?;
    if let Some(extra) = parser.peek() {
        return Err(format!("unexpected {} after the value", match extra {
            Token::Number(number) => number.to_string(),
            Token::Text(text) => format!("\"{text}\""),
            Token::Name(name) => name.clone(),
            Token::Symbol(symbol) => symbol.to_string(),
        }));
    }
    evaluate(&expr, enums)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_literals_and_constructors() {
        assert_eq!(parse("10").unwrap(), Variant::Number(10.0));
        assert_eq!(parse("-2.5e1").unwrap(), Variant::Number(-25.0));
        assert_eq!(parse("0x10").unwrap(), Variant::Number(16.0));
        assert_eq!(parse("-math.huge").unwrap(), Variant::Number(f64::NEG_INFINITY));
        assert_eq!(parse("'a\\\"b'").unwrap(), Variant::String(String::from("a\"b")));
        assert_eq!(parse("true").unwrap(), Variant::Bool(true));
        assert_eq!(parse("nil").unwrap(), Variant::Nil);
        assert_eq!(parse("Vector3.new(1, -2, 3)").unwrap(), Variant::Vector3(Vector3::new(1.0, -2.0, 3.0)));
        assert_eq!(parse("Color3.fromRGB(255, 0, 0)").unwrap(), Variant::Color3(Color3::new(1.0, 0.0, 0.0)));
        assert_eq!(parse("Color3.fromHex(\"#00ff00\")").unwrap(), Variant::Color3(Color3::new(0.0, 1.0, 0.0)));
        assert_eq!(parse("CFrame.new(1, 2, 3)").unwrap(), Variant::CFrame(CFrame::from_position(1.0, 2.0, 3.0)));
        assert_eq!(parse("UDim2.fromScale(0.5, 1)").unwrap(), Variant::UDim2(UDim2::from_components(0.5, 0.0, 1.0, 0.0)));
        assert_eq!(parse("NumberSequence.new(0, 1)").unwrap(), Variant::NumberSequence(NumberSequence::between(0.0, 1.0)));
        assert_eq!(parse("ColorSequence.new(Color3.new(1, 1, 1))").unwrap(), Variant::ColorSequence(ColorSequence::constant(Color3::WHITE)));
        assert_eq!(parse("Enum.PartShape.Ball").unwrap().display(), "Enum.PartShape.Ball");
    }

    #[test]
    fn rejects_expressions_that_are_not_literals() {
        assert!(parse("1 + 2").unwrap_err().contains("unexpected"));
        assert!(parse("workspace.Part").unwrap_err().contains("can't be used as a default"));
        assert!(parse("Vector3.new(1, \"x\", 3)").unwrap_err().contains("expects numbers"));
        assert!(parse("Color3.new(1, 2)").unwrap_err().contains("takes 0 or 3 arguments"));
        assert!(parse("Enum.Nope.Thing").unwrap_err().contains("is not an enum"));
        assert!(parse("\"open").unwrap_err().contains("unfinished string"));
        assert!(parse("").unwrap_err().contains("missing value"));
    }
}
