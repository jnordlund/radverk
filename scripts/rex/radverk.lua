-- Rex Server 1.1 previews. No default key bindings. Never put credentials, arguments or replies in
-- self.state (persisted by Rex). Each block belongs to one workspace only.
-- Set at installation time, never from block arguments or persisted state.
local executable = "radverk"

local function local_peer(ctx)
    local p = type(ctx) == "table" and ctx.principal
    if type(p) == "table" and p.kind == "peer" and p.transport == "unix" and type(p.pid) == "number"
       and p.pid > 1 and p.pid <= 2147483647 and p.pid % 1 == 0 then return p.pid end
end

-- Rex 1.1 discards nulls and decodes [] as {}. Restore the private wire
-- markers before returning a native JSON result, including NULLs inside rows.
local function restore(value)
    if type(value) ~= "table" then return value end
    if value["$radverk"] == "null" then return rex.json.null end
    if value["$radverk"] == "array" then return rex.json.array{} end
    for k, v in pairs(value) do value[k] = restore(v) end
    return value
end

local function exchange(link, message)
    message.key = link.key
    -- Every method has the same five-second budget in Radverk. Leave
    -- one second for starting the bridge and returning a terminal error.
    local started, result = pcall(rex.exec, {executable, "rex-bridge", link.id},
                                       {stdin = rex.json.encode(message) .. "\n", timeout = message.type == "pulse" and 3 or 6})
    if started and result and result.ok then
        local ok, reply = pcall(rex.json.decode, result.stdout)
        if ok and type(reply) == "table" then return restore(reply) end
    end
    return {error = "disconnected"}
end

local function attach(self, args, ctx)
    if not local_peer(ctx) or self.cache.link then return {error = "forbidden"} end
    if type(args) ~= "table" or type(args.key) ~= "string" or type(args.id) ~= "string" or
       #args.key ~= 64 or not args.key:match("^%x+$") or
       #args.id ~= 32 or not args.id:match("^%x+$") then
        return {error = "invalid_input"}
    end
    local link = {key = args.key, id = args.id}
    if not exchange(link, {type = "pulse"}).connected then return {error = "bridge_unavailable"} end
    self.cache.link = link
    local function pulse()
        if not rex.block(self.id) then return end
        local reply = exchange(link, {type = "pulse"})
        if reply.connected then rex.after(2, pulse) end
    end
    rex.after(2, pulse)
    return {attached = true}
end

local function method(name, fields, database)
    if database and name ~= "list_databases" then
        fields.profile = "string?"
        fields.database = "string?"
    end
    return {args = fields, run = function(self, args, ctx)
        local pid = local_peer(ctx)
        if not pid then return {error = "forbidden"} end
        if not self.cache.link then return {error = "disconnected"} end
        if type(args) ~= "table" then return {error = "invalid_input"} end
        -- Caller identity comes exclusively from Rex's Unix peer credentials.
        return exchange(self.cache.link, {
            type = name, pid = pid, args = database and args or nil,
            sql = not database and args.sql or nil, edit_id = args.edit_id
        })
    end}
end

local function read(name)
    return method(name, {sql = "string", limit = "integer?", max_bytes = "integer?",
                         timeout = "integer?", summary = "boolean?"}, true)
end

rex.block_type{
    name = "dev.radverk.share",
    title = "Radverk",
    description = "Private link to a local Radverk workspace. Manage sharing in Agents.",
    methods = {
        attach = {args = {key = "string", id = "string"}, run = attach},
        guide = method("guide", {}),
        list_databases = method("list_databases", {}, true),
        list_tables = method("list_tables", {offset = "integer?", limit = "integer?"}, true),
        overview = method("overview", {budget = "integer?"}, true),
        search_schema = method("search_schema", {term = "string", budget = "integer?"}, true),
        describe = method("describe", {name = "string"}, true),
        relations = method("relations", {name = "string"}, true),
        find_join_path = method("find_join_path", {from = "string", to = "string", budget = "integer?"}, true),
        query = read("query"),
        explain = read("explain"),
        current_sql = method("current_sql", {}),
        results = method("results", {}),
        messages = method("messages", {}),
        history = method("history", {}),
        connection = method("connection", {}),
        plan = method("plan", {}),
        selection = method("selection", {}),
        context = method("context", {}),
        draft = method("draft", {sql = "string"}),
        replace = method("replace", {sql = "string", edit_id = "string"}),
    }
}
