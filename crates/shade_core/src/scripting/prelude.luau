local yield = coroutine.yield
local running = coroutine.running
local isyieldable = coroutine.isyieldable

local RESUME_OK = table.freeze({})
local RESUME_FAIL = table.freeze({})

local function finish(tag, ...)
	if tag == RESUME_OK then
		return ...
	end
	if tag == RESUME_FAIL then
		error((...), 0)
	end
	return tag, ...
end

local function suspend(immediate, ...)
	if immediate then
		return ...
	end
	return finish(yield())
end

local function wrapYielding(impl)
	return function(...)
		if not isyieldable() then
			error("attempt to yield from a non-yieldable context", 2)
		end
		return suspend(impl(running(), ...))
	end
end

local function runModule(settle, loader, module)
	settle(module, pcall(loader))
end

local baseTable = table
local basePairs = pairs
local baseIpairs = ipairs
local baseNext = next

local storable = { boolean = true, number = true, string = true }
local backing = setmetatable({}, { __mode = "k" })
local proxies = setmetatable({}, { __mode = "k" })
local removed = setmetatable({}, { __mode = "k" })
local root = {}
local proxyMeta = { __shadebacking = backing }
local exposeNodes = setmetatable({}, { __mode = "k" })
local exposeMeta = { __shadebacking = backing }
local MAX_EXPOSE_DEPTH = 32

local function memoryError(message, level)
	error(`MemoryService: {message}`, level + 1)
end

local function checkKey(key, path, level)
	local kind = type(key)
	if kind ~= "string" and kind ~= "number" then
		memoryError(`keys must be strings or numbers, {path} has a {typeof(key)} key`, level + 1)
	end
	if kind == "number" and key ~= key then
		memoryError(`{path} has a NaN key`, level + 1)
	end
end

local function check(value, path, seen, level)
	local kind = type(value)
	if kind == "nil" or storable[kind] then
		return
	end
	if kind ~= "table" then
		memoryError(`only booleans, numbers, strings and tables of them can be stored, {path} is a {typeof(value)}`, level + 1)
	end
	local source = backing[value]
	if source == nil then
		if getmetatable(value) ~= nil then
			memoryError(`{path} has a metatable and cannot be stored`, level + 1)
		end
		source = value
	end
	if seen[source] then
		memoryError(`{path} contains a reference cycle`, level + 1)
	end
	seen[source] = true
	for key, item in basePairs(source) do
		checkKey(key, path, level + 1)
		check(item, `{path}.{tostring(key)}`, seen, level + 1)
	end
	seen[source] = nil
end

local function copy(value)
	if type(value) ~= "table" then
		return value
	end
	local source = backing[value] or value
	local result = {}
	for key, item in basePairs(source) do
		result[key] = copy(item)
	end
	return result
end

local function wrap(data)
	local existing = proxies[data]
	if existing then
		return existing
	end
	local proxy = baseTable.freeze(setmetatable({}, proxyMeta))
	backing[proxy] = data
	proxies[data] = proxy
	return proxy
end

local function outward(value)
	if type(value) == "table" then
		return wrap(value)
	end
	return value
end

local function joinPath(prefix, key)
	if prefix == "" then
		return tostring(key)
	end
	return `{prefix}/{tostring(key)}`
end

local function exposeWrap(node, path, data)
	local existing = node.cache[path]
	if existing ~= nil and backing[existing] == data then
		return existing
	end
	local proxy = baseTable.freeze(setmetatable({}, exposeMeta))
	backing[proxy] = data
	exposeNodes[proxy] = { root = node, path = path }
	node.cache[path] = proxy
	return proxy
end

local function exposeOutward(node, key, value)
	if type(value) == "table" and getmetatable(value) == nil then
		return exposeWrap(node.root, joinPath(node.path, key), value)
	end
	return value
end

local function exposeUnwrap(value)
	if type(value) == "table" and exposeNodes[value] ~= nil then
		return backing[value]
	end
	return value
end

