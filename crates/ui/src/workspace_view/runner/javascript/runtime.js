// Run once inside a fresh QuickJS context. No host functions are installed.
(async (raw) => {
    "use strict";
    const input = JSON.parse(raw);
    const AsyncFunction = (async () => {}).constructor;
    const compile = source => new AsyncFunction("pm", "insomnia", "expect", "console", '"use strict";\n' + source);
    if (input.validate) {
        for (const source of input.validate) compile(source);
        return "{}";
    }
    const changes = Object.create(null);
    const values = Object.assign(Object.create(null), input.variables);
    const rows = Object.create(null);
    for (const [k,v] of Object.entries(values)) if (k.startsWith("row.")) rows[k.slice(4)] = v;
    const read = obj => ({
        get: k => obj[k],
        has: k => Object.hasOwn(obj,k),
        toObject: () => ({...obj}),
        replaceIn: text => String(text).replace(/\{\{\s*([^{}]+?)\s*\}\}/g,
            (match, name) => obj[name] ?? match)
    });
    const vars = {
        ...read(values),
        set(key, value) {
            if (value === undefined || value === null) throw Error();
            values[key] = changes[key] = typeof value === "object" ? JSON.stringify(value) : String(value);
        },
        unset(key) { delete values[key]; changes[key] = null; }
    };
    const edits = [];
    function headers(list, writable) {
        const name = key => String(key).toLowerCase();
        const get = key => list.find(h => name(h.key) === name(key))?.value;
        const remove = key => {
            list = list.filter(h => name(h.key) !== name(key));
            edits.push([String(key), null]);
        };
        const add = h => {
            const key = String(h.key ?? h.name);
            list.push({key, value: String(h.value)});
            edits.push([key, String(h.value)]);
        };
        return {
            get, has:key => get(key) !== undefined,
            all: () => list.map(h => ({...h})),
            toObject: () => Object.fromEntries(list.map(h => [h.key,h.value])),
            ...(writable ? {add, remove, upsert(h) {remove(h.key ?? h.name); add(h);}} : {})
        };
    }
    const req = input.request;
    const response = input.response;
    const outgoing = headers(req.headers, !response);
    let body;
    const update = value => {
        if (response) throw Error();
        body = typeof value === "string" ? value : value.raw;
        if (typeof body !== "string") throw Error();
    };
    const request = Object.freeze({
        method: req.method, url: req.url, headers: outgoing,
        body: Object.freeze({get raw(){return body ?? req.body;},update}),
        addHeader: h => outgoing.add(h), removeHeader: k => outgoing.remove(k),
        getHeader: k => outgoing.get(k), setBody:update, updateBody:update
    });
    const equal = (a,b) => a === b || (a !== null && b !== null &&
        typeof a === "object" && typeof b === "object" && Array.isArray(a) === Array.isArray(b) &&
        Object.keys(a).length === Object.keys(b).length &&
        Object.keys(a).every(k => Object.hasOwn(b,k) && equal(a[k],b[k])));
    function expect(value) {
        let negate = false, deep = false;
        function check(success) {
            if (Boolean(success) === negate) throw Error();
            negate = false;
            return proxy;
        }
        const same = other => check(deep ? equal(value,other) : Object.is(value,other));
        const type = t => check((Array.isArray(value) ? "array" : value === null ? "null" : typeof value) === t);
        const chain = {
            equal:same, equals:same, eq:same, eql:b=>check(equal(value,b)), a:type, an:type,
            get not() {negate = !negate;return chain;},
            get deep() {deep = true;return chain;},
            get ok() {return check(value);},
            get true() {return check(value === true);},
            get false() {return check(value === false);},
            get null() {return check(value === null);},
            get undefined() {return check(value === undefined);},
            get exist() {return check(value != null);},
            get empty() {return check(Object.keys(value).length === 0);},
            property(k,...args) {
                const has = value != null && Object.hasOwn(value,k);
                check(has && (!args.length || (deep ? equal(value[k],args[0]) : value[k] === args[0])));
                return expect(has ? value[k] : undefined);
            },
            include: b => check(typeof value?.includes === "function" ? value.includes(b)
                : Object.keys(b).every(k => equal(value[k],b[k]))),
            oneOf: b => check(b.includes(value)), match:r=>check(r.test(value)),
            above:n=>check(value>n), below:n=>check(value<n), least:n=>check(value>=n),
            most:n=>check(value<=n), within:(a,b)=>check(value>=a && value<=b),
            lengthOf:n=>check(value.length===n)
        };
        for (const k of ["to","be","is","that","which","and","has","have","with","of","at"]) chain[k] = chain;
        chain.greaterThan=chain.above;
        chain.lessThan=chain.below;
        chain.contain=chain.include;
        const proxy = new Proxy(chain, {get(o,key) {
            if (key === "then") return undefined;
            if (!(key in o)) throw Error();
            const value = o[key];
            return value === o ? proxy : value;
        }});
        return proxy;
    }
    const strict = obj => new Proxy(obj, {get(o,k){
        if (k === "then") return undefined;
        if (!(k in o)) throw Error();
        return o[k];
    }});
    let reply;
    if (response) {
        const h = headers(response.headers, false);
        const json = () => JSON.parse(response.body);
        const code = response.status;
        const have = {
            status: s => expect(code).equal(s),
            header(key,...args) {expect(h.has(key)).true; if(args.length) expect(h.get(key)).equal(args[0]);},
            body: s => expect(response.body).equal(s),
            jsonBody(path,...args) {
                let v = json();
                if(path) for(const key of path.split(".")) {expect(v).to.have.property(key); v=v[key];}
                if(args.length) expect(v).to.deep.equal(args[0]);
            }
        };
        const be = {
            get ok(){return expect(code).equal(200);},
            get success(){return expect(code).within(200,299);},
            get json(){json(); return true;}
        };
        reply = Object.freeze({code,status:code,responseTime:response.elapsed,headers:h,
            json,text:()=>response.body,to:strict({have:strict(have),be:strict(be)}),getHeader:h.get});
    }
    const pending = [];
    let failed = false;
    function test(label, fn) {
        try {
            if (typeof fn !== "function" || fn.length) throw Error();
            const p=fn();
            if(p && typeof p.then === "function") pending.push(Promise.resolve(p).catch(()=>{failed=true;}));
        } catch {failed=true;}
    }
    const api = Object.freeze({test,expect,request,response:reply,environment:vars,variables:vars,
        collectionVariables:vars, iterationData:read(rows),info:Object.freeze(input.info)});
    const quiet = Object.freeze({log(){},warn(){},info(){},debug(){},error(){}});
    await compile(input.source)(api,api,expect,quiet);
    for (const test of pending) await test;
    if (failed) throw Error();
    return JSON.stringify({changes,edits,body});
})
