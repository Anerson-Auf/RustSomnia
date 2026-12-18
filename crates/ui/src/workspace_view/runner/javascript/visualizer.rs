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
    let lower = template.to_ascii_lowercase();
    let scripted = lower.contains("<script");
    let input = delta["visualizer"].to_string();
    let web_script = scripted
        && (lower.contains("<canvas")
            || lower.contains("getcontext(")
            || lower.contains("getcomputedstyle(")
            || lower
                .split("<script")
                .skip(1)
                .filter_map(|s| s.split_once('>'))
                .any(|(attrs, _)| {
                    attrs
                        .split_ascii_whitespace()
                        .any(|a| a == "src" || a.starts_with("src="))
                }));
    let rich = web_script
        || lower.contains("<canvas")
        || lower.contains("<link")
        || lower.contains("<style")
        || lower.contains("style=")
        || lower.contains("style ");
    let native = if web_script {
        None
    } else {
        with_dom::<String>(sdk, scripted, |render, _| {
            let job: Promise = render.call((input.as_str(),))?;
            job.finish()
        })
    };
    let web_only = native.is_none();
    let html = match native {
        Some(html) => html,
        None if rich => compile_markup(&input, sdk)?,
        None => return None,
    };
    if html.len() > MAX_HTML {
        return None;
    }
    let mut preview = serde_json::json!({"html":html});
    if rich || scripted || lower.contains("<summary") {
        preview["session"] = delta["visualizer"].take();
        if web_only || (!scripted && !lower.contains("<summary")) {
            preview["session"]["webOnly"] = true.into();
        }
    }
    delta["visualizer"] = preview;
    let result = serde_json::to_string(&delta).ok()?;
    if result.len() > MAX_FRAME {
        delta["visualizer"].as_object_mut()?.remove("session");
        return serde_json::to_string(&delta).ok();
    }
    Some(result)
}

pub(super) fn compile_markup(input: &str, sdk: &Path) -> Option<String> {
    with_dom::<String>(sdk, false, |render, _| {
        let job: Promise = render.call((input,))?;
        job.finish()
    })
    .filter(|html| html.len() <= MAX_HTML)
}

pub fn needs_web(input: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(input).is_ok_and(|v| v["webOnly"] == true)
}

const TURN: Duration = Duration::from_millis(1200);
pub(super) const FLAG: &str = "--runner-visualizer";
pub(super) const MAX_FRAME: usize = 256 * 1024;
#[path = "session.rs"]
mod session;
pub use session::{Frame, Session};

fn with_dom<T>(
    sdk: &Path,
    needs_dom: bool,
    f: impl for<'js> FnOnce(Function<'js>, &std::cell::Cell<Instant>) -> rquickjs::Result<T>,
) -> Option<T> {
    let compiler = HANDLEBARS.location(sdk);
    let code = HANDLEBARS.read(&compiler).ok()?;
    let dom = if needs_dom {
        Some(DOM.read(&DOM.location(sdk)).ok()?)
    } else {
        None
    };
    // A separate runtime has no access to the SDK, host calls, vault or request state.
    let rt = Runtime::new().ok()?;
    rt.set_memory_limit(48 * 1024 * 1024);
    rt.set_max_stack_size(2 * 1024 * 1024);
    let deadline = std::rc::Rc::new(std::cell::Cell::new(Instant::now() + TURN));
    let timeout = deadline.clone();
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() >= timeout.get())));
    let context = Context::full(&rt).ok()?;
    context
        .with(|ctx| -> rquickjs::Result<T> {
            ctx.eval::<(), _>(code)?;
            if let Some(mut source) = dom {
                source.push_str("\nglobalThis.DOMParser = DOMParser;");
                // QuickJS lacks Intl. LinkeDOM uses this one ungrouped formatter for CSS numbers.
                source.insert_str(0, "const Intl = { NumberFormat: class { format(n) { return String(Number(n.toFixed(6))) } } };\n");
                Module::evaluate(ctx.clone(), "dom", source)?.finish::<()>()?;
            }
            let render: Function = ctx.eval(include_str!("visualizer.js"))?;
            f(render,&deadline)
        }).ok()
}

pub(super) fn serve() -> Option<()> {
    use super::worker::read_frame;
    use std::io::Write;
    super::datasets::limit_worker()?;
    let sdk = std::env::args_os().nth(2)?;
    let input = read_frame(MAX_FRAME + 1)?;
    with_dom(Path::new(&sdk), true, |render, deadline| {
        let boot: Promise = render.call((input, true))?;
        let dispatch: Function = boot.finish()?;
        let mut event = String::new();
        let mut out = std::io::stdout().lock();
        loop {
            deadline.set(Instant::now() + TURN);
            let job: Promise = dispatch.call((event,))?;
            let frame: String = job.finish()?;
            if frame.len() > MAX_FRAME
                || frame.contains(['\n', '\r'])
                || writeln!(out, "{frame}").and_then(|_| out.flush()).is_err()
            {
                break;
            }
            let Some(next) = read_frame(32 * 1024) else {
                break;
            };
            event = next;
        }
        Ok(())
    })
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
