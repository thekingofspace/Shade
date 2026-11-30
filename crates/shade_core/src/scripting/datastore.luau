local primitives = ...
local cache = {}

local function info(raw)
	if raw == nil then
		return nil
	end
	local userIds = raw.userIds or {}
	local metadata = raw.metadata or {}
	return table.freeze({
		Version = tostring(raw.version),
		CreatedTime = raw.created,
		UpdatedTime = raw.updated,
		GetUserIds = function()
			return table.clone(userIds)
		end,
		GetMetadata = function()
			return table.clone(metadata)
		end,
	})
end

local function pages(fetch)
	local items, cursor = fetch(nil)
	local object = { IsFinished = cursor == nil }
	function object:GetCurrentPage()
		return items
	end
	function object:AdvanceToNextPageAsync()
		if cursor == nil then
			error("there are no more pages", 2)
		end
		items, cursor = fetch(cursor)
		self.IsFinished = cursor == nil
	end
	return object
end

local function metadataOf(options)
	if type(options) == "table" then
		return options.Metadata or options.metadata
	end
	return nil
end

local function ascendingOf(direction)
	return direction ~= nil and string.find(tostring(direction), "Ascending", 1, true) ~= nil
end

local function newStore(kind, name, scope)
	local store = { Name = name, Scope = scope }

	function store:GetAsync(key)
		local value, raw = primitives.get(kind, name, scope, key)
		return value, info(raw)
	end

	function store:SetAsync(key, value, userIds, options)
		local raw = primitives.set(kind, name, scope, key, value, userIds, metadataOf(options))
		return tostring(raw.version)
	end

	function store:UpdateAsync(key, transform)
		if type(transform) ~= "function" then
			error("UpdateAsync needs a transform function", 2)
		end
		for _ = 1, 32 do
			local value, raw = primitives.get(kind, name, scope, key)
			local newValue, userIds, metadata = transform(value, info(raw))
			if newValue == nil then
				return nil, nil
			end
			local version = if raw then raw.version else 0
			local saved, savedRaw = primitives.swap(
				kind,
				name,
				scope,
				key,
				newValue,
				version,
				userIds or (raw and raw.userIds),
				metadata or (raw and raw.metadata)
			)
			if saved then
				return newValue, info(savedRaw)
			end
		end
		error("UpdateAsync gave up because the key kept changing", 2)
	end

	function store:IncrementAsync(key, delta, userIds)
		local value = primitives.increment(kind, name, scope, key, delta or 1, userIds)
		return value
	end

	function store:RemoveAsync(key)
		local value, raw = primitives.remove(kind, name, scope, key)
		return value, info(raw)
	end

	function store:ListKeysAsync(prefix, pageSize, cursor)
		return pages(function(next)
			local keys, following = primitives.listKeys(kind, name, scope, prefix or "", next or cursor or 0, pageSize or 50)
			local items = table.create(#keys)
			for index, key in keys do
				items[index] = table.freeze({ KeyName = key })
			end
			return items, following
		end)
	end

	function store:ListVersionsAsync(key, sortDirection, minDate, maxDate, pageSize)
		local all = primitives.versions(kind, name, scope, key)
		local filtered = {}
		for _, entry in all do
			if (minDate == nil or entry.updated >= minDate) and (maxDate == nil or entry.updated <= maxDate) then
				table.insert(filtered, table.freeze({ Version = tostring(entry.version), CreatedTime = entry.updated, IsDeleted = entry.deleted }))
			end
		end
		if not ascendingOf(sortDirection) then
			local reversed = table.create(#filtered)
			for index = #filtered, 1, -1 do
				table.insert(reversed, filtered[index])
			end
			filtered = reversed
		end
		local size = math.max(1, pageSize or 50)
		return pages(function(next)
			local start = next or 1
			local items = {}
			for index = start, math.min(#filtered, start + size - 1) do
				table.insert(items, filtered[index])
			end
			local following = if start + size <= #filtered then start + size else nil
			return items, following
		end)
	end

	function store:GetVersionAsync(key, version)
		local value, raw = primitives.version(kind, name, scope, key, tonumber(version))
		return value, info(raw)
	end

	function store:RemoveVersionAsync(key, version)
		primitives.removeVersion(kind, name, scope, key, tonumber(version))
	end

	if kind == "ordered" then
		function store:GetSortedAsync(ascending, pageSize, minValue, maxValue)
			return pages(function(next)
				return primitives.sorted(name, scope, ascending == true, pageSize or 50, minValue, maxValue, next or 0)
			end)
		end
	end

	return table.freeze(store)
end

local function storeFor(kind, name, scope)
	if type(name) ~= "string" then
		error("DataStore name must be a string", 3)
	end
	scope = scope or "global"
	if type(scope) ~= "string" then
		error("Scope must be a string", 3)
	end
	local id = kind .. "\0" .. name .. "\0" .. scope
	local store = cache[id]
	if store == nil then
		store = newStore(kind, name, scope)
		cache[id] = store
	end
	return store
end

return {
	GetDataStore = function(_, name, scope)
		return storeFor("global", name, scope)
	end,
	GetGlobalDataStore = function()
		return storeFor("global", "__global", "global")
	end,
	GetOrderedDataStore = function(_, name, scope)
		return storeFor("ordered", name, scope)
	end,
	ListDataStoresAsync = function(_, prefix, pageSize, cursor)
		return pages(function(next)
			local names, following = primitives.listStores(prefix or "", next or cursor or 0, pageSize or 50)
			local items = table.create(#names)
			for index, storeName in names do
				items[index] = table.freeze({ DataStoreName = storeName })
			end
			return items, following
		end)
	end,
	GetRequestBudgetForRequestType = function()
		return 1e9
	end,
}
