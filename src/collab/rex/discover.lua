-- Only process metadata from local terminals in this Rex session. Never
-- return argv, working directories, environment, scrollback or selections.
local blocks = assert(rex.session.list_blocks{}).blocks
local shell = "com.superlogical.terminal.shell"
local host
local windows = {}
for _, b in ipairs(blocks) do
    if b.block_id == rex.args.anchor then
        assert(not host and b.flavor == shell and b.placement == "placed")
        host = b.host_id
    end
end
assert(host and host ~= "")
for _, w in ipairs(assert(rex.session.view{}).windows) do
    windows[w.window_id] = w.label
end
local agents = rex.json.array{}
local occupied, found = false, false
for _, b in ipairs(blocks) do
    if b.label == "radverk" then occupied = true end
    if rex.args.target and b.label == rex.args.label then
        assert(not found and b.block_id == rex.args.target and b.host_id == host
               and b.flavor == "dev.radverk.share")
        found = true
    end
    if b.host_id == host and b.block_id ~= rex.args.anchor and
       b.flavor == shell and b.placement == "placed" then
        local block = rex.block(b.block_id)
        local proc = block and block:process{}
        local fg = proc and proc.foreground
        if fg and fg.path and fg.pid then
            table.insert(agents, {block=b.block_id, window=windows[b.window_id] or "",
                                  label=b.label or "", path=fg.path, pid=fg.pid})
        end
    end
end
assert(not rex.args.target or found)
return {agents=agents, occupied=occupied}
