//! Pages and PDFs as this server draws them with the rmapi library (`rmapi::lines` reads `.rm` pages,
//! `rmapi::export` draws them): the templates folder, the fonts folder, the paper set by `RM_PAGE_SIZE`, and the PDF
//! export with the options the web ui and the integrations use.

use crate::storage::blob::UserBlobs;
use crate::storage::tree::HashDoc;
use anyhow::Result;
use rmapi::export::{Archive, Options, Paper};
use rmapi::fonts::Fonts;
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

static FONTS: OnceLock<(PathBuf, Option<Fonts>)> = OnceLock::new();

/// Set once at start: `fonts` in the data folder, beside `templates`. The owner may place their own copies of the
/// reMarkable's fonts there; typed text is then set in them instead of the free fonts the rmapi library ships.
pub fn init_fonts(data_dir: &Path) {
    let dir = data_dir.join("fonts");
    let _ = FONTS.set((dir.clone(), own_fonts(&dir)));
}

/// The owner's fonts in `dir`; none when there is no such folder, the usual case, which is not worth a warning.
fn own_fonts(dir: &Path) -> Option<Fonts> {
    dir.exists().then(|| Fonts::from_dir(dir))
}

fn fonts_set() -> &'static (PathBuf, Option<Fonts>) {
    FONTS.get_or_init(|| {
        let dir = PathBuf::from(std::env::var("DATADIR").unwrap_or_else(|_| "data".into())).join("fonts");
        (dir.clone(), own_fonts(&dir))
    })
}

/// The fonts typed text is set in: the free fonts, with the owner's own in their place.
pub fn fonts() -> &'static Fonts {
    fonts_set().1.as_ref().unwrap_or_else(|| Fonts::free())
}

/// The fonts folder.
pub fn fonts_dir() -> &'static Path {
    &fonts_set().0
}

/// A face as people name it: `SansMedium` is "Sans Medium".
pub fn face_name(face: rmapi::fonts::Face) -> String {
    let debug = format!("{face:?}");
    let mut name = String::new();
    for c in debug.chars() {
        if c.is_uppercase() && !name.is_empty() {
            name.push(' ');
        }
        name.push(c);
    }
    name
}

/// Reads a `.rm` page with its typed text laid out in [`fonts`].
pub fn parse_page(data: &[u8]) -> rmapi::Result<Page> {
    rmapi::lines::parse_with(data, fonts())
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
    Ok(rmapi::export::render_with(a, templates(), fonts(), &Options { all_pages: true, paper: configured_paper(), ..Default::default() })?)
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

#[cfg(test)]
pub(crate) mod tests {
    use lopdf::{dictionary, Dictionary, Document, Object, Stream};

    #[test]
    fn a_face_is_named_as_people_name_it() {
        use rmapi::fonts::Face;
        assert_eq!(super::face_name(Face::Sans), "Sans");
        assert_eq!(super::face_name(Face::SansBoldItalic), "Sans Bold Italic");
        assert_eq!(super::face_name(Face::SerifItalic), "Serif Italic");
    }

    #[test]
    fn a_fonts_folder_without_fonts_leaves_the_free_fonts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        std::fs::write(dir.path().join("Broken-Regular.ttf"), b"not a font").unwrap();
        assert!(rmapi::fonts::Fonts::from_dir(dir.path()).found().is_empty());
        assert!(rmapi::fonts::Fonts::from_dir(dir.path().join("missing")).found().is_empty());
    }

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
    fn no_fonts_folder_is_the_free_fonts_without_reading_a_folder() {
        let d = tempfile::tempdir().unwrap();
        assert!(super::own_fonts(&d.path().join("fonts")).is_none());
        std::fs::create_dir(d.path().join("fonts")).unwrap();
        assert!(super::own_fonts(&d.path().join("fonts")).is_some_and(|f| f.found().is_empty()));
    }

    #[test]
    fn pages_are_read_and_drawn() {
        assert_eq!(rmapi::lines::parse(&rm_v5(&[(2, &[(100.0, 100.0), (200.0, 200.0)])])).unwrap().lines.len(), 1);
        let mut a = rmapi::export::Archive::default();
        a.add_file("d.content", br#"{"cPages":{"pages":[{"id":"0","redir":{"value":0}},{"id":"1","redir":{"value":1}}]}}"#.to_vec());
        a.add_file("d.pdf", tiny_pdf(2));
        a.add_file("d/0.rm", rm_v5(&[(2, &[(100.0, 100.0), (200.0, 200.0)])]));
        a.finish();
        let pdf = super::render_pdf(&a).unwrap();
        assert_eq!(lopdf::Document::load_mem(&pdf).unwrap().get_pages().len(), 2);
    }
}
