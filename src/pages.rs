//! Pages and PDFs as this server draws them with the rmapi library (`rmapi::lines` reads `.rm` pages,
//! `rmapi::export` draws them): the templates folder, the paper set by `RM_PAGE_SIZE`, and the PDF export with the
//! options the web ui and the integrations use.

use crate::storage::blob::UserBlobs;
use crate::storage::tree::HashDoc;
use anyhow::Result;
use rmapi::export::{Archive, Options, Paper};
use rmapi::lines::Page;
use rmapi::templates::Templates;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static TEMPLATES: OnceLock<Templates> = OnceLock::new();

/// Set once at start: `RM_TEMPLATES_DIR`, else `templates` in the data folder.
pub fn init_templates(data_dir: &Path) {
    let dir = std::env::var("RM_TEMPLATES_DIR").ok().filter(|d| !d.trim().is_empty()).map(PathBuf::from).unwrap_or_else(|| data_dir.join("templates"));
    let _ = TEMPLATES.set(Templates::from_dir(dir));
}

/// The page templates the server draws notebook pages on.
pub fn templates() -> &'static Templates {
    TEMPLATES.get_or_init(|| Templates::from_dir(PathBuf::from(std::env::var("DATADIR").unwrap_or_else(|_| "data".into())).join("templates")))
}

/// The templates folder.
pub fn templates_dir() -> PathBuf {
    templates().dir().map(Path::to_path_buf).unwrap_or_default()
}

/// `RM_PAGE_SIZE=954x1696`: the paper assumed for pages and documents that do not state theirs.
pub fn configured_paper() -> Option<Paper> {
    std::env::var("RM_PAGE_SIZE").ok().and_then(|v| Paper::parse(&v))
}

/// The paper of a page: what it states, else what the document says, else `RM_PAGE_SIZE`, else the first tablets'.
pub fn paper_of(page: Option<&Page>, document: Option<Paper>) -> Paper {
    rmapi::export::paper_of(page, document.or_else(configured_paper))
}

/// One notebook page on a sheet with its template: (width, height, PDF content stream).
pub fn sheet_ops(template: &str, paper: Paper, page: Option<&Page>, landscape: bool) -> (f64, f64, String) {
    rmapi::export::sheet_ops(templates(), template, paper, page, landscape)
}

/// The document as a PDF with everything drawn on it, every page kept.
pub fn render_pdf(a: &Archive) -> Result<Vec<u8>> {
    Ok(rmapi::export::render(a, templates(), &Options { all_pages: true, paper: configured_paper(), ..Default::default() })?)
}

/// The files of a synced document that the export reads.
pub fn archive_of(doc: &HashDoc, blobs: &UserBlobs) -> Result<Archive> {
    let mut a = Archive::default();
    // the .content first: it says which pages there are
    let mut files: Vec<_> = doc.files.iter().collect();
    files.sort_by_key(|f| (!f.entry_name.ends_with(".content"), f.entry_name.clone()));
    for f in files {
        let n = &f.entry_name;
        if [".content", ".pdf", ".epub", ".rm", ".pagedata"].iter().any(|e| n.ends_with(e)) {
            a.add_file(n, blobs.read(&f.hash)?);
        }
    }
    a.finish();
    Ok(a)
}

/// A `.rm` page, or None (with the reason logged by `what`) when it is of a version that is not read or broken.
pub fn read_page(raw: &[u8], what: &str) -> Option<Page> {
    match rmapi::lines::parse(raw) {
        Ok(p) => Some(p),
        Err(e) => {
            match rmapi::lines::version(raw) {
                Some(v) if !matches!(v, 3 | 5 | 6) => tracing::warn!("{what}: a page in a format that is not read (version {v})"),
                _ => tracing::warn!("{what}: a page could not be read: {e}"),
            }
            None
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use lopdf::{dictionary, Dictionary, Document, Object, Stream};

    /// A version 5 `.rm` page with these strokes (brush, points).
    pub fn rm_v5(lines: &[(i32, &[(f32, f32)])]) -> Vec<u8> {
        let mut d = format!("{:<43}", "reMarkable .lines file, version=5").into_bytes();
        d.extend(1i32.to_le_bytes());
        d.extend((lines.len() as i32).to_le_bytes());
        for (brush, pts) in lines {
            d.extend(brush.to_le_bytes());
            d.extend(0i32.to_le_bytes());
            d.extend(0i32.to_le_bytes());
            d.extend(2.0f32.to_le_bytes());
            d.extend(0.0f32.to_le_bytes());
            d.extend((pts.len() as i32).to_le_bytes());
            for (x, y) in *pts {
                for v in [*x, *y, 0.0, 0.0, 2.0, 0.5] {
                    d.extend(v.to_le_bytes());
                }
            }
        }
        d
    }

    /// A PDF of `pages` letter pages, each with one line.
    pub fn tiny_pdf(pages: usize) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let kids: Vec<Object> = (0..pages)
            .map(|_| {
                let c = doc.add_object(Stream::new(Dictionary::new(), b"0 0 m 10 10 l S".to_vec()));
                Object::Reference(doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => c }))
            })
            .collect();
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => pages as i64,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()] }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn pages_are_read_and_drawn() {
        let page = super::read_page(&rm_v5(&[(2, &[(100.0, 100.0), (200.0, 200.0)])]), "test").unwrap();
        assert_eq!(page.lines.len(), 1);
        assert!(super::read_page(b"reMarkable .lines file, version=9          ", "test").is_none());
        let mut a = rmapi::export::Archive::default();
        a.add_file("d.content", br#"{"cPages":{"pages":[{"id":"0","redir":{"value":0}},{"id":"1","redir":{"value":1}}]}}"#.to_vec());
        a.add_file("d.pdf", tiny_pdf(2));
        a.add_file("d/0.rm", rm_v5(&[(2, &[(100.0, 100.0), (200.0, 200.0)])]));
        a.finish();
        let pdf = super::render_pdf(&a).unwrap();
        assert_eq!(lopdf::Document::load_mem(&pdf).unwrap().get_pages().len(), 2);
    }
}
