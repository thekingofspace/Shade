local tables = {}
local parents = {}
local dispatchers = {}

local DELIVERED = { "Changed", "ChildAdded", "ChildRemoved", "AncestryChanged", "AttributeChanged", "Destroying", "TagAdded", "TagRemoved" }

local module = {}

function module.set(name, parent, tbl)
	tables[name] = tbl
	parents[name] = parent
end

function module.remove(name)
	tables[name] = nil
	parents[name] = nil
	dispatchers[name] = nil
end

local function find(name, key)
	local current = name
	local depth = 0
	while current ~= nil and depth < 256 do
		local tbl = tables[current]
		if tbl ~= nil then
			local found = rawget(tbl, key)
			if type(found) == "function" then
				return found
			end
		end
		current = parents[current]
		depth += 1
	end
	return nil
end
module.find = find

function module.method(className, key, missing)
	local byClass = dispatchers[className]
	if byClass == nil then
		byClass = {}
		dispatchers[className] = byClass
	end
	local existing = byClass[key]
	if existing ~= nil then
		return existing
	end
	local function dispatch(self, ...)
		local implementation = find(className, key)
		if implementation == nil then
			error(missing, 2)
		end
		return implementation(self, ...)
	end
	byClass[key] = dispatch
	return dispatch
end

function module.construct(className, instance)
	local chain = {}
	local current = className
	while current ~= nil and #chain < 256 do
		table.insert(chain, 1, current)
		current = parents[current]
	end
	for _, name in chain do
		local tbl = tables[name]
		local constructed = if tbl ~= nil then rawget(tbl, "Constructed") else nil
		if type(constructed) == "function" then
			constructed(instance)
		end
	end
end

function module.boot(chunk, tbl)
	chunk()
	local registered = rawget(tbl, "Registered")
	if type(registered) == "function" then
		registered()
	end
end

function module.hasHooks(className)
	for _, hook in DELIVERED do
		if find(className, hook) ~= nil then
			return true
		end
	end
	return false
end

function module.hook(self, hook, ...)
	local implementation = find(self.ClassName, hook)
	if implementation ~= nil then
		implementation(self, ...)
	end
end

return module
