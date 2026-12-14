//! What the server knows of one Paprika account and what the app draws from it: the lists as downloaded, the changes
//! made on the reMarkable that Paprika has not confirmed yet, and the rules of every change (a tick, a move, an added
//! item). Nothing here talks to the network; the runner in `mod.rs` does.

use super::common_items;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

pub const ACTION_TO_GROCERIES: &str = "action:to-groceries";
pub const ACTION_TO_PANTRY: &str = "action:to-pantry";
/// Deletes the ticked items of one section.
pub const ACTION_REMOVE: &str = "action:remove";

/// The lists, each with the change counters of Paprika's status that say it must be downloaded again.
pub const PARTS: &[(&str, &[&str])] = &[("grocery_lists", &["grocerylists"]), ("groceries", &["groceries"]), ("aisles", &["groceryaisles"]), ("pantry", &["pantry", "pantrylocations"]), ("ingredients", &["groceryingredients"])];

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Whether a value counts as set, as Paprika's loosely typed records need it (null, false, 0 and "" do not).
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(t)) => !t.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn in_stock(item: &Value) -> bool {
    item.get("in_stock").is_none_or(|v| truthy(Some(v)))
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    pub uid: String,
    pub text: String,
    pub detail: String,
    /// a pantry item that is out of stock
    pub dim: bool,
    /// a purchased grocery item
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Action {
    pub uid: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Group {
    pub name: String,
    pub items: Vec<Entry>,
}

/// One tab of the app: the pantry, or a grocery list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Section {
    /// "pantry", or the list's uid
    pub key: String,
    /// "pantry" or "list"
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub write_in: bool,
    pub actions: Vec<Action>,
    pub groups: Vec<Group>,
}

/// A handwritten line that could not be read with confidence: the app asks whether to add it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Review {
    pub id: String,
    pub text: String,
}

/// What is kept between starts, in `state.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub review: BTreeMap<String, Vec<Review>>,
    /// when Paprika was last asked whether anything changed
    pub checked: f64,
    /// after an HTTP 429: Paprika is left alone until then
    pub pause_until: f64,
    /// the pace in seconds after a 429, slower than the set one; 0: the set one
    pub interval: u64,
    pub eased: f64,
    /// changes Paprika has not confirmed yet
    pub pending_groceries: Vec<Value>,
    pub pending_pantry: Vec<Value>,
    pub page: PageState,
}

/// What is known about the page in the library.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PageState {
    /// the document's id
    pub doc: String,
    /// what the document shows: `page::fingerprint` of the lists drawn
    pub drawn: String,
    pub layout: Vec<super::page::PageLayout>,
    /// the document's stamp when its pen marks were last read, or when it was last drawn
    pub read: String,
    /// a stamp that is newer than that, and when it was first seen: marks are read once it stays
    pub seen: String,
    pub seen_at: f64,
    /// the server's name in the document's page list
    pub author: String,
}

/// One handwritten line as MyScript read it.
pub struct Line {
    pub list: String,
    pub text: String,
    /// read with confidence: it is added as it is
    pub clear: bool,
}

pub type Mark = (String, String);

#[derive(Default)]
pub struct Core {
    data: HashMap<&'static str, Vec<Value>>,
    seen: HashMap<&'static str, Vec<Value>>,
    pending: HashMap<&'static str, Map<String, Value>>,
    /// when the oldest change that is not sent yet was made
    pub pending_since: Option<f64>,
    pub state: State,
    pub state_file: Option<PathBuf>,
    pub version: Option<String>,
    pub sections: Vec<Section>,
    /// what the log last said about the app being open
    pub watched: Option<bool>,
}

fn aisle_order(aisles: &[Value]) -> HashMap<String, (f64, String)> {
    aisles.iter().map(|a| (s(a, "uid").to_string(), (a.get("order_flag").and_then(Value::as_f64).unwrap_or(0.0), s(a, "name").to_lowercase()))).collect()
}

