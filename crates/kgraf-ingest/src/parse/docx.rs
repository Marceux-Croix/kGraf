//! DOCX extraction: `word/document.xml` read straight out of the zip container.
//!
//! A DOCX is a zip of XML parts. Only `word/document.xml` is read; it is
//! decompressed into memory under [`MAX_DOCUMENT_XML_BYTES`] and never
//! extracted to disk. A heading is decided, in order:
//!
//! 1. The paragraph's `w:outlineLvl`, when present. This is Word's own
//!    "this paragraph is at outline depth N" signal and survives a renamed or
//!    localized style, which a style-id match cannot.
//! 2. Otherwise, a style id (`w:pStyle`) matching the standard convention
//!    `Heading<N>` or `Title`, case-insensitively (Word templates and
//!    non-English UIs both produce style ids that differ only in case, e.g.
//!    `heading 1`).
//!
//! Anything else is body text folded into the current section. Only
//! paragraphs that are direct children of `w:body` count; paragraphs inside
//! tables are skipped.

use std::io::{Cursor, Read};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::error::DocxError;
use crate::model::Section;

/// A DOCX with more paragraphs than this that still yields zero sections
/// gets a `DocumentNotice::DocxNoHeadingsDetected` rather than looking
/// exactly like a short document that never had headings to begin with.
/// Chosen as "long enough that a real document of this length almost always
/// has at least one heading" without being so low that a genuinely
/// unstructured but substantial memo trips it constantly; it is a judgment
/// call the interpretation pass is free to override once it has real
/// corpora to measure against.
pub const NO_HEADINGS_NOTICE_THRESHOLD: usize = 20;

/// Largest `word/document.xml` the reader decompresses. A zip entry can
/// claim any size, so the limit is enforced on the bytes actually read, not
/// on the declared size alone.
pub const MAX_DOCUMENT_XML_BYTES: u64 = 64 * 1024 * 1024;

/// The `w:outlineLvl` value that means "body text, no outline level"
/// (ECMA-376 Part 1, 17.3.1.20). Values 0 to 8 are heading levels.
const BODY_TEXT_OUTLINE_LEVEL: u32 = 9;

pub struct DocxExtraction {
    pub text: String,
    pub sections: Vec<Section>,
    pub paragraph_count: usize,
}

pub fn extract(bytes: &[u8]) -> Result<DocxExtraction, DocxError> {
    extract_with_limit(bytes, MAX_DOCUMENT_XML_BYTES)
}

fn extract_with_limit(bytes: &[u8], limit: u64) -> Result<DocxExtraction, DocxError> {
    let xml = read_document_xml(bytes, limit)?;
    let paragraphs = parse_paragraphs(&xml)?;

    let mut full_text = String::new();
    let mut sections: Vec<Section> = Vec::new();
    let paragraph_count = paragraphs.len();

    for paragraph in paragraphs {
        let text = paragraph.text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        full_text.push_str(&text);
        full_text.push('\n');

        if let Some(level) = paragraph.heading_level() {
            sections.push(Section {
                level,
                heading: text,
                text: String::new(),
            });
        } else if let Some(section) = sections.last_mut() {
            if !section.text.is_empty() {
                section.text.push('\n');
            }
            section.text.push_str(&text);
        }
    }

    Ok(DocxExtraction {
        text: full_text.trim().to_string(),
        sections,
        paragraph_count,
    })
}

/// Decompresses `word/document.xml` into memory, refusing one over `limit`.
fn read_document_xml(bytes: &[u8], limit: u64) -> Result<Vec<u8>, DocxError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let entry = archive.by_name("word/document.xml").map_err(|e| match e {
        zip::result::ZipError::FileNotFound => DocxError::MissingDocumentXml,
        other => DocxError::Zip(other),
    })?;
    if entry.size() > limit {
        return Err(DocxError::DocumentTooLarge { limit });
    }
    // `take(limit + 1)` bounds the read even when the declared size lies.
    let mut xml = Vec::new();
    entry.take(limit + 1).read_to_end(&mut xml)?;
    if xml.len() as u64 > limit {
        return Err(DocxError::DocumentTooLarge { limit });
    }
    Ok(xml)
}

/// One `w:p` that is a direct child of `w:body`.
#[derive(Default)]
struct ParsedParagraph {
    text: String,
    outline_level: Option<u32>,
    style_id: Option<String>,
}

impl ParsedParagraph {
    /// See the module doc comment for the two-step rule this implements.
    fn heading_level(&self) -> Option<u8> {
        if let Some(outline) = self.outline_level {
            // `w:outlineLvl` is 0-based (0 == the first heading level); this
            // crate's `Section::level` is 1-based to match Markdown's `#`
            // convention, so it is shifted up by one. Levels run 0 to 8;
            // the value 9 marks the paragraph as body text, which also
            // overrides a heading style.
            if outline >= BODY_TEXT_OUTLINE_LEVEL {
                return None;
            }
            return u8::try_from(outline).ok().map(|v| v.saturating_add(1));
        }

        let style_id = self.style_id.as_deref()?;
        if style_id.eq_ignore_ascii_case("Title") {
            return Some(1);
        }
        let lower = style_id.to_ascii_lowercase();
        let digits = lower.strip_prefix("heading")?.trim();
        digits.parse::<u8>().ok()
    }
}

