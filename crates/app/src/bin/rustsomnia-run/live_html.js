(() => {
    "use strict";
    const key = location.hash.slice(1);
    const get = id => document.getElementById(id);
    const controls = get("controls");
    let index = 0, pending = Promise.resolve(), serial = 0;
    const entries = new Map();

    function send(event) {
        const revision = ++serial;
        pending = pending.then(async () => {
            const response = await fetch("/", {method:"POST",
                headers:{"Content-Type":"application/json","X-RustSomnia":key},
                body:JSON.stringify(event)});
            if (!response.ok) throw Error();
            const result = await response.json();
            if (event.close) {
                document.body.textContent = "Preview closed";
                return;
            }
            if (revision !== serial) return;
            const {number, total, frame} = result;
            get("status").textContent = "";
            get("title").textContent = "Request " + number;
            get("page").textContent = (index + 1) + " / " + total;
            get("prev").disabled = index === 0;
            get("next").disabled = index + 1 >= total;
            // Only the parent's attribute-free, sanitized HTML reaches this element.
            get("output").innerHTML = frame.html;
            update(frame.controls);
        }).catch(() => {
            get("status").textContent = "Preview unavailable. Reset the view or restart the report.";
        });
    }

    function update(list) {
        const visible = new Set(list.map(c => c.id));
        for (const [id, entry] of entries) {
            if (!visible.has(id)) { entry.root.remove(); entries.delete(id); }
        }
        list.forEach((c, i) => {
            let entry = entries.get(c.id);
            if (!entry || entry.kind !== c.kind) {
                if (entry) entry.root.remove();
                const tag = ["button","select"].includes(c.kind) ? c.kind : "input";
                const field = document.createElement(tag);
                if (tag === "input") field.type = c.kind;
                const root = document.createElement("label");
                const text = document.createElement("span");
                root.append(text,field);
                const action = tag === "button" ? "click" : c.kind === "text" ? "input" : "change";
                field.addEventListener(action, () => send({index,id:c.id,value:field.value}));
                entry = {root,field,text,kind:c.kind};
                entries.set(c.id,entry);
            }
            const {root,field,text} = entry;
            if (controls.children[i] !== root) controls.insertBefore(root,controls.children[i] || null);
            if (c.kind === "button") field.textContent = c.label;
            else text.textContent = c.label;
            if (c.kind === "text" && field.value !== c.value) field.value = c.value;
            if (c.kind === "checkbox" || c.kind === "radio") field.checked = c.checked;
            if (c.kind === "select") {
                field.replaceChildren(...c.options.map((s, j) => new Option(s,String(j))));
                field.selectedIndex = c.selected;
            }
        });
    }
    function load(next) {
        index = Math.max(0,next);
        update([]);
        get("status").textContent = "Loading preview…";
        get("output").replaceChildren();
        send({index});
    }
    get("prev").onclick = () => load(index - 1);
    get("next").onclick = () => load(index + 1);
    get("reset").onclick = () => load(index);
    get("close").onclick = () => send({index,close:true});
    load(0);
})();