local function exposeFlatten(value, prefix, out, depth, seen)
	local data = exposeUnwrap(value)
	if type(data) == "table" and getmetatable(data) == nil and depth < MAX_EXPOSE_DEPTH and not seen[data] then
		seen[data] = true
		for key, item in basePairs(data) do
			exposeFlatten(item, joinPath(prefix, key), out, depth + 1, seen)
		end
		seen[data] = nil
	elseif prefix ~= "" then
		out[prefix] = value
	end
end

local function equal(a, b)
	return a == b
end

local function same(a, b)
	if rawequal(a, b) then
		return true
	end
	if type(a) ~= "userdata" or typeof(a) ~= typeof(b) then
		return false
	end
	local ok, result = pcall(equal, a, b)
	return ok and result
end

local function exposeDiff(root, before, after)
	for path, value in basePairs(after) do
		if not same(before[path], value) then
			root.notify(path)
		end
	end
	for path in basePairs(before) do
		if after[path] == nil then
			root.notify(path)
		end
	end
end

local function exposeGuard(node)
	local guard = node.root.guard
	if guard ~= nil then
		guard()
	end
end

local function exposeMutate(proxy, operation, ...)
	local node = exposeNodes[proxy]
	exposeGuard(node)
	local data = backing[proxy]
	local before, after = {}, {}
	exposeFlatten(data, node.path, before, 0, {})
	local results = baseTable.pack(operation(data, ...))
	exposeFlatten(data, node.path, after, 0, {})
	exposeDiff(node.root, before, after)
	return baseTable.unpack(results, 1, results.n)
end

local function outwardFrom(proxy, key, value)
	local node = exposeNodes[proxy]
	if node ~= nil then
		return exposeOutward(node, key, value)
	end
	return outward(value)
end

exposeMeta.__index = function(proxy, key)
	return exposeOutward(exposeNodes[proxy], key, backing[proxy][key])
end
exposeMeta.__newindex = function(proxy, key, value)
	local kind = type(key)
	if kind ~= "string" and kind ~= "number" then
		error(`Expose keys must be strings or numbers, not {typeof(key)}`, 2)
	end
	local node = exposeNodes[proxy]
	exposeGuard(node)
	local data = backing[proxy]
	local path = joinPath(node.path, key)
	local stored = exposeUnwrap(value)
	local before, after = {}, {}
	exposeFlatten(data[key], path, before, 0, {})
	data[key] = stored
	exposeFlatten(stored, path, after, 0, {})
	exposeDiff(node.root, before, after)
end
exposeMeta.__len = function(proxy)
	return #backing[proxy]
end
exposeMeta.__iter = function(proxy)
	local data = backing[proxy]
	local node = exposeNodes[proxy]
	local key = nil
	return function()
		local value
		key, value = baseNext(data, key)
		return key, exposeOutward(node, key, value)
	end
end

local function writable(proxy, level)
	local data = backing[proxy]
	if removed[data] then
		memoryError("this table was removed with RemoveTable", level + 1)
	end
	return data
end

local function store(proxy, key, value, level)
	local data = writable(proxy, level + 1)
	checkKey(key, tostring(key), level + 1)
	check(value, tostring(key), {}, level + 1)
	data[key] = copy(value)
end

proxyMeta.__index = function(proxy, key)
	return outward(backing[proxy][key])
end
proxyMeta.__newindex = function(proxy, key, value)
	store(proxy, key, value, 2)
end
proxyMeta.__len = function(proxy)
	return #backing[proxy]
end
proxyMeta.__iter = function(proxy)
	local data = backing[proxy]
	local key = nil
	return function()
		local value
		key, value = baseNext(data, key)
		return key, outward(value)
	end
end
proxyMeta.__tostring = function()
	return "MemoryTable"
end

local function proxyNext(proxy, key)
	local data = backing[proxy]
	if data == nil then
		return baseNext(proxy, key)
	end
	local nextKey, value = baseNext(data, key)
	return nextKey, outwardFrom(proxy, nextKey, value)
end

local function memoryPairs(value)
	if backing[value] ~= nil then
		local key = nil
		return function()
			local item
			key, item = proxyNext(value, key)
			return key, item
		end
	end
	return basePairs(value)
