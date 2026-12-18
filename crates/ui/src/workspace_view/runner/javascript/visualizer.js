(async raw => {
    const {template, data = {}, options = {}} = JSON.parse(raw);
    const flags = Object.create(null);
    for (const key of ["strict", "noEscape", "preventIndent", "ignoreStandalone", "explicitPartialContext"]) {
        if (typeof options?.[key] === "boolean") flags[key] = options[key];
    }
    const html = Handlebars.compile(template, flags)(data);
    if (typeof DOMParser === "undefined") return html;

    const parse = text => new DOMParser().parseFromString(
        "<!doctype html><html><body>" + text + "</body></html>", "text/html");
    const document = parse(html);
    // Never evaluate HTML introduced by a data field or a Handlebars substitution.
    const scripts = Array.from(parse(template).querySelectorAll("script"));
    for (const script of document.querySelectorAll("script")) script.remove();
    const pm = Object.freeze({getData: callback => callback(null, data)});
    const AsyncFunction = (async () => {}).constructor;
    const window = document.defaultView;
    window.pm = pm;
    for (const script of scripts) {
        if (script.hasAttribute("src") || !["", "text/javascript", "application/javascript"].includes(script.type || "")) continue;
        await new AsyncFunction("pm", "document", "window", script.textContent).call(window, pm, document, window);
    }
    return document.body.innerHTML;
})