/// The `w:val` attribute (any namespace prefix) of a property element.
fn val_attribute(e: &BytesStart<'_>) -> Result<Option<String>, DocxError> {
    for attr in e.attributes() {
        let attr = attr.map_err(quick_xml::Error::from)?;
        if attr.key.local_name().as_ref() == b"val" {
            return Ok(Some(
                attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)?
                    .into_owned(),
            ));
        }
    }
    Ok(None)
}

/// Streams `document.xml` and collects the body-level paragraphs.
///
/// `depth` is the element nesting depth; `body_depth` and `para_depth` are
/// the depths of the open `w:body` and `w:p`. quick-xml does not expand
/// custom entities or DTDs, so entity-expansion attacks do not apply.
fn parse_paragraphs(xml: &[u8]) -> Result<Vec<ParsedParagraph>, DocxError> {
    let mut reader = Reader::from_reader(xml);
    let mut out: Vec<ParsedParagraph> = Vec::new();
    let mut current: Option<ParsedParagraph> = None;
    let mut depth = 0usize;
    let mut body_depth: Option<usize> = None;
    let mut para_depth = 0usize;
    let mut in_text = false;

    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                depth += 1;
                match e.local_name().as_ref() {
                    b"body" if body_depth.is_none() => body_depth = Some(depth),
                    b"p" if current.is_none() && body_depth == Some(depth - 1) => {
                        current = Some(ParsedParagraph::default());
                        para_depth = depth;
                    }
                    b"t" if current.is_some() => in_text = true,
                    b"pStyle" | b"outlineLvl" => {
                        apply_property(&mut current, para_depth, depth, &e)?;
                    }
                    _ => {}
                }
            }
            Event::Empty(e) => match e.local_name().as_ref() {
                b"p" if current.is_none() && body_depth == Some(depth) => {
                    out.push(ParsedParagraph::default());
                }
                b"pStyle" | b"outlineLvl" => {
                    apply_property(&mut current, para_depth, depth + 1, &e)?;
                }
                _ => {}
            },
            Event::End(e) => {
                match e.local_name().as_ref() {
                    b"t" => in_text = false,
                    b"p" if current.is_some() && depth == para_depth => {
                        out.extend(current.take());
                    }
                    b"body" if body_depth == Some(depth) => body_depth = None,
                    _ => {}
                }
                depth = depth.saturating_sub(1);
            }
            Event::Text(t) if in_text => {
                if let Some(p) = current.as_mut() {
                    p.text
                        .push_str(&t.decode().map_err(quick_xml::Error::from)?);
                }
            }
            Event::CData(t) if in_text => {
                if let Some(p) = current.as_mut() {
                    p.text
                        .push_str(&t.decode().map_err(quick_xml::Error::from)?);
                }
            }
            Event::GeneralRef(r) if in_text => {
                if let Some(p) = current.as_mut() {
                    if let Some(c) = r.resolve_char_ref()? {
                        p.text.push(c);
                    } else {
                        let name = r.decode().map_err(quick_xml::Error::from)?;
                        if let Some(s) = quick_xml::escape::resolve_predefined_entity(&name) {
                            p.text.push_str(s);
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// Records a `w:pStyle` or `w:outlineLvl` that sits at `w:p/w:pPr/<prop>`.
/// `prop_depth` is the depth of the property element itself.
fn apply_property(
    current: &mut Option<ParsedParagraph>,
    para_depth: usize,
    prop_depth: usize,
    e: &BytesStart<'_>,
) -> Result<(), DocxError> {
    let Some(paragraph) = current.as_mut() else {
        return Ok(());
    };
    // `w:p` > `w:pPr` > property: two levels below the paragraph.
    if prop_depth != para_depth + 2 {
        return Ok(());
    }
    let Some(val) = val_attribute(e)? else {
        return Ok(());
    };
    if e.local_name().as_ref() == b"pStyle" {
        paragraph.style_id = Some(val);
    } else if let Ok(level) = val.trim().parse::<u32>() {
        paragraph.outline_level = Some(level);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

    /// A paragraph with a style id and one run.
    fn styled(style: &str, text: &str) -> String {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    }

    fn plain(text: &str) -> String {
        format!(r#"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"#)
    }

    /// Packs `body` into a minimal DOCX zip.
    fn pack(body: &str) -> Vec<u8> {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W_NS}"><w:body>{body}</w:body></w:document>"#
        );
        pack_entry("word/document.xml", xml.as_bytes())
    }

    fn pack_entry(name: &str, data: &[u8]) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buffer));
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .expect("start entry");
        writer.write_all(data).expect("write entry");
        writer.finish().expect("finish zip");
        buffer
    }

    #[test]
    fn extracts_text_and_sections_from_headings() {
        let bytes = pack(&format!(
            "{}{}{}{}",
            styled("Heading1", "Section One"),
            plain("Body of section one."),
            styled("Heading2", "Section Two"),
            plain("Body of section two."),
        ));
        let extraction = extract(&bytes).expect("extract docx");

        assert!(extraction.text.contains("Section One"));
        assert!(extraction.text.contains("Body of section one."));
        assert!(extraction.text.contains("Section Two"));
        assert!(extraction.text.contains("Body of section two."));
        assert_eq!(extraction.paragraph_count, 4);

        let sections = extraction.sections;
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].heading, "Section One");
        assert_eq!(sections[0].level, 1);
        assert_eq!(sections[0].text, "Body of section one.");
        assert_eq!(sections[1].heading, "Section Two");
        assert_eq!(sections[1].level, 2);
        assert_eq!(sections[1].text, "Body of section two.");
    }

    #[test]
    fn one_heading_and_two_paragraphs_fold_into_one_section() {
        let bytes = pack(&format!(
            "{}{}{}",
            styled("Heading1", "Overview"),
            plain("First paragraph."),
            plain("Second paragraph."),
        ));
        let extraction = extract(&bytes).expect("extract docx");

        assert_eq!(extraction.paragraph_count, 3);
        assert_eq!(
            extraction.text,
            "Overview\nFirst paragraph.\nSecond paragraph."
        );
        assert_eq!(extraction.sections.len(), 1);
        assert_eq!(extraction.sections[0].heading, "Overview");
        assert_eq!(extraction.sections[0].level, 1);
        assert_eq!(
            extraction.sections[0].text,
            "First paragraph.\nSecond paragraph."
        );
    }

    #[test]
    fn heading_style_ids_are_matched_case_insensitively() {
        let bytes = pack(&format!(
            "{}{}",
            styled("heading 1", "Lowercase Heading"),
            plain("Body text."),
        ));
        let extraction = extract(&bytes).expect("extract docx");
        assert_eq!(extraction.sections.len(), 1);
        assert_eq!(extraction.sections[0].heading, "Lowercase Heading");
        assert_eq!(extraction.sections[0].level, 1);
    }

    #[test]
    fn outline_level_is_honored_even_without_a_heading_style_id() {
        let bytes = pack(&format!(
            r#"<w:p><w:pPr><w:outlineLvl w:val="1"/></w:pPr><w:r><w:t>Outline-only heading</w:t></w:r></w:p>{}"#,
            plain("Body text."),
        ));
        let extraction = extract(&bytes).expect("extract docx");
        assert_eq!(extraction.sections.len(), 1);
        assert_eq!(extraction.sections[0].heading, "Outline-only heading");
        assert_eq!(extraction.sections[0].level, 2);
    }

    #[test]
    fn outline_level_nine_is_body_text_even_on_a_heading_style() {
        let bytes = pack(&format!(
            r#"{}<w:p><w:pPr><w:pStyle w:val="Heading2"/><w:outlineLvl w:val="9"/></w:pPr><w:r><w:t>Marked body</w:t></w:r></w:p>"#,
            styled("Heading1", "Real heading"),
        ));
        let extraction = extract(&bytes).expect("extract docx");
        assert_eq!(
            extraction.sections.len(),
            1,
            "{:?}",
            extraction.sections.len()
        );
        assert_eq!(extraction.sections[0].heading, "Real heading");
        assert_eq!(extraction.sections[0].text, "Marked body");
    }

    #[test]
    fn entities_and_split_runs_are_joined() {
        let bytes = pack(
            r#"<w:p><w:r><w:t>A &amp; B </w:t></w:r><w:r><w:t xml:space="preserve">&#67;&lt;</w:t></w:r></w:p>"#,
        );
        let extraction = extract(&bytes).expect("extract docx");
        assert_eq!(extraction.text, "A & B C<");
    }

    #[test]
    fn table_paragraphs_are_not_counted() {
        let bytes = pack(&format!(
            "{}<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>",
            plain("Outside."),
            plain("Inside the table."),
        ));
        let extraction = extract(&bytes).expect("extract docx");
        assert_eq!(extraction.paragraph_count, 1);
        assert_eq!(extraction.text, "Outside.");
    }

    #[test]
    fn a_zip_without_document_xml_is_refused() {
        let bytes = pack_entry("word/other.xml", b"<x/>");
        assert!(matches!(
            extract(&bytes),
            Err(DocxError::MissingDocumentXml)
        ));
    }

    #[test]
    fn bytes_that_are_not_a_zip_are_refused() {
        assert!(matches!(
            extract(b"not a zip at all"),
            Err(DocxError::Zip(_))
        ));
    }

    #[test]
    fn a_document_xml_over_the_limit_is_refused() {
        let bytes = pack(&plain("hello"));
        // The real limit admits it; a one-byte limit does not.
        assert!(extract_with_limit(&bytes, MAX_DOCUMENT_XML_BYTES).is_ok());
        assert!(matches!(
            extract_with_limit(&bytes, 1),
            Err(DocxError::DocumentTooLarge { limit: 1 })
        ));
    }
}
