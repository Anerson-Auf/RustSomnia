use super::*;
use quick_xml::{Reader, Writer, events::Event};
use std::io::{Cursor, Seek, Write};
/// Passive source and text only. Never hand remote HTML to a browser.
pub(super) fn markup(bytes: &[u8], html: bool) -> Option<(String, String)> {
    let source = std::str::from_utf8(bytes).ok()?;
    if !source.trim_start().starts_with('<') || source.len() > 512 * 1024 {
        return None;
    }
    let mut reader = Reader::from_str(source);
    reader.config_mut().check_end_names = !html;
    let mut buf = vec![0u8; (bytes.len() * 5 + 1024).min(2 * 1024 * 1024)];
    let mut writer = Writer::new_with_indent(Cursor::new(buf.as_mut_slice()), b' ', 2);
    let mut text = String::new();
    let mut depth = 0usize;
    let mut hidden = 0usize;
    loop {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Eof => break,
            Event::Start(tag) => {
                let tag = tag.name().as_ref().to_ascii_lowercase();
                if matches!(tag.as_slice(), b"script" | b"style" | b"head") {
                    hidden += 1
                }
                if !html
                    || !matches!(
                        tag.as_slice(),
                        b"br" | b"img" | b"hr" | b"input" | b"link" | b"meta"
                    )
                {
                    depth += 1
                }
                if depth > 96 {
                    return None;
                }
                if matches!(
                    tag.as_slice(),
                    b"br" | b"p" | b"h1" | b"h2" | b"div" | b"li"
                ) {
                    text.push('\n')
                }
            }
            Event::End(tag) => {
                if matches!(
                    tag.name().as_ref().to_ascii_lowercase().as_slice(),
                    b"script" | b"style" | b"head"
                ) {
                    hidden = hidden.saturating_sub(1)
                }
                depth = depth.saturating_sub(1)
            }
            Event::Text(t) if hidden == 0 => {
                let s = t.decode().ok()?;
                if !s.trim().is_empty() {
                    text.push_str(s.trim());
                    text.push(' ')
                }
            }
            Event::GeneralRef(r) if hidden == 0 => {
                let r = r.decode().ok()?;
                text.push_str(match r.as_ref() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    "nbsp" => " ",
                    _ => "�",
                })
            }
            _ => (),
        }
        writer.write_event(event).ok()?;
    }
    let n = writer.into_inner().position() as usize;
    buf.truncate(n);
    Some((String::from_utf8(buf).ok()?, text.trim().to_owned()))
}
pub(super) fn xpath(bytes: &[u8], expr: &str) -> Result<String, String> {
    let xml = std::str::from_utf8(bytes).map_err(|_| "Expected UTF-8 XML")?;
    if xml.len() > 262144
        || xml.contains("<!DOCTYPE")
        || expr.len() > 256
        || markup(bytes, false).is_none()
    {
        return Err("Use XML up to 256 KiB without a DTD and a short XPath".into());
    }
    let doc = sxd_document::parser::parse(xml).map_err(|_| "Invalid XML")?;
    let document = doc.as_document();
    let value = sxd_xpath::evaluate_xpath(&document, expr).map_err(|_| "Invalid XPath")?;
    let mut s = String::new();
    if let sxd_xpath::Value::Nodeset(nodes) = value {
        for n in nodes.document_order() {
            if s.len() > 1024 * 1024 {
                return Err("Too many results".into());
            }
            s.push_str(&n.string_value());
            s.push('\n')
        }
    } else {
        s = value.string()
    }
    Ok(if s.is_empty() { "No matches".into() } else { s })
}
pub(super) fn extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"%PDF-") {
        Some(".pdf")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        Some(".wav")
    } else if bytes.starts_with(b"OggS") {
        Some(".ogg")
    } else if bytes.starts_with(b"fLaC") {
        Some(".flac")
    } else if bytes.starts_with(b"ID3") || bytes.starts_with(&[0xff, 0xfb]) {
        Some(".mp3")
    } else {
        None
    }
}
impl InsomniaAppView {
    pub(super) fn preview_media(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(r) = self.current().and_then(|t| t.response.as_ref()) else {
            return;
        };
        if r.historical {
            return;
        }
        let Some(ext) = extension(&r.result.body) else {
            return self.note("Select a PDF or audio response", false, cx);
        };
        let full = r.result.full_body.clone();
        let bytes = r.result.body.clone();
        let prompt = w.prompt(
            PromptLevel::Info,
            "Open response in the default viewer?",
            Some("Only open documents from a trusted source. A temporary copy will be created."),
            &["Cancel", "Open"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let file =
                tokio::task::spawn_blocking(move || -> std::io::Result<tempfile::NamedTempFile> {
                    let mut temp = tempfile::Builder::new()
                        .prefix("rustsomnia-")
                        .suffix(ext)
                        .tempfile()?;
                    if let Some(full) = full {
                        let mut f = full
                            .lock()
                            .map_err(|_| std::io::Error::other("File unavailable"))?;
                        f.rewind()?;
                        std::io::copy(&mut *f, &mut temp)?;
                    } else {
                        temp.write_all(&bytes)?
                    }
                    temp.flush()?;
                    Ok(temp)
                })
                .await;
            let Ok(Ok(tmp)) = file else {
                let _ = this.update(cx, |v, cx| v.note("Could not prepare preview", true, cx));
                return;
            };
            if this
                .update(cx, |_, cx| cx.open_with_system(tmp.path()))
                .is_ok()
            {
                tokio::time::sleep(Duration::from_secs(90)).await;
            }
            drop(tmp)
        })
        .detach()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passive_html_and_xpath() {
        let (pretty, text) = markup(
            b"<html><body><p>Hi</p><script>hidden</script></body></html>",
            true,
        )
        .unwrap();
        assert!(pretty.contains('\n'));
        assert_eq!(text, "Hi");
        assert_eq!(
            xpath(b"<r><a>one</a><a>two</a></r>", "/r/a[2]")
                .unwrap()
                .trim(),
            "two"
        );
        assert_eq!(extension(b"%PDF-1.6"), Some(".pdf"));
        assert!(extension(b"<script>").is_none());
    }
}
