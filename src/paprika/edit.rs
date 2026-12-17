//! Small edits to a recipe from the reMarkable: notes, rating, favourite, pin, categories, times, and one line of
//! an ingredient or a step. The server reads the recipe from Paprika again just before it changes it, so an edit made
//! on a phone meanwhile is kept, changes the one field, gives the recipe a new hash and saves the whole recipe back,
//! as Paprika's own apps do.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// One edit, as the app sends it: `{"field": ..., "value": ..., "i": ...}`.
#[derive(Debug, PartialEq)]
pub enum Change {
    Notes(String),
    Rating(i64),
    Favorite(bool),
    Pinned(bool),
    Categories(Vec<String>),
    Time(&'static str, String),
    /// the line's index as the app shows it (headings counted), and its new text; empty removes the line
    Ingredient(usize, String),
    Step(usize, String),
}

fn cut(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

/// Reads an edit. Err with what is wrong for a 400 answer.
pub fn parse(body: &Value) -> Result<Change, String> {
    let value = &body["value"];
    let text = |max: usize| value.as_str().map(|t| cut(t, max)).ok_or_else(|| "\"value\" must be text".to_string());
    let flag = || value.as_bool().ok_or_else(|| "\"value\" must be true or false".to_string());
    let index = || body["i"].as_u64().map(|i| i as usize).ok_or_else(|| "\"i\" is missing".to_string());
    // one line stays one line
    let line = |max: usize| text(max).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "));
    Ok(match body["field"].as_str().unwrap_or("") {
        "notes" => Change::Notes(value.as_str().map(|t| t.chars().take(20_000).collect::<String>().trim().to_string()).ok_or("\"value\" must be text")?),
        "rating" => Change::Rating(value.as_i64().filter(|r| (0..=5).contains(r)).ok_or("\"value\" must be a rating from 0 to 5")?),
        "favorite" => Change::Favorite(flag()?),
        "pinned" => Change::Pinned(flag()?),
        "categories" => Change::Categories(
            value.as_array().ok_or("\"value\" must be a list of categories")?.iter().filter_map(|c| c.as_str()).map(str::to_string).collect(),
        ),
        "prep" => Change::Time("prep_time", text(60)?),
        "cook" => Change::Time("cook_time", text(60)?),
        "total" => Change::Time("total_time", text(60)?),
        "ingredient" => Change::Ingredient(index()?, line(500)?),
        "step" => Change::Step(index()?, line(4000)?),
        _ => return Err("\"field\" is not one that can be edited here".into()),
    })
}

/// Replaces (or with empty text removes) the `i`th non-empty line.
fn set_line(text: &str, i: usize, new: &str) -> Option<String> {
    let mut seen = 0;
    let mut out = Vec::new();
    let mut found = false;
    for l in text.split('\n') {
        if l.trim().is_empty() {
            out.push(l.to_string());
            continue;
        }
        if seen == i {
            found = true;
            if !new.is_empty() {
                out.push(new.to_string());
            }
        } else {
            out.push(l.to_string());
        }
        seen += 1;
    }
    found.then(|| out.join("\n"))
}

/// Replaces (or removes) the `i`th step: a paragraph, or a line when the directions have no empty line (the way the
/// steps are shown).
fn set_step(text: &str, i: usize, new: &str) -> Option<String> {
    let text = text.replace("\r\n", "\n");
    let paras: Vec<&str> = text.split("\n\n").collect();
    if paras.iter().filter(|p| !p.trim().is_empty()).count() == 1 && text.trim().contains('\n') {
        return set_line(&text, i, new);
    }
    let mut seen = 0;
    let mut out = Vec::new();
    let mut found = false;
    for p in paras {
        if p.trim().is_empty() {
            continue;
        }
        if seen == i {
            found = true;
            if !new.is_empty() {
                out.push(new.to_string());
            }
        } else {
            out.push(p.trim_matches('\n').to_string());
        }
        seen += 1;
    }
    found.then(|| out.join("\n\n"))
}

/// Applies an edit to a whole recipe as Paprika sent it. `known` are the category uids there are. Err with what is
/// wrong: the app says it.
pub fn apply(recipe: &mut Value, change: &Change, known: &[String]) -> Result<(), String> {
    let str_of = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
    let formatted = |t: &str| t.contains('<');
    match change {
        Change::Notes(t) => recipe["notes"] = json!(t),
        Change::Rating(r) => recipe["rating"] = json!(r),
        Change::Favorite(b) => recipe["on_favorites"] = json!(b),
        Change::Pinned(b) => recipe["is_pinned"] = json!(b),
        Change::Categories(c) => {
            if let Some(bad) = c.iter().find(|c| !known.contains(c)) {
                return Err(format!("there is no category {bad}"));
            }
            recipe["categories"] = json!(c);
        }
        Change::Time(k, t) => recipe[*k] = json!(t),
        Change::Ingredient(i, t) => {
            let now = str_of(recipe, "ingredients");
            if formatted(&now) {
                return Err("This recipe's ingredients are formatted; edit them in Paprika".into());
            }
            recipe["ingredients"] = json!(set_line(&now, *i, t).ok_or("there is no such ingredient line")?);
        }
        Change::Step(i, t) => {
            let now = str_of(recipe, "directions");
            if formatted(&now) {
                return Err("This recipe's directions are formatted; edit them in Paprika".into());
            }
            recipe["directions"] = json!(set_step(&now, *i, t).ok_or("there is no such step")?);
        }
    }
    Ok(())
}

/// A new hash for a changed recipe, from its content, so that Paprika's apps fetch it again.
pub fn rehash(recipe: &mut Value) {
    let mut body = recipe.clone();
    if let Some(o) = body.as_object_mut() {
        for k in ["hash", "photo_url"] {
            o.remove(k);
        }
    }
    recipe["hash"] = json!(hex::encode(Sha256::digest(serde_json::to_vec(&body).unwrap_or_default())).to_uppercase());
}

/// A short word for the log: which field changed, never its text.
pub fn what(change: &Change) -> &'static str {
    match change {
        Change::Notes(_) => "notes",
        Change::Rating(_) => "rating",
        Change::Favorite(_) => "favourite",
        Change::Pinned(_) => "pin",
        Change::Categories(_) => "categories",
        Change::Time(..) => "a time",
        Change::Ingredient(..) => "an ingredient line",
        Change::Step(..) => "a step",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_are_read() {
        assert_eq!(parse(&json!({"field": "rating", "value": 4})), Ok(Change::Rating(4)));
        assert!(parse(&json!({"field": "rating", "value": 6})).is_err());
        assert_eq!(parse(&json!({"field": "pinned", "value": true})), Ok(Change::Pinned(true)));
        assert_eq!(parse(&json!({"field": "ingredient", "i": 1, "value": " 3  eggs\n"})), Ok(Change::Ingredient(1, "3 eggs".into())));
        assert!(parse(&json!({"field": "ingredient", "value": "x"})).is_err(), "no index");
        assert!(parse(&json!({"field": "name", "value": "x"})).is_err(), "the name is not edited here");
        assert_eq!(parse(&json!({"field": "cook", "value": "40 min"})), Ok(Change::Time("cook_time", "40 min".into())));
    }

    #[test]
    fn one_line_changes_and_the_rest_stays() {
        assert_eq!(set_line("For the crust:\n1 cup flour\n\n2 eggs", 2, "3 eggs").as_deref(), Some("For the crust:\n1 cup flour\n\n3 eggs"));
        assert_eq!(set_line("a\nb\nc", 1, "").as_deref(), Some("a\nc"), "empty removes");
        assert_eq!(set_line("a\nb", 5, "x"), None);
        assert_eq!(set_step("Mix.\n\nBake 30 minutes.\n\nCool.", 1, "Bake 25 minutes.").as_deref(), Some("Mix.\n\nBake 25 minutes.\n\nCool."));
        assert_eq!(set_step("Mix.\nBake.\nCool.", 2, "Serve.").as_deref(), Some("Mix.\nBake.\nServe."), "steps by line");
        assert_eq!(set_step("Knead.", 0, "Knead well.").as_deref(), Some("Knead well."));
    }

    #[test]
    fn an_edit_changes_one_field_and_the_hash() {
        let mut r = json!({"uid": "R", "hash": "H", "name": "Pie", "ingredients": "1 cup flour\n2 eggs", "directions": "<p>Mix.</p>", "categories": []});
        apply(&mut r, &Change::Ingredient(1, "3 eggs".into()), &[]).unwrap();
        rehash(&mut r);
        assert_eq!(r["ingredients"], "1 cup flour\n3 eggs");
        assert_ne!(r["hash"], "H");
        assert_eq!(r["name"], "Pie");
        assert!(apply(&mut r, &Change::Step(0, "Stir.".into()), &[]).is_err(), "formatted directions are left to Paprika");
        assert!(apply(&mut r, &Change::Categories(vec!["C9".into()]), &["C1".into()]).is_err());
        apply(&mut r, &Change::Categories(vec!["C1".into()]), &["C1".into()]).unwrap();
        assert_eq!(r["categories"], json!(["C1"]));
    }
}
