# DataStoreService

DataStoreService saves key-value data to disk so it survives restarts.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **DataStoreService**
- **Service:** get it with `game:GetService("DataStoreService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

Its API follows Roblox's DataStore API. It exists on the client and on the server.

Each process writes to its own folder: `<project>/.shade/datastore` in Studio, and `<project or game folder>/datastore` in the player and the server. Data is not shared over the network. To keep one copy of player data, save it on the server.

For many records that you search instead of looking up by key (every player, tickets, leaderboards), use [`GetDataSection`](../services/DataStoreService.md#datasection): Mongo-style documents and queries.

Every method that ends in `Async` yields the calling script while the disk is read or written on a background thread. Errors (bad keys, values that can't be saved, disk errors) are raised as Luau errors, so wrap calls in `pcall` when a failure should not stop the script.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on DataStoreService too. They are listed on those pages and not repeated here. DataStoreService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [GetDataStore](#getdatastore)`(name: string, scope: string?): DataStore` | Returns the [DataStore](../services/DataStoreService.md#datastore) with this name and scope. |
| [GetGlobalDataStore](#getglobaldatastore)`(): DataStore` | Returns the default store. |
| [GetOrderedDataStore](#getordereddatastore)`(name: string, scope: string?): OrderedDataStore` | Returns the [OrderedDataStore](../services/DataStoreService.md#ordereddatastore) with this name and scope. |
| [ListDataStoresAsync](#listdatastoresasync)`(prefix: string?, pageSize: number?, cursor: number?): DataStorePages<{ DataStoreName: string }>` | *Yields.* Lists the names of regular data stores (not ordered ones) that have data, sorted by name. |
| [GetRequestBudgetForRequestType](#getrequestbudgetforrequesttype)`(requestType: any): number` | Returns how many requests are left in the budget. |
| [GetDataSection](#getdatasection)`(name: string, scope: string?): DataSection` | Returns a query-based collection of documents. |

### GetDataStore

```lua
DataStoreService:GetDataStore(name: string, scope: string?): DataStore
```

Returns the [DataStore](../services/DataStoreService.md#datastore) with this name and scope. The scope defaults to `"global"`. Calling it again with the same name and scope returns the same object.

```lua
local DataStoreService = game:GetService("DataStoreService")
local playerData = DataStoreService:GetDataStore("PlayerData")
```

### GetGlobalDataStore

```lua
DataStoreService:GetGlobalDataStore(): DataStore
```

Returns the default store. It is a regular DataStore named `"__global"` with the scope `"global"`.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetGlobalDataStore()
store:SetAsync("LastBoot", os.time())
```

### GetOrderedDataStore

```lua
DataStoreService:GetOrderedDataStore(name: string, scope: string?): OrderedDataStore
```

Returns the [OrderedDataStore](../services/DataStoreService.md#ordereddatastore) with this name and scope. Its values must be whole numbers, and it can list keys sorted by value.

```lua
local DataStoreService = game:GetService("DataStoreService")
local highScores = DataStoreService:GetOrderedDataStore("HighScores")
```

### ListDataStoresAsync

```lua
DataStoreService:ListDataStoresAsync(prefix: string?, pageSize: number?, cursor: number?): DataStorePages<{ DataStoreName: string }>
```

*Yields.*

Lists the names of regular data stores (not ordered ones) that have data, sorted by name. `prefix` keeps only names that start with it. `cursor` is the index to start from.

```lua
local DataStoreService = game:GetService("DataStoreService")
local pages = DataStoreService:ListDataStoresAsync()
while true do
	for _, entry in pages:GetCurrentPage() do
		print(entry.DataStoreName)
	end
	if pages.IsFinished then
		break
	end
	pages:AdvanceToNextPageAsync()
end
```

### GetRequestBudgetForRequestType

```lua
DataStoreService:GetRequestBudgetForRequestType(requestType: any): number
```

Returns how many requests are left in the budget. Shade has no request limits, so this always returns `1e9`. It exists so code written for Roblox keeps working.

```lua
local DataStoreService = game:GetService("DataStoreService")
print(DataStoreService:GetRequestBudgetForRequestType("GetAsync"))
```

### GetDataSection

```lua
DataStoreService:GetDataSection(name: string, scope: string?): DataSection
```

Returns a query-based collection of documents. See [DataSection](../services/DataStoreService.md#datasection).

## Limits

| What | Limit |
| --- | --- |
| Store name and scope | 1 to 50 characters |
| Key | 1 to 50 characters |
| Value | 4,000,000 bytes once encoded as JSON |
| Versions kept per key | the current one plus the 10 before it |
| Page size for key, store and sorted listings | 1 to 100 (default 50) |

## Saved values

Values can be `nil`, booleans, finite numbers, strings (valid UTF-8), and tables. A table is saved as an array when it is a sequence `1..n`; otherwise all its keys must be strings. Tables can be nested up to 64 levels. Whole numbers are stored as integers. Instances, vectors and other userdata cannot be saved.

## Example

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")

local saved = store:UpdateAsync("player_42", function(data)
	data = data or { Coins = 0 }
	data.Coins += 10
	return data
end)
print("coins now", saved.Coins)

local data, info = store:GetAsync("player_42")
if data then
	print("coins:", data.Coins, "version:", info.Version)
end
```

## See also

- [DataStoreService guide](../services/DataStoreService.md)
- [DataStore, OrderedDataStore and DataSection](../services/DataStoreService.md#datastore)
