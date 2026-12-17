//! A document's description (.content) as the reMarkable writes it: page order, order keys, a new notebook's.

/// A text of the tablet's: what it writes into a new document's .content.
pub fn notebook_content(page_ids: &[String], author: &str, tags: &serde_json::Value, size: usize, now: &str) -> serde_json::Value {
    let pages: Vec<serde_json::Value> = page_ids
        .iter()
        .enumerate()
        .map(|(k, id)| {
            serde_json::json!({"id": id, "idx": {"timestamp": "1:2", "value": next_idx_n(k)}, "modifed": now,
                "template": {"timestamp": "1:2", "value": "Blank"}})
        })
        .collect();
    serde_json::json!({
        "cPages": {"lastOpened": {"timestamp": "0:0", "value": ""}, "original": {"timestamp": "0:0", "value": -1},
                   "pages": pages, "uuids": [{"first": author, "second": 1}]},
        "coverPageNumber": -1, "customZoomCenterX": 0, "customZoomCenterY": 936, "customZoomOrientation": "portrait",
        "customZoomPageHeight": 1872, "customZoomPageWidth": 1404, "customZoomScale": 1, "documentMetadata": {},
        "extraMetadata": {}, "fileType": "notebook", "fontName": "", "formatVersion": 2, "lineHeight": 100,
        "orientation": "portrait", "pageCount": page_ids.len(), "pageTags": [], "sizeInBytes": size.to_string(), "tags": tags,
        "textAlignment": "justify", "textScale": 1, "zoomMode": "bestFit",
    })
}

/// Page order keys as the tablet makes them: "ba", "bb", ... (compared as strings).
pub fn next_idx_n(k: usize) -> String {
    let mut s = "ba".to_string();
    for _ in 0..k {
        s = next_idx(&s);
    }
    s
}

/// An order key that sorts after `last`.
pub fn next_idx(last: &str) -> String {
    if last.is_empty() {
        return "ba".into();
    }
    let mut c: Vec<char> = last.chars().collect();
    let end = *c.last().unwrap();
    if end < 'z' {
        *c.last_mut().unwrap() = char::from_u32(end as u32 + 1).unwrap_or('z');
        c.into_iter().collect()
    } else {
        format!("{last}b")
    }
}

/// Page ids in order with their templates, from a .content.
pub fn page_order(content: &serde_json::Value) -> Vec<(String, String)> {
    if let Some(pages) = content.get("pages").and_then(|p| p.as_array()).filter(|p| !p.is_empty()) {
        let names = content.get("pageTemplates").and_then(|t| t.as_array()).cloned().unwrap_or_default();
        return pages.iter().enumerate().filter_map(|(i, p)| Some((p.as_str()?.to_string(), names.get(i).and_then(|n| n.as_str()).unwrap_or("").to_string()))).collect();
    }
    let mut cp: Vec<&serde_json::Value> = content.pointer("/cPages/pages").and_then(|p| p.as_array()).map(|a| a.iter().collect()).unwrap_or_default();
    cp.sort_by_key(|p| p.pointer("/idx/value").and_then(|v| v.as_str()).unwrap_or("").to_string());
    cp.into_iter()
        .filter(|p| p.get("deleted").is_none())
        .filter_map(|p| Some((p.get("id")?.as_str()?.to_string(), p.pointer("/template/value").and_then(|t| t.as_str()).unwrap_or("").to_string())))
        .collect()
}

/// (page id, PDF page index) in order: pages added on the reMarkable have no PDF page behind them.
pub fn pdf_pages(content: &serde_json::Value) -> Vec<(String, Option<usize>)> {
    let mut cp: Vec<&serde_json::Value> = content.pointer("/cPages/pages").and_then(|p| p.as_array()).map(|a| a.iter().collect()).unwrap_or_default();
    if !cp.is_empty() {
        cp.sort_by_key(|p| p.pointer("/idx/value").and_then(|v| v.as_str()).unwrap_or("").to_string());
        return cp
            .into_iter()
            .filter(|p| p.get("deleted").is_none())
            .filter_map(|p| Some((p.get("id")?.as_str()?.to_string(), p.pointer("/redir/value").and_then(|r| r.as_u64()).map(|r| r as usize))))
            .collect();
    }
    content.get("pages").and_then(|p| p.as_array()).map(|a| a.iter().enumerate().filter_map(|(i, p)| Some((p.as_str()?.to_string(), Some(i)))).collect()).unwrap_or_default()
}