/// The entries by aisle, in Paprika's aisle order, the ones without an aisle last as "Other".
fn group(rows: Vec<(String, String, Entry)>, order: &HashMap<String, (f64, String)>) -> Vec<Group> {
    type Key = (Option<String>, String);
    let mut groups: Vec<(Key, Vec<Entry>)> = Vec::new();
    for (aisle_uid, aisle_name, entry) in rows {
        let key = if order.contains_key(&aisle_uid) { (Some(aisle_uid), aisle_name) } else { (None, "Other".to_string()) };
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, es)) => es.push(entry),
            None => groups.push((key, vec![entry])),
        }
    }
    let rank = |k: &Key| match &k.0 {
        Some(uid) => (false, order[uid].clone()),
        None => (true, (0.0, k.1.clone())),
    };
    groups.sort_by(|a, b| {
        let (a, b) = (rank(&a.0), rank(&b.0));
        a.0.cmp(&b.0).then(a.1 .0.total_cmp(&b.1 .0)).then_with(|| a.1 .1.cmp(&b.1 .1))
    });
    groups
        .into_iter()
        .map(|((_, name), mut items)| {
            items.sort_by_key(|e| (e.checked, e.text.to_lowercase()));
            Group { name, items }
        })
        .collect()
}

/// Finds the aisle of a new item the way the Paprika app files one: from Paprika's ingredient list first, then from
/// how the same thing was filed before (on a list or in the pantry), and last from the built-in list of common
/// groceries. Singular and plural forms are tried, then the last word ("blood orange").
struct AisleFinder {
    aisles: HashMap<String, String>,
    known: HashMap<String, String>,
    common: HashMap<String, String>,
}

fn forms(word: &str) -> Vec<String> {
    let mut out = vec![word.to_string()];
    if let Some(stem) = word.strip_suffix("ies") {
        out.push(format!("{stem}y"));
    }
    if let Some(stem) = word.strip_suffix("es") {
        out.push(stem.to_string());
    }
    if let Some(stem) = word.strip_suffix('s') {
        out.push(stem.to_string());
    }
    out.push(format!("{word}s"));
    out.push(format!("{word}es"));
    out
}

impl AisleFinder {
    fn new(core: &Core) -> AisleFinder {
        let pairs: Vec<(String, String)> = core.part("aisles").iter().map(|a| (s(a, "uid").to_string(), s(a, "name").to_string())).collect();
        let aisles: HashMap<String, String> = pairs.iter().cloned().collect();
        let mut known = HashMap::new();
        for rec in core.part("groceries").iter().chain(core.part("pantry")).filter(|r| !truthy(r.get("deleted"))) {
            if aisles.contains_key(s(rec, "aisle_uid")) {
                known.entry(s(rec, "ingredient").trim().to_lowercase()).or_insert_with(|| s(rec, "aisle_uid").to_string());
            }
        }
        for ing in core.part("ingredients") {
            if aisles.contains_key(s(ing, "aisle_uid")) && !truthy(ing.get("deleted")) {
                known.insert(s(ing, "name").trim().to_lowercase(), s(ing, "aisle_uid").to_string());
            }
        }
        AisleFinder { common: common_items::lookup(&pairs), aisles, known }
    }

    /// (aisle name, aisle uid) of an item's name; nothing when no source knows it, and Paprika files it itself.
    fn find(&self, name: &str) -> Option<(String, String)> {
        let name = name.trim().to_lowercase();
        let last = name.split_whitespace().last().unwrap_or(&name).to_string();
        for (source, table) in [("Paprika", &self.known), ("the built-in list", &self.common)] {
            for candidate in [&name, &last] {
                for form in forms(candidate) {
                    if let Some(uid) = table.get(&form) {
                        tracing::debug!("paprika: \"{name}\" filed under {} (from {source})", self.aisles[uid]);
                        return Some((self.aisles[uid].clone(), uid.clone()));
                    }
                }
            }
        }
        tracing::debug!("paprika: \"{name}\" has no known aisle; Paprika files it under its default");
        None
    }
}

fn new_uid() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// One call of `apply`: the records as they will be, and the ones to send.
struct Work {
    groceries: Map<String, Value>,
    pantry: Map<String, Value>,
    g_out: Map<String, Value>,
    p_out: Map<String, Value>,
    on_list: HashSet<(String, String)>,
    finder: AisleFinder,
}

