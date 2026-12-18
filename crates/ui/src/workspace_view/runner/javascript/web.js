(() => {
    "use strict";
    const boot = document.currentScript;
    const nonce = boot.nonce;
    const bytes = Uint8Array.from(atob(boot.dataset.view), c => c.charCodeAt(0));
    const {template, html, data} = JSON.parse(new TextDecoder().decode(bytes));
    boot.remove();
    // Only the original template supplies code. Rendered data stays inert.
    const original = document.createElement("template");
    original.innerHTML = template;
    // Keep selectors on the document roots when a template is a complete page.
    if (/<(html|body)\b/i.test(html)) {
        const parsed = new DOMParser().parseFromString(html, "text/html");
        for (const [source, target] of [[parsed.documentElement, document.documentElement], [parsed.body, document.body]]) {
            for (const {name, value} of source.attributes) {
                if (/^(class|id|style|dir|lang|data-.*)$/.test(name)) target.setAttribute(name, value);
            }
        }
    }
    const view = document.createElement("template");
    view.innerHTML = html;
    const blocked = "script, meta, base, link, iframe, frame, object, embed, portal";
    for (const node of view.content.querySelectorAll(blocked)) node.remove();
    document.body.append(view.content);
    Object.defineProperty(window, "pm", {value:Object.freeze({getData:callback=>callback(null, data)})});
    for (const element of original.content.querySelectorAll("script")) {
        if (element.hasAttribute("src")) continue;
        if (!["","text/javascript","application/javascript","module"].includes(element.type)) continue;
        const script = document.createElement("script");
        script.nonce = nonce;
        if (element.type) script.type = element.type;
        script.textContent = element.textContent;
        document.body.append(script);
    }
})();
