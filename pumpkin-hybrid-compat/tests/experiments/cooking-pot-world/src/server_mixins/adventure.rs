//! Adventure's components as Paper's plugins build them, on Pumpkin's `TextComponent`: text,
//! colours, decorations, click events and children, and MiniMessage's common tags.

use super::{Object, add, argument, constant};
use pumpkin_hybrid_compat::aot::general_runtime::{read_array, read_string, string};
use pumpkin_util::text::{
    TextComponent,
    click::ClickEvent,
    color::{NamedColor, RGBColor},
};

/// `NamedTextColor`'s constants, in its order, with Pumpkin's colours.
const NAMED: [(&str, NamedColor); 16] = [
    ("BLACK", NamedColor::Black),
    ("DARK_BLUE", NamedColor::DarkBlue),
    ("DARK_GREEN", NamedColor::DarkGreen),
    ("DARK_AQUA", NamedColor::DarkAqua),
    ("DARK_RED", NamedColor::DarkRed),
    ("DARK_PURPLE", NamedColor::DarkPurple),
    ("GOLD", NamedColor::Gold),
    ("GRAY", NamedColor::Gray),
    ("DARK_GRAY", NamedColor::DarkGray),
    ("BLUE", NamedColor::Blue),
    ("GREEN", NamedColor::Green),
    ("AQUA", NamedColor::Aqua),
    ("RED", NamedColor::Red),
    ("LIGHT_PURPLE", NamedColor::LightPurple),
    ("YELLOW", NamedColor::Yellow),
    ("WHITE", NamedColor::White),
];

/// `TextDecoration`'s constants, in its order.
const DECORATIONS: [&str; 5] = ["OBFUSCATED", "BOLD", "STRIKETHROUGH", "UNDERLINED", "ITALIC"];

/// A colour of a component: one of the named ones (by index in `NAMED`) or RGB.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Colour {
    Named(usize),
    Rgb(u8, u8, u8),
}

fn coloured(text: TextComponent, colour: Colour) -> TextComponent {
    match colour {
        Colour::Named(at) => text.color_named(NAMED[at].1),
        Colour::Rgb(red, green, blue) => text.color_rgb(RGBColor::new(red, green, blue)),
    }
}

fn decorated(text: TextComponent, decoration: usize) -> TextComponent {
    match decoration {
        0 => text.obfuscated(),
        1 => text.bold(),
        2 => text.strikethrough(),
        3 => text.underlined(),
        _ => text.italic(),
    }
}

fn component(word: i64) -> Option<TextComponent> {
    match argument(word)? {
        Object::Adventure(text) => Some(text),
        _ => None,
    }
}

fn colour(word: i64) -> Option<Colour> {
    match argument(word)? {
        Object::AdventureColour(colour) => Some(colour),
        _ => None,
    }
}

fn decoration(word: i64) -> Option<usize> {
    match argument(word)? {
        Object::AdventureDecoration(at) => Some(at),
        _ => None,
    }
}

/// The component a plugin passes, for the server to send.
pub(super) fn text_of(word: i64) -> Option<TextComponent> {
    component(word)
}

fn wrap(text: TextComponent) -> i64 {
    add(Object::Adventure(text))
}