impl Work {
    /// Puts an item on a list unless it is on it already (and not purchased). True when it was added.
    fn add(&mut self, name: &str, list_uid: &str, aisle: Option<(String, String)>, ingredient: Option<&str>, quantity: &str) -> bool {
        let name = name.trim();
        let key = (list_uid.to_string(), name.to_lowercase());
        if list_uid.is_empty() || name.is_empty() || self.on_list.contains(&key) {
            return false;
        }
        let aisle = aisle.filter(|(_, uid)| !uid.is_empty()).or_else(|| self.finder.find(ingredient.unwrap_or(name)));
        let uid = new_uid();
        let rec = json!({
            "uid": uid, "recipe_uid": null, "name": name, "order_flag": 0, "purchased": false,
            "aisle": aisle.as_ref().map(|a| a.0.as_str()).unwrap_or(""), "aisle_uid": aisle.as_ref().map(|a| a.1.as_str()),
            "ingredient": ingredient.filter(|i| !i.is_empty()).unwrap_or(name).to_lowercase(), "recipe": null, "instruction": "",
            "quantity": quantity, "separate": false, "list_uid": list_uid,
        });
        self.g_out.insert(uid, rec);
        self.on_list.insert(key);
        true
    }
}

impl Core {
    /// What was kept by the last run: the lines to check and the changes not sent yet.
    pub fn load(state_file: PathBuf) -> Core {
        let state: State = std::fs::read(&state_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut core = Core { state_file: Some(state_file), ..Default::default() };
        for (part, records) in [("groceries", &state.pending_groceries), ("pantry", &state.pending_pantry)] {
            let map = core.pending.entry(part).or_default();
            for r in records {
                map.insert(s(r, "uid").to_string(), r.clone());
            }
            if !map.is_empty() {
                core.pending_since = Some(now());
            }
        }
        core.state = state;
        core
    }

    pub fn save(&mut self) {
        self.state.pending_groceries = self.pending.get("groceries").map(|m| m.values().cloned().collect()).unwrap_or_default();
        self.state.pending_pantry = self.pending.get("pantry").map(|m| m.values().cloned().collect()).unwrap_or_default();
        let Some(file) = &self.state_file else { return };
        match serde_json::to_vec_pretty(&self.state) {
            Ok(data) => {
                if let Err(e) = crate::storage::write_atomic(file, &data) {
                    tracing::warn!("paprika: the state could not be saved: {e}");
                }
            }
            Err(e) => tracing::warn!("paprika: the state could not be saved: {e}"),
        }
    }

    fn part(&self, part: &str) -> &[Value] {
        self.data.get(part).map(Vec::as_slice).unwrap_or(&[])
    }

    /// True once the lists have been read from Paprika.
    pub fn ready(&self) -> bool {
        ["grocery_lists", "groceries", "aisles", "pantry"].iter().all(|p| self.data.contains_key(p))
    }

    pub fn pending_count(&self) -> usize {
        self.pending.values().map(Map::len).sum()
    }

    /// The lists to download: the ones never read, and the ones whose change counter moved.
    pub fn stale(&self, status: &Value) -> Vec<&'static str> {
        PARTS.iter().filter(|(part, keys)| !self.data.contains_key(part) || self.seen.get(part) != Some(&keys.iter().map(|k| status[*k].clone()).collect())).map(|(part, _)| *part).collect()
    }

    /// Takes a downloaded list. Changes Paprika has not confirmed yet are laid over it.
    pub fn store(&mut self, part: &'static str, records: Vec<Value>, status: &Value) {
        let keys = PARTS.iter().find(|(p, _)| *p == part).map(|(_, k)| *k).unwrap_or(&[]);
        self.data.insert(part, records);
        self.seen.insert(part, keys.iter().map(|k| status[*k].clone()).collect());
        if let Some(pending) = self.pending.get(part).filter(|p| !p.is_empty()) {
            let records: Vec<Value> = pending.values().cloned().collect();
            self.overlay(part, &records);
        }
    }