end

local function memoryIpairs(value)
	local data = backing[value]
	if data == nil then
		return baseIpairs(value)
	end
	local index = 0
	return function()
		index += 1
		local item = data[index]
		if item == nil then
			return nil
		end
		return index, outwardFrom(value, index, item)
	end
end

local tableLibrary = baseTable.clone(baseTable)

tableLibrary.insert = function(target, ...)
	local data = backing[target]
	if data == nil then
		return baseTable.insert(target, ...)
	end
	if exposeNodes[target] ~= nil then
		if select("#", ...) == 1 then
			exposeMutate(target, baseTable.insert, exposeUnwrap((...)))
		else
			local position, value = ...
			exposeMutate(target, baseTable.insert, position, exposeUnwrap(value))
		end
		return
	end
	writable(target, 2)
	local count = select("#", ...)
	if count == 1 then
		local value = ...
		check(value, `[{#data + 1}]`, {}, 2)
		baseTable.insert(data, copy(value))
	else
		local position, value = ...
		check(value, `[{position}]`, {}, 2)
		baseTable.insert(data, position, copy(value))
	end
	return
end

tableLibrary.remove = function(target, position)
	local data = backing[target]
	if data == nil then
		if position == nil then
			return baseTable.remove(target)
		end
		return baseTable.remove(target, position)
	end
	if exposeNodes[target] ~= nil then
		return exposeMutate(target, baseTable.remove, position)
	end
	writable(target, 2)
	local value = if position == nil then baseTable.remove(data) else baseTable.remove(data, position)
	return copy(value)
end

tableLibrary.clear = function(target)
	local data = backing[target]
	if data == nil then
		return baseTable.clear(target)
	end
	if exposeNodes[target] ~= nil then
		exposeMutate(target, baseTable.clear)
		return
	end
	baseTable.clear(writable(target, 2))
	return
end

tableLibrary.sort = function(target, comparator)
	local data = backing[target]
	if data == nil then
		return baseTable.sort(target, comparator)
	end
	if exposeNodes[target] ~= nil then
		exposeMutate(target, baseTable.sort, comparator)
		return
	end
	writable(target, 2)
	if comparator == nil then
		return baseTable.sort(data)
	end
	baseTable.sort(data, function(a, b)
		return comparator(outward(a), outward(b))
	end)
	return
end

tableLibrary.concat = function(target, ...)
	return baseTable.concat(backing[target] or target, ...)
end

tableLibrary.find = function(target, needle, init)
	return baseTable.find(backing[target] or target, needle, init)
end

