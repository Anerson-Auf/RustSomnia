(async (raw, live = false) => {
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
    document.dispatchEvent(new window.Event("DOMContentLoaded", {bubbles:true}));
    window.dispatchEvent(new window.Event("load"));
    if (!live) return document.body.innerHTML;

    // Identity follows the actual node through reorders and replacements.
    const ids = new WeakMap();
    let next = 0, visible = new Map();
    const kind = node => {
        if (node.localName === "select") return "select";
        if (node.localName === "textarea") return "text";
        if (node.localName === "button" || node.localName === "summary") return "button";
        const type = (node.getAttribute("type") || "text").toLowerCase();
        if (["button","submit","reset"].includes(type)) return "button";
        if (["checkbox","radio"].includes(type)) return type;
        if (["text","number","range","search","email","url","tel","date","color"].includes(type)) return "text";
    };
    const selector = "button, input, select, textarea, summary";
    function frame() {
        const controls = [];
        visible = new Map();
        for (const node of document.querySelectorAll(selector)) {
            const type = kind(node);
            if (!type || node.closest("[hidden]") || node.disabled || node.style.display === "none") continue;
            if (node.localName !== "summary" && node.closest("details:not([open])")) continue;
            if (controls.length >= 32) throw Error();
            if (!ids.has(node)) ids.set(node, ++next);
            const id = ids.get(node);
            visible.set(id, node);
            const label = node.getAttribute("aria-label") || node.getAttribute("placeholder") ||
                (type === "button" && (node.textContent || node.value)) ||
                node.closest("label")?.textContent || node.name || node.id || type;
            if (node.checked === undefined) node.checked = node.hasAttribute("checked");
            const options = type === "select" ? Array.from(node.options, o => o.textContent) : [];
            if (options.length > 64) throw Error();
            const selected = type === "select" ? Math.max(0, Array.from(node.options).findIndex(o=>o.selected)) : 0;
            controls.push({id, kind:type, label:String(label).trim().slice(0,128),
                value:String(node.value || ""), checked:!!node.checked, options, selected});
        }
        const body = document.body.cloneNode(true);
        for (const node of body.querySelectorAll("[hidden], script, style, button, input, select, textarea, summary, details:not([open])")) node.remove();
        for (const node of body.querySelectorAll("[style]")) {
            if (node.style.display === "none" || node.style.visibility === "hidden") node.remove();
        }
        return JSON.stringify({html:body.innerHTML, controls});
    }
    const fire = (node,type) => node.dispatchEvent(new window.Event(type,{bubbles:true,cancelable:true}));
    return async raw => {
        if (!raw) return frame();
        const {id,value} = JSON.parse(raw);
        const node = visible.get(id);
        if (!node) return frame();
        const type = kind(node);
        if (type === "button") {
            if (fire(node,"click")) {
                const form = node.closest("form");
                if (form && node.type === "reset") fire(form,"reset");
                if (form && (node.type === "submit" || (node.localName === "button" && !node.hasAttribute("type")))) fire(form, "submit");
                if (node.localName === "summary" && node.parentElement) node.parentElement.toggleAttribute("open");
            }
        } else {
            if (type === "checkbox" || type === "radio") {
                if (type === "radio") {
                    for (const other of visible.values()) if (other.name === node.name && kind(other) === "radio") other.checked = false;
                    node.checked = true;
                } else node.checked = !node.checked;
                fire(node,"click");
            } else if (type === "select") {
                const option = node.options[Number(value)];
                if (!option || option.disabled) return frame();
                for (const item of node.options) item.selected = (item === option);
            } else node.value = value;
            fire(node,"input");
            fire(node,"change");
        }
        await Promise.resolve();
        return frame();
    };
})