    /// Puts changed records into the local copy: replaced by uid, new ones added, deleted ones dropped.
    fn overlay(&mut self, part: &'static str, records: &[Value]) {
        let list = self.data.entry(part).or_default();
        for r in records {
            let at = list.iter().position(|x| s(x, "uid") == s(r, "uid"));
            match (at, truthy(r.get("deleted"))) {
                (Some(i), true) => {
                    list.remove(i);
                }
                (Some(i), false) => list[i] = r.clone(),
                (None, false) => list.push(r.clone()),
                (None, true) => {}
            }
        }
    }

    /// A change made here: it shows at once and waits to be sent.
    fn queue(&mut self, part: &'static str, records: impl IntoIterator<Item = Value>) {
        let records: Vec<Value> = records.into_iter().collect();
        if records.is_empty() {
            return;
        }
        self.overlay(part, &records);
        let pending = self.pending.entry(part).or_default();
        for r in records {
            pending.insert(s(&r, "uid").to_string(), r);
        }
        self.pending_since.get_or_insert_with(now);
    }

    /// The records waiting to be sent: groceries, then the pantry.
    pub fn take_pending(&self) -> (Vec<Value>, Vec<Value>) {
        let of = |part: &str| self.pending.get(part).map(|m| m.values().cloned().collect()).unwrap_or_default();
        (of("groceries"), of("pantry"))
    }

    /// Paprika took these records. One that changed again while it was on its way stays queued.
    pub fn sent(&mut self, part: &'static str, records: &[Value]) {
        if let Some(pending) = self.pending.get_mut(part) {
            for r in records {
                if pending.get(s(r, "uid")) == Some(r) {
                    pending.shift_remove(s(r, "uid"));
                }
            }
        }
        self.pending_since = if self.pending_count() == 0 { None } else { Some(now()) };
        self.save();
    }

    /// Draws the sections again. True when what the app shows changed.
    pub fn rebuild(&mut self) -> bool {
        if !self.ready() {
            return false;
        }
        let sections = self.build();
        let version = {
            use sha1::{Digest, Sha1};
            hex::encode(Sha1::digest(serde_json::to_vec(&sections).unwrap_or_default()))
        };
        if self.version.as_deref() == Some(&version) {
            return false;
        }
        self.sections = sections;
        self.version = Some(version);
        true
    }

