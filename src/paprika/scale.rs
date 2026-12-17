//! Scaling a recipe's ingredients and converting their units, for the app's Scale & Convert sheet. The tablet does no
//! arithmetic: it asks for a recipe with `scale` and `units` and gets the lines to show.
//!
//! An ingredient line arrives split into its quantity ("1 1/4", "½", "2-3") and the rest ("cup flour"). The quantity
//! is multiplied, and with `units` the unit at the start of the rest is converted: US volumes and weights to
//! millilitres, litres, grams and kilograms, or back. A line whose quantity cannot be read stays as it is.

/// The factor a typed scale means: "2", "0.5", "1/2", "1 1/2", "50%". None for anything else or outside 1/20 to 100.
pub fn factor(text: &str) -> Option<f64> {
    let t = text.trim();
    let f = if let Some(p) = t.strip_suffix('%') { p.trim().parse::<f64>().ok()? / 100.0 } else { amount(t)?.0 };
    (f.is_finite() && (0.05..=100.0).contains(&f)).then_some(f)
}

const FRACTIONS: [(char, f64); 15] = [
    ('½', 0.5), ('¼', 0.25), ('¾', 0.75), ('⅓', 1.0 / 3.0), ('⅔', 2.0 / 3.0), ('⅛', 0.125), ('⅜', 0.375), ('⅝', 0.625), ('⅞', 0.875),
    ('⅕', 0.2), ('⅖', 0.4), ('⅗', 0.6), ('⅘', 0.8), ('⅙', 1.0 / 6.0), ('⅚', 5.0 / 6.0),
];

/// One number: "2", "1.5", "1,5", "3/4", "1 1/4", "1¼", "½".
fn number(text: &str) -> Option<f64> {
    let t = text.trim().replace('⁄', "/");
    if t.is_empty() {
        return None;
    }
    let mut total = 0.0;
    let mut any = false;
    for part in t.split_whitespace() {
        let (whole, glyph) = match part.char_indices().last() {
            Some((i, c)) => match FRACTIONS.iter().find(|(g, _)| *g == c) {
                Some((_, v)) => (&part[..i], Some(*v)),
                None => (part, None),
            },
            None => continue,
        };
        if !whole.is_empty() {
            total += if let Some((a, b)) = whole.split_once('/') {
                let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
                if b == 0.0 {
                    return None;
                }
                a / b
            } else {
                whole.replace(',', ".").parse::<f64>().ok()?
            };
        }
        total += glyph.unwrap_or(0.0);
        any = true;
    }
    any.then_some(total)
}

/// A quantity: one number or a range ("2-3", "2 to 3"): (low, high).
pub fn amount(text: &str) -> Option<(f64, Option<f64>)> {
    let t = text.trim();
    for sep in ["-", "–", " to ", " or "] {
        if let Some((a, b)) = t.split_once(sep) {
            if let (Some(a), Some(b)) = (number(a), number(b)) {
                return Some((a, Some(b)));
            }
        }
    }
    number(t).map(|n| (n, None))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Volume,
    Weight,
}

/// The units known: the words that name them, their kind, how many millilitres or grams one is, and whether it is
/// metric.
const UNITS: &[(&[&str], Kind, f64, bool)] = &[
    (&["tsp", "tsp.", "teaspoon", "teaspoons", "t"], Kind::Volume, 4.929, false),
    (&["tbsp", "tbsp.", "tbs", "tbs.", "tablespoon", "tablespoons", "T"], Kind::Volume, 14.787, false),
    (&["cup", "cups", "c", "c."], Kind::Volume, 236.588, false),
    (&["pint", "pints", "pt"], Kind::Volume, 473.176, false),
    (&["quart", "quarts", "qt"], Kind::Volume, 946.353, false),
    (&["gallon", "gallons", "gal"], Kind::Volume, 3785.41, false),
    (&["oz", "oz.", "ounce", "ounces"], Kind::Weight, 28.3495, false),
    (&["lb", "lb.", "lbs", "lbs.", "pound", "pounds"], Kind::Weight, 453.592, false),
    (&["ml", "mL", "milliliter", "milliliters", "millilitre", "millilitres"], Kind::Volume, 1.0, true),
    (&["l", "L", "liter", "liters", "litre", "litres"], Kind::Volume, 1000.0, true),
    (&["g", "gram", "grams", "gr"], Kind::Weight, 1.0, true),
    (&["kg", "kilogram", "kilograms"], Kind::Weight, 1000.0, true),
];

