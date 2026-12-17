use super::sandbox::{DOM, HANDLEBARS};
use rquickjs::{Context, Function, Module, Promise, Runtime};
use std::path::Path;
use std::time::{Duration, Instant};

const MAX_HTML: usize = 128 * 1024;

pub(super) fn render(output: String, sdk: &Path) -> Option<String> {
    let mut delta: serde_json::Value = serde_json::from_str(&output).ok()?;
    let Some(template) = delta["visualizer"]["template"].as_str() else {
        return Some(output);
    };
    let compiler = HANDLEBARS.location(sdk);
    if !compiler.try_exists().ok()? {
        // Earlier offline installations can still inspect the template and data.
        return Some(output);
    }
    let code = HANDLEBARS.read(&compiler).ok()?;
    let dom = if template.to_ascii_lowercase().contains("<script") {
        Some(DOM.read(&DOM.location(sdk)).ok()?)
    } else {
        None
    };
    let input = delta["visualizer"].to_string();
    // A separate runtime has no access to the SDK, host calls, vault or request state.
    let rt = Runtime::new().ok()?;
    rt.set_memory_limit(48 * 1024 * 1024);
    rt.set_max_stack_size(2 * 1024 * 1024);
    let deadline = Instant::now() + Duration::from_millis(1200);
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&rt).ok()?;
    let html = context
        .with(|ctx| -> rquickjs::Result<String> {
            ctx.eval::<(), _>(code)?;
            if let Some(mut source) = dom {
                source.push_str("\nglobalThis.DOMParser = DOMParser;");
                // QuickJS lacks Intl. LinkeDOM uses this one ungrouped formatter for CSS numbers.
                source.insert_str(0, "const Intl = { NumberFormat: class { format(n) { return String(Number(n.toFixed(6))) } } };\n");
                Module::evaluate(ctx.clone(), "dom", source)?.finish::<()>()?;
            }
            let render: Function = ctx.eval(include_str!("visualizer.js"))?;
            let job: Promise = render.call((input,))?;
            job.finish()
        })
        .ok()?;
    if html.len() > MAX_HTML {
        return None;
    }
    delta["visualizer"] = serde_json::json!({"html":html});
    serde_json::to_string(&delta).ok()
}

pub(super) fn sanitize(html: &str) -> Option<String> {
    if html.len() > MAX_HTML || html.matches('<').count() > 2048 {
        return None;
    }
    let tags = [
        "p",
        "div",
        "span",
        "b",
        "strong",
        "em",
        "i",
        "s",
        "u",
        "pre",
        "code",
        "br",
        "blockquote",
        "ul",
        "ol",
        "li",
        "hr",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "table",
        "thead",
        "tbody",
        "tfoot",
        "tr",
        "th",
        "td",
        "caption",
    ];
    let clean = ammonia::Builder::default()
        .tags(tags.into_iter().collect())
        .generic_attributes(Default::default())
        .tag_attributes(Default::default())
        .link_rel(None)
        .clean(html)
        .to_string();
    // The native renderer walks nested blocks recursively. Only attribute-free
    // tags can survive cleaning. Literal angle brackets in text are escaped.
    let mut depth = 0usize;
    for tag in clean.split('<').skip(1) {
        if tag.starts_with('/') {
            depth = depth.saturating_sub(1);
        } else if !tag.starts_with("br>") && !tag.starts_with("hr>") {
            depth += 1;
            if depth > 48 {
                return None;
            }
        }
    }
    (clean.len() <= MAX_HTML).then_some(clean)
}

#[test]
fn strips_active_content_and_bounds_native_layout() {
    let input = r#"<p onclick="go()" style="display:none"><a href="file:///tmp">ok</a><script>hidden</script></p><img src="https://invalid"><svg onload="bad()"></svg>"#;
    assert_eq!(sanitize(input).unwrap(), "<p>ok</p>");
    assert!(sanitize(&"<div>".repeat(50)).is_none());
    assert!(sanitize(&"a".repeat(MAX_HTML + 1)).is_none());
}