/// Adventure's slots, by the simple name of the declaring class; `None` for another class.
pub(super) fn serve(full: &str, class: &str, name: &str, descriptor: &str, this: Option<&Object>, arguments: &[i64]) -> Option<Option<i64>> {
    if !full.starts_with("net/kyori/adventure/") {
        return None;
    }
    let arg = |at: usize| arguments.get(at).copied().unwrap_or_default();
    let answer = match (class, name) {
        ("NamedTextColor", field) if field.starts_with("static.") => {
            let at = NAMED.iter().position(|(known, _)| *known == &field[7..])?;
            Some(constant(Object::AdventureColour(Colour::Named(at)), |known| {
                matches!(known, Object::AdventureColour(Colour::Named(other)) if *other == at)
            }))
        }
        ("TextDecoration", field) if field.starts_with("static.") => {
            let at = DECORATIONS.iter().position(|known| *known == &field[7..])?;
            Some(constant(Object::AdventureDecoration(at), |known| {
                matches!(known, Object::AdventureDecoration(other) if *other == at)
            }))
        }
        ("TextColor", "color") if descriptor.starts_with("(I)") => {
            let rgb = arg(0) as u32;
            Some(add(Object::AdventureColour(Colour::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))))
        }
        ("Component", "text") => {
            // `text(content)`, with a colour and decorations after it; the content is a string or
            // a primitive, written as `String.valueOf` writes it.
            let content = match descriptor.as_bytes().get(1) {
                Some(b'J' | b'I') => arg(0).to_string(),
                Some(b'Z') => (arg(0) != 0).to_string(),
                Some(b'C') => char::from_u32(arg(0) as u32).map(String::from).unwrap_or_default(),
                Some(b'D') => pumpkin_hybrid_compat::aot::java_double(f64::from_bits(arg(0) as u64)),
                Some(b'F') => pumpkin_hybrid_compat::aot::java_double(f64::from(f32::from_bits(arg(0) as u32))),
                _ => read_string(arg(0)).unwrap_or_else(|| "null".to_owned()),
            };
            let mut text = TextComponent::text(content);
            if descriptor.contains("TextColor;") {
                if let Some(colour) = colour(arg(1)) {
                    text = coloured(text, colour);
                }
                if descriptor.contains("[Lnet/kyori/adventure/text/format/TextDecoration;") {
                    for word in read_array(arg(2)).unwrap_or_default() {
                        text = decorated(text, decoration(word)?);
                    }
                }
            }
            Some(wrap(text))
        }
        ("Component", "empty") => Some(wrap(TextComponent::text(""))),
        ("Component", "newline") => Some(wrap(TextComponent::text("\n"))),
        ("Component", "space") => Some(wrap(TextComponent::text(" "))),
        ("ClickEvent", "suggestCommand") => Some(add(Object::AdventureClick(ClickEvent::SuggestCommand {
            command: read_string(arg(0))?.into(),
        }))),
        ("ClickEvent", "runCommand") => Some(add(Object::AdventureClick(ClickEvent::RunCommand {
            command: read_string(arg(0))?.into(),
        }))),
        ("ClickEvent", "openUrl") if descriptor.starts_with("(Ljava/lang/String;)") => {
            Some(add(Object::AdventureClick(ClickEvent::OpenUrl { url: read_string(arg(0))?.into() })))
        }
        ("MiniMessage", "miniMessage") | ("PlainTextComponentSerializer", "plainText") | ("LegacyComponentSerializer", "legacySection" | "legacyAmpersand") => {
            Some(add(Object::AdventureSerializer(name.to_owned())))
        }
        (_, "deserialize") => match this? {
            Object::AdventureSerializer(kind) => {
                let input = read_string(arg(0))?;
                Some(wrap(match kind.as_str() {
                    "miniMessage" => mini_message(&input),
                    "legacyAmpersand" => TextComponent::from_legacy_string_with_code(&input, '&'),
                    "legacySection" => TextComponent::from_legacy_string(&input),
                    _ => TextComponent::text(input),
                }))
            }
            _ => None,
        },
        (_, "serialize") => match this? {
            Object::AdventureSerializer(kind) => {
                let text = component(arg(0))?;
                Some(string(&match kind.as_str() {
                    "legacySection" => text.to_legacy_string(pumpkin_util::translation::Locale::EnUs),
                    _ => text.get_text(),
                }))
            }
            _ => None,
        },
        // A component's own calls: each gives a new one, as Adventure's are immutable.
        (_, _) if matches!(this, Some(Object::Adventure(_))) => {
            let Some(Object::Adventure(text)) = this else { return Some(None) };
            match name {
                "append" => Some(wrap(text.clone().add_child(component(arg(0))?))),
                "color" if descriptor.starts_with("(Lnet/kyori/adventure/text/format/TextColor;)") => {
                    Some(wrap(colour(arg(0)).map_or_else(|| text.clone(), |colour| coloured(text.clone(), colour))))
                }
                "decorate" => Some(wrap(decorated(text.clone(), decoration(arg(0))?))),
                "decoration" if descriptor.starts_with("(Lnet/kyori/adventure/text/format/TextDecoration;Z)") => {
                    Some(wrap(if arg(1) != 0 { decorated(text.clone(), decoration(arg(0))?) } else { text.clone() }))
                }
                "clickEvent" => match argument(arg(0)) {
                    Some(Object::AdventureClick(event)) => Some(wrap(text.clone().click_event(event))),
                    _ => Some(wrap(text.clone())),
                },
                "hoverEvent" | "asComponent" | "compact" => Some(wrap(text.clone())),
                "instanceof" => Some(i64::from(matches!(class, "Component" | "TextComponent" | "ComponentLike" | "BuildableComponent"))),
                _ => None,
            }
        }
        (_, "instanceof") => Some(i64::from(matches!(
            (class, this),
            ("TextColor" | "NamedTextColor", Some(Object::AdventureColour(_)))
                | ("TextDecoration", Some(Object::AdventureDecoration(_)))
                | ("ClickEvent", Some(Object::AdventureClick(_)))
        ))),
        _ => None,
    };
    Some(answer)
}