/// The unit at the start of the rest of a line, and the rest after it. "fl oz" is a volume.
fn unit_of(rest: &str) -> Option<(Kind, f64, bool, &str)> {
    let lower = rest.trim_start();
    if let Some(after) = lower.strip_prefix("fl oz").or_else(|| lower.strip_prefix("fl. oz")).or_else(|| lower.strip_prefix("fluid ounces")).or_else(|| lower.strip_prefix("fluid ounce")) {
        return Some((Kind::Volume, 29.5735, false, after.trim_start_matches('.').trim_start()));
    }
    let end = lower.find(char::is_whitespace).unwrap_or(lower.len());
    let word = &lower[..end];
    // "t" and "T" alone only in their usual spelling; every other word without regard to case
    UNITS
        .iter()
        .find(|(names, ..)| names.iter().any(|n| if n.len() == 1 && n.chars().all(char::is_alphabetic) { *n == word } else { n.eq_ignore_ascii_case(word) }))
        .map(|(_, kind, size, metric)| (*kind, *size, *metric, lower[end..].trim_start()))
}

/// The ingredient a line names, for the grocery list: the rest of the line without its unit, preparation note
/// (after a comma or in brackets) and words such as "fresh" or "chopped". "cups all-purpose flour, sifted" names
/// "all-purpose flour".
pub fn ingredient(rest: &str) -> String {
    let after = unit_of(rest).map(|u| u.3).unwrap_or(rest);
    let main = after.split([',', '(', ';']).next().unwrap_or(after).trim();
    let main = main.strip_prefix("of ").unwrap_or(main);
    const NOTES: &[&str] = &["fresh", "large", "small", "medium", "chopped", "diced", "minced", "sliced", "finely", "roughly", "thinly", "softened", "melted", "beaten", "packed", "ground", "grated", "peeled", "whole"];
    let words: Vec<&str> = main.split_whitespace().filter(|w| !NOTES.contains(&w.to_lowercase().as_str())).collect();
    let name = words.join(" ");
    if name.is_empty() { main.to_string() } else { name }
}

/// A number as a cook writes it: US units in quarters, thirds and eighths ("1 ½"), metric in round figures.
fn show(n: f64, metric: bool) -> String {
    if metric {
        let r = if n >= 100.0 { (n / 5.0).round() * 5.0 } else if n >= 10.0 { n.round() } else { (n * 10.0).round() / 10.0 };
        let s = format!("{r}");
        return s;
    }
    let whole = n.floor();
    let rest = n - whole;
    let parts: [(f64, &str); 9] = [(0.0, ""), (0.125, "⅛"), (0.25, "¼"), (1.0 / 3.0, "⅓"), (0.5, "½"), (2.0 / 3.0, "⅔"), (0.75, "¾"), (0.875, "⅞"), (1.0, "")];
    let (v, glyph) = parts.iter().min_by(|a, b| (a.0 - rest).abs().total_cmp(&(b.0 - rest).abs())).copied().unwrap_or((0.0, ""));
    let whole = if v == 1.0 { whole + 1.0 } else { whole };
    match (whole as u64, glyph) {
        (0, "") => "0".into(),
        (0, g) => g.into(),
        (w, "") => w.to_string(),
        (w, g) => format!("{w} {g}"),
    }
}

/// The unit to show an amount in: the largest in the target system that keeps the number at or above 1 (a quarter
/// for cups), so 3 tsp become 1 tbsp and 1200 ml become 1.2 l.
fn best(kind: Kind, base: f64, metric: bool) -> (&'static str, f64) {
    let choices: &[(&str, f64, f64)] = match (kind, metric) {
        (Kind::Volume, true) => &[("l", 1000.0, 1.0), ("ml", 1.0, 0.0)],
        (Kind::Weight, true) => &[("kg", 1000.0, 1.0), ("g", 1.0, 0.0)],
        (Kind::Volume, false) => &[("cups", 236.588, 0.25), ("tbsp", 14.787, 1.0), ("tsp", 4.929, 0.0)],
        (Kind::Weight, false) => &[("lb", 453.592, 1.0), ("oz", 28.3495, 0.0)],
    };
    for (name, size, at_least) in choices {
        if base / size >= *at_least {
            let name = if *name == "cups" && base / size < 1.5 { "cup" } else { name };
            return (name, *size);
        }
    }
    let (name, size, _) = choices[choices.len() - 1];
    (name, size)
}

