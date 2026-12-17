// Called once in a new QuickJS context. Only the pinned browser SDK runs at boot.
((code, raw, wait, exchange, query) => {
    const input = JSON.parse(raw)
    if (input.validate) {
        const AsyncFunction = (async () => {}).constructor
        for (const source of input.validate) new AsyncFunction(source)
        return () => "{}"
    }
    const timers = new Map(), listeners = new Map()
    let sequence = 0, result, failed = false, skip = false
    function add(f, ms, repeat, args) {
        if (timers.size >= 512) throw Error()
        ms = Math.max(0, Math.min(3000, Number(ms) || 0))
        const id = ++sequence
        timers.set(id, {f, at: Date.now() + ms, ms, repeat, args})
        return id
    }
    const later = (f, ms, ...args) => add(f, ms, false, args)
    globalThis.setTimeout = later
    globalThis.setInterval = (f, ms, ...args) => add(f, ms, true, args)
    globalThis.setImmediate = (f, ...args) => later(f, 0, ...args)
    globalThis.clearTimeout = globalThis.clearInterval = globalThis.clearImmediate = id => timers.delete(id)
    globalThis.console = {log(){}, warn(){}, error(){}}
    // The browser Buffer shim imports File and Blob. Keep their contents in memory.
    globalThis.Blob = class Blob {
        constructor(parts = [], options = {}) {
            this.type = String(options.type || "").toLowerCase()
            this.bytes = Uint8Array.from(parts.flatMap(p => Array.from(
                p instanceof Blob ? p.bytes : typeof p === "string" ?
                    unescape(encodeURIComponent(p)).split("").map(c => c.charCodeAt(0)) : new Uint8Array(p))))
        }
        get size() { return this.bytes.length }
        async arrayBuffer() { return this.bytes.slice().buffer }
        async text() { return decodeURIComponent(Array.from(this.bytes, b => "%" + b.toString(16).padStart(2, "0")).join("")) }
        slice(a, b, type) { return new Blob([this.bytes.slice(a, b)], {type}) }
    }
    globalThis.File = class File extends Blob {
        constructor(parts, name, options = {}) {
            super(parts, options)
            this.name = String(name)
            this.lastModified = options.lastModified ?? Date.now()
        }
    }

    const state = input.state || {}
    const vault = new Map(Object.entries(state.vault || input.vault || {}))
    const jar = state.jar || []
    const {info, request, response} = input
    const host = input.host
    const asMap = values => Object.fromEntries(values.filter(x => !x.disabled).map(x => [x.key, x.value]))
    const vars = map => ({values: Object.entries(map).map(([key, value]) => ({key, value}))})
    const data = Object.fromEntries(Object.entries(input.variables)
        .filter(([k]) => k.startsWith("row.")).map(([k,v]) => [k.slice(4), v]))
    const environment = Object.assign(Object.create(null), input.variables)
    const collection = Object.assign(Object.create(null), state.collectionVariables || input.collection)
    for (const name of new Set([...Object.keys(input.collection), ...Object.keys(input.globals || {})])) {
        if (name !== "base_url" && !input.overrides.includes(name)) delete environment[name]
    }
    for (const [k,v] of Object.entries(state.shadow || {})) {
        if (v === null) delete environment[k]
        else environment[k] = v
    }

    function store(method, args) {
        if (input.managed) {
            const out = JSON.parse(exchange(JSON.stringify({op:"cookies",method,args})))
            if (!out || out.error) throw Error()
            return out.value ?? undefined
        }
        const [domain, path, key] = args
        const match = (c, d, p, k) => c.domain === d && c.path === p && c.key === k
        if (method === "putCookie" || method === "updateCookie") {
            const c = args.at(-1)
            if (c.domain !== host || jar.length >= 128) throw Error()
            const i = jar.findIndex(x => match(x, c.domain, c.path, c.key))
            if (i !== -1) jar.splice(i, 1)
            jar.push(c)
            return
        }
        if (method === "getAllCookies") return jar
        if (domain !== host) throw Error()
        if (method === "findCookie") return jar.find(c => match(c, domain, path, key))
        if (method === "findCookies") return jar.filter(c => path.startsWith(c.path))
        if (method === "removeCookie" || method === "removeCookies") {
            for (let i=jar.length-1; i>=0; --i) {
                if ((!path || jar[i].path === path) && (!key || jar[i].key === key)) jar.splice(i,1)
            }
            return
        }
        throw Error()
    }
    function emit(name, ...args) {
        const listener = listeners.get(name)
        if (!listener) throw Error()
        listener(...args)
    }
    function respond(channel, id, f) {
        later(() => {
            let value
            try { value = f() }
            catch { return emit(channel, id, Error("Unavailable in this run")) }
            emit(channel, id, null, value)
        }, 0)
    }
    function http(channel, id, call) {
        later(() => {
            const reply = JSON.parse(exchange(JSON.stringify(call)))
            if (!reply || reply.error) return emit(channel, id, Error("Script request failed"))
            if (reply.state?.vault) {
                vault.clear()
                for (const [k,v] of Object.entries(reply.state.vault)) vault.set(k,v)
            }
            if (reply.state?.jar) jar.splice(0,jar.length,...reply.state.jar)
            if (reply.response) stream(reply.response, reply.response.bytes)
            emit(channel, id, null, reply.response, reply.mutations ? {variableMutations:reply.mutations} : undefined)
        }, 0)
    }
    function dispatch(name, ...args) {
        switch (name) {
            case "execution.skipRequest.r": skip = true; break
            case "initialize":
                if (args[0]) throw Error()
                break
            case "execution.console":
            case "execution.assertion": break
            case "execution.assertion.r":
                if (args[1].some(a => !a.skipped && !a.passed)) failed = true
                break
            case "execution.result.r":
                if (args[0] || !args[1]) failed = true
                else result = args[1]
                break
            case "execution.request.r": {
                const [, , id, req] = args
                http("execution.response.r", id, {op:"send",
                    request: {...req.toJSON(),url:req.url.toString()}})
                break
            }
            case "execution.run_collection_request.r": {
                const [, , id, target, opts, scopes] = args
                const plain = JSON.parse(JSON.stringify(scopes))
                const globals = asMap(plain.globals), collectionVariables = asMap(plain.collectionVariables)
                const env = asMap(plain.environment), local = {...asMap(plain._variables), ...opts.variables}
                const variables = {...globals, ...collectionVariables, ...env, ...data, ...local}
                const shadow = Object.fromEntries(Object.keys(variables).map(k => [k, Object.hasOwn(env,k) ? env[k] : null]))
                http("execution.run_collection_request_response.r", id, {op:"run", id:target, variables,
                    state:{globals, collectionVariables, local, shadow, jar, vault:Object.fromEntries(vault)}})
                break
            }
            case "execution.datasets.r": {
                const [id, method, dataset, statement, params, options] = args
                respond(name, id, () => {
                    const result = query(JSON.stringify({dataset,method,statement,params,source:options?.source}))
                    if (!result) throw Error()
                    return JSON.parse(result)
                })
                break
            }
            case "execution.vault.r":
                respond(name, args[0], () => {
                    const [, op, key, value] = args
                    if (op === "get") return vault.get(key)
                    if (op === "unset") vault.delete(key)
                    else if (op === "set") vault.set(key, value)
                    else throw Error()
                })
                break
            case "execution.cookies.r":
                respond(name, args[0], () => store(args[2], args[3]))
                break
            default: failed = true
        }
    }
    globalThis.bridge = {
        on(name, f) { listeners.set(name, f) },
        once(name, f) { listeners.set(name, (...a) => { listeners.delete(name); f(...a) }) },
        off(name) { listeners.delete(name) },
        dispatch
    }
    const req = {
        method: request.method, url: request.url, header: request.headers, auth:request.auth ?? undefined,
        body: request.form ?? (request.body == null ? undefined : {mode:"raw", raw:request.body})
    }
    const context = {
        request: req, data, cookies: input.cookies,
        environment: vars(environment), collectionVariables: vars(collection),
        globals: vars(state.globals || input.globals || {}), _variables: vars(state.local || {})
    }
    if (response) context.response = {
        code: response.status, body: response.body, header: response.headers,
        responseTime: response.elapsed, responseSize: response.size, cookie: input.cookies
    }
    const options = {
        cursor: {iteration:info.iteration, cycles:info.iterationCount},
        legacy: {_itemId:info.requestId, _itemName:info.requestName, _itemPath:info.path,
            _eventItemName:info.requestName},
        allowSkipRequest: ["prerequest","beforeConnect","beforeProduce","beforeConsume"].includes(info.eventName),
        resolvedPackages: input.packages
    }
    const root = globalThis
    ;(0, eval)(code)
    // The browser bundle includes empty Node shims. Unsupported imports must fail the step.
    const bundled = root.require
    root.require = name => {
        if (typeof name !== "string" || ["fs", "os", "_process"].includes(name)) throw Error()
        return bundled(name)
    }
    const sdk = root.require("postman-collection")
    const structured = request.query?.length > 0
    let inline
    if (structured) {
        const url = new sdk.Url(request.url)
        inline = url.query.toJSON() || []
        for (const pair of request.query) url.query.add(pair)
        req.url = url.toJSON()
    }
    function stream(res, bytes) {
        const Buffer = root.require("buffer").Buffer
        res.stream = bytes == null ? Buffer.from(res.body ?? "", "utf8") : Buffer.from(bytes, "base64")
        delete res.body
        delete res.bytes
    }
    if (response) stream(context.response, response.bytes)
    const original = new sdk.Request({url:req.url, auth:req.auth}).toJSON()
    emit("initialize", {})
    const size = response ? "pm.response.responseSize = " + Number(response.size) + ";\n" : ""
    // This function is serialized into the SDK scope so that lists use its own constructors.
    function rpcFields(pm, rpc) {
        const sdk = require("postman-collection")
        const headers = entries => new sdk.HeaderList(null, entries.map(([key,value]) => ({key,value})))
        const messages = (items,times) => new sdk.PropertyList(function Message(item) {
            Object.assign(this,item)
        }, null, items.map((data,i) => ({data, timestamp: times?.[i] == null ? undefined : new Date(times[i])})))
        const request = Object.create(pm.request, {
            methodPath:{value:rpc.method},
            metadata:{value:headers(Object.entries(rpc.metadata))},
            messages:{value:messages(rpc.messages,rpc.sent)}
        })
        const res = rpc.response
        const response = res && {
            statusCode:res.sampled ? undefined : 0,
            metadata:headers(res.metadata),
            trailers:headers(res.trailers),
            messages:messages(res.messages,res.at),
            responseTime:res.elapsed
        }
        const current = rpc.message
        const message = current ? {data:current.data, timestamp:new Date(current.timestamp)} : undefined
        return {request:{value:request},response:{value:response},message:{value:message}}
    }
    function mcpFields(pm, mcp) {
        pm.request.connection = mcp.request
        return {request:{value:mcp.request}, response:{value:mcp.response ?? undefined}}
    }
    function kafkaFields(pm, event) {
        function decode(record) {
            if (!record) return undefined
            for (const key of ["key","value"]) {
                const bytes = key + "Bytes"
                if (record[bytes]) {
                    record[key] = Uint8Array.from(record[bytes])
                    delete record[bytes]
                }
            }
            return record
        }
        const request = decode(event.request)
        Object.defineProperty(pm.request, "connection", {get() {
            const out = {...request}
            for (const key of ["key","value"]) {
                if (out[key] instanceof Uint8Array) {
                    out[key + "Bytes"] = Array.from(out[key])
                    delete out[key]
                }
            }
            return out
        }})
        const response = event.response ?? undefined
        if (response?.messages) response.messages.forEach(decode)
        return {request:{value:request}, message:{value:decode(event.message)}, response:{value:response}}
    }
    function graphFields(pm) {
        const {query, variables} = JSON.parse(pm.request.body.raw)
        const request = Object.create(pm.request, {
            query:{value:query}, variables:{value:JSON.stringify(variables ?? {})}
        })
        if (!pm.response) return {request:{value:request}}
        let raw
        try { raw = pm.response.json() ?? {} } catch { raw = {} }
        const http = {statusCode:pm.response.code,headers:pm.response.headers}
        const response = Object.create(pm.response, {
            data:{value:raw.data},
            transport:{value:{http}},
            to:{get() {
                const wrap = chain => new Proxy(chain, {
                    get(target,key) {
                        if (key === "statusCode") return n => pm.expect(http.statusCode).to.equal(n)
                        if (key === "ok") return pm.expect(raw.errors || []).to.be.empty
                        const value = Reflect.get(target,key)
                        return key === "have" || key === "be" ? wrap(value) : value
                    }
                })
                return wrap(pm.response.to)
            }}
        })
        if (raw.errors?.length) response.errors = raw.errors
        return {request:{value:request},response:{value:response}}
    }
    function isGraph() {
        if (!request.body) return false
        try {
            const payload = JSON.parse(request.body)
            return typeof payload?.query === "string" &&
                /^\s*(?:#.*\n\s*)*(?:query\b|mutation\b|subscription\b|fragment\b|\{)/.test(payload.query)
        } catch { return false }
    }
    const graph = isGraph()
    const fields = input.grpc
        ? "(" + rpcFields.toString() + ")(pm,JSON.parse(" + JSON.stringify(JSON.stringify(input.grpc)) + "))"
        : input.kafka ? "(" + kafkaFields.toString() + ")(pm,JSON.parse(" + JSON.stringify(JSON.stringify(input.kafka)) + "))"
        : input.mcp ? "(" + mcpFields.toString() + ")(pm,JSON.parse(" + JSON.stringify(JSON.stringify(input.mcp)) + "))"
        : graph ? "(" + graphFields.toString() + ")(pm)" : "{}"
    const source = size + `
        await (async (pm) => {
            const insomnia = pm, expect = pm.expect
            ${input.source}
        })(Object.create(pm, {
            ...${fields},
            sendRequest:{value:(request, callback) => {
                const resolve = (_, v) => typeof v === "string" ? pm.variables.replaceIn(v) : v
                return pm.sendRequest(JSON.parse(JSON.stringify(request),resolve),callback)
            }},
            execution:{value:Object.create(pm.execution, {
            skipRequest:{value:() => { pm.execution.skipRequest(); throw Error() }}
        })}}))
    `
    const eventName = input.grpc
        ? input.grpc.message ? "onIncomingMessage" : input.grpc.response ? "afterResponse" : "beforeInvoke"
        : graph ? response ? "afterResponse" : "beforeQuery" : info.eventName
    emit("execute", "r", {listen:eventName, script:{exec:[source]}}, context, options)

    function finish() {
        const next = input.nested ? undefined : result.return.nextRequest
        const serialized = result.toJSON()
        const globals = asMap(serialized.globals.values)
        const collectionVariables = asMap(serialized.collectionVariables.values)
        const local = asMap(serialized._variables.values)
        const env = asMap(serialized.environment.values)
        const values = {...globals, ...collectionVariables, ...env, ...data, ...local}
        const changes = Object.create(null), shadow = Object.create(null)
        const names = new Set([...Object.keys(input.variables), ...Object.keys(values)])
        const text = value => value == null ? null : typeof value === "object" ? JSON.stringify(value) : String(value)
        for (const k of names) {
            const next = Object.hasOwn(values,k) ? text(values[k]) : null
            if (next !== (Object.hasOwn(input.variables,k) ? input.variables[k] : null)) changes[k] = next
            const underlying = Object.hasOwn(env,k) ? env[k] : null
            if (next !== underlying || Object.hasOwn(input.collection,k)) shadow[k] = underlying
        }
        const edits = []
        let body, url, method, params, auth
        if (!response && !input.grpc && !input.mcp && !input.kafka) {
            const headers = result.request.headers.toJSON().filter(h => !h.disabled)
            const keys = new Set([...request.headers, ...headers].map(h => h.key.toLowerCase()))
            for (const key of keys) {
                const get = list => list.filter(h => h.key.toLowerCase() === key).map(h => String(h.value))
                const before = get(request.headers), after = get(headers)
                if (JSON.stringify(before) === JSON.stringify(after)) continue
                if (before.length) edits.push([key, null])
                for (const value of after) edits.push([key, value])
            }
            const rawBody = result.request.body?.raw
            if (rawBody != null && rawBody !== request.body) body = rawBody
            const changed = (a,b) => JSON.stringify(a) !== JSON.stringify(b)
            const actualAuth = result.request.auth?.toJSON()
            if (changed(actualAuth,original.auth)) auth = actualAuth || {type:"noauth"}
            let target = result.request.url.toString()
            if (structured) {
                const current = result.request.url.toJSON()
                const all = current.query || []
                // Preserve the original wire encoding of any query already present in the URL.
                if (changed(inline, all.slice(0,inline.length))) {
                    params = []
                } else {
                    if (changed(all,original.url.query)) params = all.slice(inline.length)
                    target = new sdk.Url({...current,query:inline}).toString()
                }
            }
            if (target !== request.url) url = target
            if (result.request.method !== request.method) method = result.request.method
        }
        const scopes = ["environment","collectionVariables","globals","_variables"]
        const mutations = input.nested ? Object.fromEntries(scopes.map(k=>[k,serialized[k].mutations])) : undefined
        return JSON.stringify({changes, edits, body, url, method, params, auth, skip, mutations,
            next: next === undefined ? undefined : next === null ? "End" : {Request:next},
            visualizer: result.return.visualizer,
            connection: (input.mcp || input.kafka) && result.request.connection,
            state:{globals, collectionVariables, local, shadow, jar, vault:Object.fromEntries(vault)}})
    }
    return () => {
        if (failed) throw Error()
        if (result) return finish()
        if (!timers.size) throw Error()
        const [id,t] = [...timers].sort((a,b) => a[1].at-b[1].at)[0]
        if (t.at > Date.now()) wait(Math.max(0, t.at-Date.now()))
        if (t.repeat) t.at = Date.now()+t.ms
        else timers.delete(id)
        t.f(...t.args)
        return ""
    }
})