/// MiniMessage's colour and decoration tags (`<red>`, `<#rrggbb>`, `<bold>`, their closing
/// tags and `<reset>`), each run of text with the styles open where it starts.
// shortcut: other tags (click, hover, gradients, placeholders) stay as text; parse them when a
// plugin's messages use them.
pub(super) fn mini_message(input: &str) -> TextComponent {
    let mut root = TextComponent::text("");
    let mut colours: Vec<Colour> = Vec::new();
    let mut decorations: Vec<usize> = Vec::new();
    let mut run = String::new();
    let flush = |run: &mut String, root: &mut TextComponent, colours: &[Colour], decorations: &[usize]| {
        if run.is_empty() {
            return;
        }
        let mut text = TextComponent::text(std::mem::take(run));
        if let Some(&colour) = colours.last() {
            text = coloured(text, colour);
        }
        for &at in decorations {
            text = decorated(text, at);
        }
        *root = std::mem::replace(root, TextComponent::text("")).add_child(text);
    };
    let mut rest = input;
    while let Some(start) = rest.find('<') {
        run.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            run.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let tag = &rest[start + 1..start + end];
        let (closing, name) = tag.strip_prefix('/').map_or((false, tag), |name| (true, name));
        let lower = name.to_lowercase();
        let named = NAMED.iter().position(|(known, _)| known.to_lowercase() == lower);
        let rgb = lower
            .strip_prefix('#')
            .filter(|hex| hex.len() == 6)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok());
        let decoration = match lower.as_str() {
            "obfuscated" | "obf" => Some(0),
            "bold" | "b" => Some(1),
            "strikethrough" | "st" => Some(2),
            "underlined" | "u" => Some(3),
            "italic" | "i" | "em" => Some(4),
            _ => None,
        };
        if named.is_some() || rgb.is_some() || decoration.is_some() || lower == "reset" {
            flush(&mut run, &mut root, &colours, &decorations);
            match (named, rgb, decoration) {
                _ if lower == "reset" => {
                    colours.clear();
                    decorations.clear();
                }
                (_, _, Some(at)) if closing => {
                    if let Some(position) = decorations.iter().rposition(|known| *known == at) {
                        decorations.remove(position);
                    }
                }
                (_, _, Some(at)) => decorations.push(at),
                _ if closing => {
                    colours.pop();
                }
                (Some(at), _, _) => colours.push(Colour::Named(at)),
                (_, Some(rgb), _) => colours.push(Colour::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)),
                _ => {}
            }
        } else {
            run.push_str(&rest[start..=start + end]);
        }
        rest = &rest[start + end + 1..];
    }
    run.push_str(rest);
    flush(&mut run, &mut root, &colours, &decorations);
    root
}
