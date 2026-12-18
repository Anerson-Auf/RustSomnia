(() => {
    "use strict";
    const boot = document.currentScript;
    const nonce = boot.nonce;
    const bytes = Uint8Array.from(atob(boot.dataset.view), c => c.charCodeAt(0));
    const {template, html, data, files} = JSON.parse(new TextDecoder().decode(bytes));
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
    const lookup = (url, kind) => {
        if (Object.hasOwn(files, url) && files[url][0] === kind) return files[url][1];
        document.body.textContent = "Missing script or stylesheet. Open with a matching asset manifest.";
        throw Error("Missing approved asset");
    };
    const links = 'link[rel~="stylesheet" i][href]';
    const approved = new Set(Array.from(original.content.querySelectorAll(links), link=>link.getAttribute("href")));
    for (const link of view.content.querySelectorAll(links)) {
        const url = link.getAttribute("href");
        if (!approved.has(url)) continue;
        const style = document.createElement("style");
        style.textContent = lookup(url, "style");
        style.media = link.media;
        link.replaceWith(style);
    }
    const blocked = "script, meta, base, link, iframe, frame, object, embed, portal";
    for (const node of view.content.querySelectorAll(blocked)) node.remove();
    document.body.append(view.content);
    Object.defineProperty(window, "pm", {value:Object.freeze({getData:callback=>callback(null, data)})});
    for (const element of original.content.querySelectorAll("script")) {
        if (!["","text/javascript","application/javascript","module"].includes(element.type)) continue;
        const script = document.createElement("script");
        script.nonce = nonce;
        if (element.type) script.type = element.type;
        script.textContent = element.hasAttribute("src")
            ? lookup(element.getAttribute("src"), "script")
            : element.textContent;
        document.body.append(script);
    }
})();