/// One ingredient line, its quantity and the rest, scaled by `factor` and shown in `units` ("us", "metric", or
/// anything else for the recipe's own). Returns the new quantity and rest.
pub fn apply(qty: &str, rest: &str, factor: f64, units: &str) -> (String, String) {
    let Some((low, high)) = amount(qty) else { return (qty.to_string(), rest.to_string()) };
    let target = match units {
        "metric" => Some(true),
        "us" => Some(false),
        _ => None,
    };
    if let Some((kind, size, metric, after)) = unit_of(rest) {
        let to = target.unwrap_or(metric);
        if to != metric || factor != 1.0 {
            // the low end decides the unit, so a range keeps one
            // the same system keeps the recipe's unit; the other one gets the unit that suits the amount
            let (name, out) = if to == metric {
                (rest[..rest.len() - after.len()].trim().to_string(), size)
            } else {
                let (n, s) = best(kind, low * factor * size, to);
                (n.to_string(), s)
            };
            let conv = |n: f64| show(n * factor * size / out, to);
            let q = match high {
                Some(h) => format!("{}-{}", conv(low), conv(h)),
                None => conv(low),
            };
            return (q, format!("{name} {after}").trim().to_string());
        }
        return (qty.to_string(), rest.to_string());
    }
    if factor == 1.0 {
        return (qty.to_string(), rest.to_string());
    }
    // no unit ("2 eggs"): only the number changes, in the US style unless the recipe wrote decimals
    let metric = qty.contains('.') || qty.contains(',');
    let q = match high {
        Some(h) => format!("{}-{}", show(low * factor, metric), show(h * factor, metric)),
        None => show(low * factor, metric),
    };
    (q, rest.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(q: &str, r: &str, f: f64, u: &str) -> String {
        let (q, r) = apply(q, r, f, u);
        format!("{q} {r}")
    }

    #[test]
    fn typed_scales_are_read() {
        assert_eq!(factor("2"), Some(2.0));
        assert_eq!(factor("1/2"), Some(0.5));
        assert_eq!(factor("0.5"), Some(0.5));
        assert_eq!(factor("50%"), Some(0.5));
        assert_eq!(factor("1 1/2"), Some(1.5));
        assert_eq!(factor("0"), None);
        assert_eq!(factor("abc"), None);
        assert_eq!(factor("1000"), None);
    }

    #[test]
    fn lines_scale_and_convert() {
        assert_eq!(a("1 1/4", "cup flour", 2.0, ""), "2 ½ cup flour");
        assert_eq!(a("2", "eggs, beaten", 1.5, ""), "3 eggs, beaten");
        assert_eq!(a("1", "egg", 0.5, ""), "½ egg");
        assert_eq!(a("2-3", "cloves garlic", 2.0, ""), "4-6 cloves garlic");
        assert_eq!(a("½", "tsp salt", 3.0, ""), "1 ½ tsp salt");
        assert_eq!(a("1", "cup milk", 1.0, "metric"), "235 ml milk");
        assert_eq!(a("2", "lb potatoes", 1.0, "metric"), "905 g potatoes");
        assert_eq!(a("5", "cups water", 1.0, "metric"), "1.2 l water");
        assert_eq!(a("500", "g flour", 1.0, "us"), "1 ⅛ lb flour");
        assert_eq!(a("250", "ml milk", 1.0, "us"), "1 cup milk");
        assert_eq!(a("15", "ml oil", 1.0, "us"), "1 tbsp oil");
        assert_eq!(a("1", "tsp salt", 1.0, "us"), "1 tsp salt", "already US: unchanged");
        assert_eq!(a("3", "fl oz cream", 1.0, "metric"), "89 ml cream");
        assert_eq!(a("", "salt to taste", 2.0, "metric"), " salt to taste");
        assert_eq!(a("1.5", "kg beef", 2.0, ""), "3 kg beef");
    }
}
