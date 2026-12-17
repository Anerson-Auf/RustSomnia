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
    const fire = (node,type) => node.dispatchEvent(new window.Event(type,{bubbles:true,cancelable:true}));
    const defaults = new WeakMap();
    function initialize(node) {
        if (defaults.has(node)) return;
        if (node.localName === "select" && !node.multiple && node.options.length &&
            !Array.from(node.options).some(o=>o.selected)) node.options[0].selected = true;
        if (node.checked === undefined) node.checked = node.hasAttribute("checked");
        defaults.set(node, {
            value:node.value, checked:node.checked,
            selected:node.localName === "select" && Array.from(node.options).find(o=>o.selected)
        });
    }
    function reset(form) {
        if (!fire(form,"reset")) return;
        for (const field of form.querySelectorAll("input, textarea, select")) {
            const original = defaults.get(field);
            if (!original) continue;
            if (field.localName === "select") {
                if (original.selected) original.selected.selected = true;
            } else {
                field.value = original.value;
                field.checked = original.checked;
            }
        }
    }
    for (const field of document.querySelectorAll("input, textarea, select")) initialize(field);
    for (const form of document.querySelectorAll("form")) form.reset = () => reset(form);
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
            initialize(node);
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
    return async raw => {
        if (!raw) return frame();
        const {id,value} = JSON.parse(raw);
        const node = visible.get(id);
        if (!node) return frame();
        const type = kind(node);
        if (type === "button") {
            if (fire(node,"click")) {
                const form = node.closest("form");
                if (form && node.type === "reset") reset(form);
                if (form && (node.type === "submit" || (node.localName === "button" && !node.hasAttribute("type")))) fire(form, "submit");
                if (node.localName === "summary" && node.parentElement) node.parentElement.toggleAttribute("open");
            }
        } else {
            if (type === "checkbox" || type === "radio") {
                const before = new Map([[node,node.checked]]);
                if (type === "radio") {
                    if (node.name) {
                        for (const other of document.querySelectorAll('input[type="radio"]')) {
                            if (other.name !== node.name || other.closest("form") !== node.closest("form")) continue;
                            before.set(other,other.checked);
                            other.checked = false;
                        }
                    }
                    node.checked = true;
                } else node.checked = !node.checked;
                if (!fire(node,"click")) {
                    for (const [field,checked] of before) field.checked = checked;
                    return frame();
                }
                if (before.get(node) === node.checked) return frame();
            } else if (type === "select") {
                const option = node.options[Number(value)];
                if (!option || option.disabled) return frame();
                option.selected = true;
            } else node.value = value;
            fire(node,"input");
            fire(node,"change");
        }
        await Promise.resolve();
        return frame();
    };
})