    fn build(&self) -> Vec<Section> {
        let mut lists: Vec<&Value> = self.part("grocery_lists").iter().filter(|g| !truthy(g.get("deleted"))).collect();
        lists.sort_by(|a, b| {
            let key = |g: &Value| (!truthy(g.get("is_default")), g.get("order_flag").and_then(Value::as_f64).unwrap_or(0.0), s(g, "name").to_lowercase());
            let (a, b) = (key(a), key(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then_with(|| a.2.cmp(&b.2))
        });
        let order = aisle_order(self.part("aisles"));
        let default = lists.first().map(|g| s(g, "name")).filter(|n| !n.is_empty()).unwrap_or("your grocery list");

        let (mut rows, mut out) = (Vec::new(), 0);
        for it in self.part("pantry").iter().filter(|it| !truthy(it.get("deleted"))) {
            let name = s(it, "ingredient").trim();
            if name.is_empty() {
                continue;
            }
            let gone = !in_stock(it);
            out += gone as usize;
            rows.push((s(it, "aisle_uid").to_string(), s(it, "aisle").to_string(), Entry { uid: s(it, "uid").into(), text: name.into(), detail: s(it, "quantity").trim().into(), dim: gone, checked: false }));
        }
        let actions = if out > 0 { vec![Action { uid: ACTION_TO_GROCERIES.into(), text: format!("Move {out} out-of-stock item{} to {default}", plural(out)) }] } else { Vec::new() };
        let mut sections = vec![Section { key: "pantry".into(), kind: "pantry".into(), title: "Pantry".into(), subtitle: "Tick when you run out; tick again to undo. Grey: out of stock.".into(), write_in: false, actions, groups: group(rows, &order) }];

        for gl in lists {
            let (mut rows, mut bought) = (Vec::new(), 0);
            for it in self.part("groceries").iter().filter(|it| !truthy(it.get("deleted")) && s(it, "list_uid") == s(gl, "uid")) {
                let name = Some(s(it, "name")).filter(|n| !n.is_empty()).unwrap_or(s(it, "ingredient")).trim();
                if name.is_empty() {
                    continue;
                }
                let got = truthy(it.get("purchased"));
                bought += got as usize;
                rows.push((s(it, "aisle_uid").to_string(), s(it, "aisle").to_string(), Entry { uid: s(it, "uid").into(), text: name.into(), detail: s(it, "recipe").trim().into(), dim: false, checked: got }));
            }
            let n = rows.len() - bought;
            let mut groups = group(rows, &order);
            if let Some(review) = self.state.review.get(s(gl, "uid")).filter(|r| !r.is_empty()) {
                groups.push(Group { name: "Check these".into(), items: review.iter().map(|r| Entry { uid: format!("review:{}", r.id), text: format!("{}?", r.text), detail: "handwritten".into(), dim: false, checked: false }).collect() });
            }
            let actions = if bought > 0 { vec![Action { uid: ACTION_TO_PANTRY.into(), text: format!("Move {bought} purchased item{} to the pantry", plural(bought)) }] } else { Vec::new() };
            sections.push(Section {
                key: s(gl, "uid").into(),
                kind: "list".into(),
                title: Some(s(gl, "name")).filter(|n| !n.is_empty()).unwrap_or("Groceries").into(),
                subtitle: format!("{n} item{} to buy. Tick when it's in the cart; tick again to undo.", plural(n)),
                write_in: true,
                actions,
                groups,
            });
        }
        sections
    }

    /// The answer of `GET /paprika/api/state`.
    pub fn snapshot(&self) -> Value {
        json!({"version": self.version, "sections": self.sections, "sending": self.pending_since.is_some(), "paprika_paused_until": self.state.pause_until})
    }

    /// Whether an item is ticked as the app shows it; nothing when it is not there.
    pub fn ticked(&self, section: &str, uid: &str) -> Option<bool> {
        let sec = self.sections.iter().find(|x| x.key == section)?;
        let item = sec.groups.iter().flat_map(|g| &g.items).find(|i| i.uid == uid)?;
        Some(if sec.kind == "pantry" { item.dim } else { item.checked })
    }

    pub fn has_section(&self, key: &str) -> bool {
        key == "pantry" || self.sections.iter().any(|x| x.key == key)
    }

    pub fn has_list(&self, key: &str) -> bool {
        self.sections.iter().any(|x| x.key == key && x.kind == "list")
    }

    /// Runs one change through the rules, the way the Paprika app does it:
    ///   - a ticked grocery item turns purchased, or back again
    ///   - a ticked pantry item turns out of stock, or back in stock
    ///   - "Move ... to <list>": out-of-stock pantry items go onto the default list and leave the pantry
    ///   - "Move ... to the pantry": a list's purchased items go into the pantry, in stock, and leave the list
    ///   - "remove": out-of-stock pantry items, or one list's purchased items, are deleted from Paprika
    ///   - a line to check is added when it is ticked and dropped when it is struck
    ///   - handwritten lines are added when they were read with confidence and kept to check otherwise
    ///   - adds: (list uid or none for the default list, name)
    ///
    /// The changes show at once and are queued for Paprika. Returns a short summary for the log.
    pub fn apply(&mut self, ticks: &BTreeSet<Mark>, strikes: &BTreeSet<Mark>, lines: &[Line], adds: &[(Option<String>, String)]) -> String {
        let records = |part: &str| -> Map<String, Value> { self.part(part).iter().filter(|r| !truthy(r.get("deleted"))).map(|r| (s(r, "uid").to_string(), r.clone())).collect() };
        let groceries = records("groceries");
        let lists = self.part("grocery_lists");
        let default = lists.iter().find(|g| truthy(g.get("is_default"))).or(lists.first()).map(|g| s(g, "uid").to_string()).unwrap_or_default();
        let on_list = groceries.values().filter(|g| !truthy(g.get("purchased"))).map(|g| (s(g, "list_uid").to_string(), s(g, "name").trim().to_lowercase())).collect();
        let mut w = Work { pantry: records("pantry"), groceries, g_out: Map::new(), p_out: Map::new(), on_list, finder: AisleFinder::new(self) };
        const LABELS: [&str; 10] = ["bought", "unbought", "out of stock", "back in stock", "added", "moved to groceries", "moved to the pantry", "removed", "to check", "dropped"];
        let mut done: HashMap<&str, usize> = HashMap::new();
        let mut count = |label: &'static str, n: usize| *done.entry(label).or_default() += n;

        let marked: BTreeSet<&Mark> = ticks.union(strikes).collect();
        for (section, uid) in marked.iter().copied().filter(|m| !m.1.starts_with("action:")) {
            if let Some(id) = uid.strip_prefix("review:") {
                let Some(list) = self.state.review.get_mut(section) else { continue };
                let Some(at) = list.iter().position(|r| r.id == id) else { continue };
                let entry = list.remove(at);
                if ticks.contains(&(section.clone(), uid.clone())) {
                    count("added", w.add(&entry.text, section, None, None, "") as usize);
                } else {
                    count("dropped", 1);
                }
            } else if section == "pantry" {
                if let Some(item) = w.pantry.get_mut(uid) {
                    let stocked = !in_stock(item);
                    item["in_stock"] = stocked.into();
                    w.p_out.insert(uid.clone(), item.clone());
                    count(if stocked { "back in stock" } else { "out of stock" }, 1);
                }
            } else if let Some(item) = w.groceries.get_mut(uid) {
                let purchased = !truthy(item.get("purchased"));
                item["purchased"] = purchased.into();
                w.g_out.insert(uid.clone(), item.clone());
                count(if purchased { "bought" } else { "unbought" }, 1);
            }
        }

        for (section, uid) in marked.iter().copied().filter(|m| m.1.starts_with("action:")) {
            match (uid.as_str(), section.as_str()) {
                (ACTION_TO_GROCERIES, _) => {
                    for item in w.pantry.clone().values().filter(|i| !in_stock(i)) {
                        let aisle = Some((s(item, "aisle").to_string(), s(item, "aisle_uid").to_string()));
                        w.add(s(item, "ingredient"), &default, aisle, Some(s(item, "ingredient")), s(item, "quantity"));
                        let mut gone = item.clone();
                        gone["deleted"] = true.into();
                        w.p_out.insert(s(item, "uid").to_string(), gone);
                        count("moved to groceries", 1);
                    }
                }
                (ACTION_TO_PANTRY, list) => {
                    let mut by_name: HashMap<String, String> = w.pantry.values().map(|it| (s(it, "ingredient").trim().to_lowercase(), s(it, "uid").to_string())).collect();
                    for item in w.groceries.clone().values().filter(|i| s(i, "list_uid") == list && truthy(i.get("purchased"))) {
                        let ing = Some(s(item, "ingredient")).filter(|i| !i.is_empty()).unwrap_or(s(item, "name")).trim().to_string();
                        if let Some(uid) = by_name.get(&ing.to_lowercase()) {
                            // already in the pantry: back in stock
                            let mut have = w.p_out.get(uid).or(w.pantry.get(uid)).cloned().unwrap_or_default();
                            have["in_stock"] = true.into();
                            have["purchase_date"] = stamp().into();
                            if let Some(o) = have.as_object_mut() {
                                o.remove("deleted");
                            }
                            w.p_out.insert(uid.clone(), have);
                        } else {
                            let aisle = Some((s(item, "aisle").to_string(), s(item, "aisle_uid").to_string())).filter(|a| !a.1.is_empty()).or_else(|| w.finder.find(&ing));
                            let uid = new_uid();
                            let new = json!({
                                "uid": uid, "ingredient": ing, "quantity": s(item, "quantity"), "aisle": aisle.as_ref().map(|a| a.0.as_str()).unwrap_or(""),
                                "aisle_uid": aisle.as_ref().map(|a| a.1.as_str()), "location_uid": null, "notes": "", "purchase_date": stamp(),
                                "expiration_date": null, "has_expiration": false, "in_stock": true,
                            });
                            by_name.insert(ing.to_lowercase(), uid.clone());
                            w.p_out.insert(uid, new);
                        }
                        let mut gone = item.clone();
                        gone["deleted"] = true.into();
                        w.g_out.insert(s(item, "uid").to_string(), gone);
                        count("moved to the pantry", 1);
                    }
                }
                (ACTION_REMOVE, "pantry") => {
                    for item in w.pantry.clone().values().filter(|i| !in_stock(i)) {
                        let mut gone = item.clone();
                        gone["deleted"] = true.into();
                        w.p_out.insert(s(item, "uid").to_string(), gone);
                        count("removed", 1);
                    }
                }
                (ACTION_REMOVE, list) => {
                    for item in w.groceries.clone().values().filter(|i| s(i, "list_uid") == list && truthy(i.get("purchased"))) {
                        let mut gone = item.clone();
                        gone["deleted"] = true.into();
                        w.g_out.insert(s(item, "uid").to_string(), gone);
                        count("removed", 1);
                    }
                }
                _ => {}
            }
        }

        for line in lines {
            if line.clear {
                count("added", w.add(&line.text, &line.list, None, None, "") as usize);
            } else {
                let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
                let text = if line.text.is_empty() { "unreadable".to_string() } else { line.text.clone() };
                self.state.review.entry(line.list.clone()).or_default().push(Review { id, text });
                count("to check", 1);
            }
        }
        for (list, name) in adds {
            count("added", w.add(name, list.as_deref().unwrap_or(&default), None, None, "") as usize);
        }

        let Work { g_out, p_out, .. } = w;
        self.queue("groceries", g_out.into_iter().map(|(_, v)| v));
        self.queue("pantry", p_out.into_iter().map(|(_, v)| v));
        self.state.review.retain(|_, r| !r.is_empty());
        self.save();
        LABELS.iter().filter_map(|l| done.get(l).filter(|n| **n > 0).map(|n| format!("{n} {l}"))).collect::<Vec<_>>().join(", ")
    }

    /// Renames one item, changes its quantity, or deletes it (the app's long press). Queued like a tick. Returns a
    /// short summary, or nothing when the item is not there.
    pub fn change_item(&mut self, section: &str, uid: &str, name: Option<&str>, quantity: Option<&str>, delete: bool) -> Option<&'static str> {
        let in_pantry = section == "pantry";
        let part = if in_pantry { "pantry" } else { "groceries" };
        let mut item = self.part(part).iter().find(|r| s(r, "uid") == uid && !truthy(r.get("deleted"))).cloned()?;
        if !in_pantry && s(&item, "list_uid") != section {
            return None;
        }
        let summary = if delete {
            item["deleted"] = true.into();
            "1 removed"
        } else {
            match name.filter(|n| !n.is_empty()) {
                Some(name) if in_pantry => item["ingredient"] = name.into(),
                Some(name) => {
                    // Paprika keeps the line as written ("name") and what it is ("ingredient"). When the two were the
                    // same they stay the same; otherwise only the line changes.
                    if s(&item, "ingredient").trim().to_lowercase() == s(&item, "name").trim().to_lowercase() {
                        item["ingredient"] = name.to_lowercase().into();
                    }
                    item["name"] = name.into();
                }
                None => {}
            }
            if let Some(q) = quantity {
                item["quantity"] = q.into();
            }
            "1 changed"
        };
        self.queue(part, [item]);
        self.save();
        Some(summary)
    }

    /// The numbers the settings page shows.
    pub fn counts(&self) -> Value {
        let lists: Vec<Value> = self.sections.iter().filter(|x| x.kind == "list").map(|x| json!({"name": x.title, "toBuy": x.groups.iter().flat_map(|g| &g.items).filter(|i| !i.checked && !i.uid.starts_with("review:")).count()})).collect();
        let pantry = self.sections.iter().find(|x| x.kind == "pantry").map(|x| x.groups.iter().map(|g| g.items.len()).sum::<usize>()).unwrap_or(0);
        json!({"pantry": pantry, "lists": lists})
    }
}

/// A handwritten line as MyScript read it, tidied: the text, and whether it can be added without asking.
pub fn tidy_line(label: &str) -> (String, bool) {
    let text = label.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_matches([' ', '.', ',', ';', ':', '-']).to_string();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let mut chars = text.chars();
    let plain = chars.next().is_some_and(|c| c.is_alphanumeric() || c == '_') && chars.all(|c| c.is_alphanumeric() || " _.,'&/%()+-".contains(c));
    let clear = letters >= 2 && plain;
    (text, clear)
}
