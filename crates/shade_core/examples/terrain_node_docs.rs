use shade_core::voxel::terrain::nodes::{FieldKind, NODES, PinDefault, categories};

fn number(value: f32) -> String {
    if value.is_nan() {
        String::from("built-in noise")
    } else if value >= 1.0e6 {
        String::from("∞")
    } else if value <= -1.0e6 {
        String::from("-∞")
    } else {
        format!("{value}")
    }
}

fn default(input: &shade_core::voxel::terrain::nodes::InputSpec) -> String {
    match input.default {
        PinDefault::Number(value) => number(value),
        PinDefault::Vector(value) | PinDefault::Color(value) => format!("({}, {}, {})", value[0], value[1], value[2]),
        PinDefault::Position => String::from("the point"),
        PinDefault::Y => String::from("the point's height"),
        PinDefault::None => String::from("none"),
    }
}

fn main() {
    let mut out = String::new();
    for category in categories() {
        out.push_str(&format!("### {category}\n\n"));
        for spec in NODES.iter().filter(|spec| spec.category == category) {
            out.push_str(&format!("#### {} node\n\n{}\n\n", spec.name, spec.description));
            if !spec.inputs.is_empty() {
                out.push_str("| Input | Type | Default |\n| --- | --- | --- |\n");
                for input in spec.inputs {
                    let kind = if input.uniform { format!("{} (constant)", input.ty.name()) } else { input.ty.name().to_string() };
                    out.push_str(&format!("| {} | {} | {} |\n", input.name, kind, default(input)));
                }
                out.push('\n');
            }
            if !spec.outputs.is_empty() {
                let outputs: Vec<String> = spec.outputs.iter().map(|output| format!("{} ({})", output.name, output.ty.name())).collect();
                out.push_str(&format!("Outputs: {}.\n\n", outputs.join(", ")));
            }
            if !spec.fields.is_empty() {
                let fields: Vec<String> = spec
                    .fields
                    .iter()
                    .map(|field| match field.kind {
                        FieldKind::Choice(options) => format!("{} ({})", field.name, options.join(" / ")),
                        FieldKind::Toggle(on) => format!("{} (on/off, default {})", field.name, if on { "on" } else { "off" }),
                        FieldKind::Text(_) => format!("{} (text)", field.name),
                        FieldKind::Curve => format!("{} (keypoints)", field.name),
                        FieldKind::Image => format!("{} (image asset)", field.name),
                    })
                    .collect();
                out.push_str(&format!("Settings: {}.\n\n", fields.join(", ")));
            }
        }
    }
    print!("{out}");
}