tableLibrary.unpack = function(target, first, last)
	local data = backing[target]
	if data == nil then
		return baseTable.unpack(target, first, last)
	end
	local values = {}
	for index = first or 1, last or #data do
		values[index - (first or 1) + 1] = outwardFrom(target, index, data[index])
	end
	return baseTable.unpack(values, 1, (last or #data) - (first or 1) + 1)
end

tableLibrary.clone = function(target)
	if exposeNodes[target] ~= nil then
		return baseTable.clone(backing[target])
	end
	if backing[target] ~= nil then
		return copy(target)
	end
	return baseTable.clone(target)
end

tableLibrary.getn = function(target)
	return #(backing[target] or target)
end

tableLibrary.maxn = function(target)
	return baseTable.maxn(backing[target] or target)
end

baseTable.freeze(tableLibrary)

local function tableName(name)
	if type(name) ~= "string" or name == "" then
		memoryError("table names must be non-empty strings", 3)
	end
	return name
end

local function size(value)
	local kind = type(value)
	if kind == "string" then
		return 16 + #value
	elseif kind == "table" then
		local total = 40
		for key, item in basePairs(value) do
			total += size(key) + size(item)
		end
		return total
	end
	return 16
end

local memory = {}

function memory.attach(saved)
	root = saved
end

memory.methods = {
	GetTable = function(_, name)
		name = tableName(name)
		local data = root[name]
		if data == nil then
			data = {}
			root[name] = data
		end
		return wrap(data)
	end,
	HasTable = function(_, name)
		return root[tableName(name)] ~= nil
	end,
	GetTableNames = function()
		local names = {}
		for name in basePairs(root) do
			baseTable.insert(names, name)
		end
		baseTable.sort(names)
		return names
	end,
	SetTable = function(_, name, contents)
		name = tableName(name)
		if type(contents) ~= "table" then
			memoryError(`SetTable expects a table, got {typeof(contents)}`, 2)
		end
		check(contents, name, {}, 2)
		local data = root[name]
		if data == nil or removed[data] then
			data = {}
			root[name] = data
		end
		local fresh = copy(contents)
		baseTable.clear(data)
		for key, item in basePairs(fresh) do
			data[key] = item
		end
		return wrap(data)
	end,
	ClearTable = function(_, name)
		local data = root[tableName(name)]
		if data ~= nil then
			baseTable.clear(data)
		end
	end,
	RemoveTable = function(_, name)
		name = tableName(name)
		local data = root[name]
		if data == nil then
			return false
		end
		root[name] = nil
		removed[data] = true
		baseTable.clear(data)
		return true
	end,
	CloneTable = function(_, name)
		local data = root[tableName(name)]
		if data == nil then
			return nil
		end
		return copy(data)
	end,
	GetCount = function(_, name)
		local data = root[tableName(name)]
		local count = 0
		if data ~= nil then
			for _ in basePairs(data) do
				count += 1
			end
		end
		return count
	end,
	Increment = function(self, name, key, delta)
		local proxy = self:GetTable(name)
		local data = backing[proxy]
		local current = data[key]
		if current ~= nil and type(current) ~= "number" then
			memoryError(`{name}.{tostring(key)} is a {typeof(current)}, not a number`, 2)
		end
		local amount = delta or 1
		if type(amount) ~= "number" then
			memoryError(`Increment delta must be a number`, 2)
		end
		store(proxy, key, (current or 0) + amount, 2)
		return data[key]
	end,
	Update = function(self, name, key, transform)
		local proxy = self:GetTable(name)
		local data = backing[proxy]
		local result = transform(copy(data[key]))
		store(proxy, key, result, 2)
		return outward(data[key])
	end,
	IsStorable = function(_, value)
		local ok, message = pcall(check, value, "value", {}, 1)
		if ok then
			return true, nil
		end
		return false, message
	end,
	GetMemoryUsage = function(_, name)
		if name ~= nil then
			local data = root[tableName(name)]
			return if data == nil then 0 else size(data)
		end
		return size(root)
	end,
}

local expose = {}

function expose.wrap(data, notify, guard)
	local root = { notify = notify, guard = guard, cache = setmetatable({}, { __mode = "v" }) }
	return exposeWrap(root, "", data)
end

expose.data = exposeUnwrap

local function pathKey(target, part)
	local index = tonumber(part)
	if index ~= nil and target[part] == nil then
		return index
	end
	return part
end

function expose.set(target, path, value)
	local parts = string.split(path, "/")
	local current = target
	for index = 1, #parts - 1 do
		local key = pathKey(current, parts[index])
		local inner = current[key]
		if type(inner) ~= "table" then
			current[key] = {}
			inner = current[key]
		end
		current = inner
	end
	current[pathKey(current, parts[#parts])] = value
end

function expose.methods(access)
	local function get(self, ...)
		local getter = access(self, "Getter")
		if getter == nil then
			error(`{self:GetFullName()} has no getter; its script binds one with script:BindGetter(function(...) end)`, 2)
		end
		return getter(...)
	end
	local function set(self, ...)
		local setter = access(self, "Setter")
		if setter == nil then
			error(`{self:GetFullName()} has no setter; its script binds one with script:BindSetter(function(...) end)`, 2)
		end
		return setter(...)
	end
	return get, set
end

return {
	wrapYielding = wrapYielding,
	runModule = runModule,
	resumeOk = RESUME_OK,
	resumeFail = RESUME_FAIL,
	memory = memory,
	expose = expose,
	globals = {
		table = tableLibrary,
		pairs = memoryPairs,
		ipairs = memoryIpairs,
		next = proxyNext,
	},
}
