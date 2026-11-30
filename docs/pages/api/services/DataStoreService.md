# DataStoreService

DataStoreService saves key-value data to disk so it survives restarts. Its API follows Roblox's DataStore API. It exists on the client and on the server.

Each process writes to its own folder: `<project>/.shade/datastore` in Studio, and `<project or game folder>/datastore` in the player and the server. Data is not shared over the network. To keep one copy of player data, save it on the server.

For many records that you search instead of looking up by key (every player, tickets, leaderboards), use [`GetDataSection`](#datasection): Mongo-style documents and queries.

Every method that ends in `Async` yields the calling script while the disk is read or written on a background thread. Errors (bad keys, values that can't be saved, disk errors) are raised as Luau errors, so wrap calls in `pcall` when a failure should not stop the script.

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

## Methods

### GetDataStore

```lua
DataStoreService:GetDataStore(name: string, scope: string?): DataStore
```

Returns the [DataStore](#datastore) with this name and scope. The scope defaults to `"global"`. Calling it again with the same name and scope returns the same object.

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

Returns the [OrderedDataStore](#ordereddatastore) with this name and scope. Its values must be whole numbers, and it can list keys sorted by value.

```lua
local DataStoreService = game:GetService("DataStoreService")
local highScores = DataStoreService:GetOrderedDataStore("HighScores")
```

### ListDataStoresAsync

```lua
DataStoreService:ListDataStoresAsync(prefix: string?, pageSize: number?, cursor: number?): DataStorePages<{ DataStoreName: string }>
```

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

### GetDataSection

```lua
DataStoreService:GetDataSection(name: string, scope: string?): DataSection
```

Returns a query-based collection of documents. See [DataSection](#datasection).

### GetRequestBudgetForRequestType

```lua
DataStoreService:GetRequestBudgetForRequestType(requestType: any): number
```

Returns how many requests are left in the budget. Shade has no request limits, so this always returns `1e9`. It exists so code written for Roblox keeps working.

```lua
local DataStoreService = game:GetService("DataStoreService")
print(DataStoreService:GetRequestBudgetForRequestType("GetAsync"))
```

## DataStore

A named group of keys. Get one from `GetDataStore` or `GetGlobalDataStore`.

| Name | Type | Description |
| --- | --- | --- |
| Name | string | The store's name. |
| Scope | string | The store's scope. |

### GetAsync

```lua
DataStore:GetAsync(key: string): (any, DataStoreKeyInfo?)
```

Returns the saved value and its [DataStoreKeyInfo](#datastorekeyinfo). Returns `nil, nil` when the key has no value or was removed.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")

local data, info = store:GetAsync("player_42")
if data then
	print("coins:", data.Coins, "version:", info.Version)
end
```

### SetAsync

```lua
DataStore:SetAsync(key: string, value: any, userIds: { number }?, options: DataStoreSetOptions?): string
```

Saves `value` under `key` and returns the new version as a string. `userIds` is a list of whole numbers kept with the value. `options.Metadata` is a table kept with the value. Both replace what was stored before, so leaving them out clears them.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")

local version = store:SetAsync("player_42", { Coins = 100, Level = 3 }, { 42 }, { Metadata = { Reason = "levelup" } })
print("saved version", version)
```

### UpdateAsync

```lua
DataStore:UpdateAsync(key: string, transform: (any, DataStoreKeyInfo?) -> (any, { number }?, { [string]: any }?)): (any, DataStoreKeyInfo?)
```

Reads the current value, calls `transform(value, keyInfo)`, and saves what it returns. `transform` can also return new user ids and metadata; when it does not, the old ones are kept. If the key changed between the read and the write, `transform` runs again with the new value, up to 32 times, then an error is raised. Returning `nil` cancels the update; `UpdateAsync` then returns `nil, nil`. On success it returns the saved value and its key info.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")

local saved = store:UpdateAsync("player_42", function(data)
	data = data or { Coins = 0 }
	data.Coins += 10
	return data
end)
print("coins now", saved.Coins)
```

### IncrementAsync

```lua
DataStore:IncrementAsync(key: string, delta: number?, userIds: { number }?): number
```

Adds `delta` (default 1) to the number stored at `key` and returns the new total. A missing value counts as 0. It raises an error when the stored value is not a number. In an OrderedDataStore, `delta` must be a whole number.

```lua
local DataStoreService = game:GetService("DataStoreService")
local counters = DataStoreService:GetDataStore("Counters")
local visits = counters:IncrementAsync("Visits")
print("visit number", visits)
```

### RemoveAsync

```lua
DataStore:RemoveAsync(key: string): (any, DataStoreKeyInfo?)
```

Removes the value and returns what was stored, with its key info. Returns `nil, nil` if there was nothing. The removal is recorded as a new version, so older versions can still be read with `GetVersionAsync`.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")
local old = store:RemoveAsync("player_42")
print("removed", old ~= nil)
```

### ListKeysAsync

```lua
DataStore:ListKeysAsync(prefix: string?, pageSize: number?, cursor: number?): DataStorePages<{ KeyName: string }>
```

Lists the keys that have a value, sorted. `prefix` keeps only keys that start with it. `cursor` is the index to start from.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")

local pages = store:ListKeysAsync("player_", 20)
for _, entry in pages:GetCurrentPage() do
	print(entry.KeyName)
end
```

### ListVersionsAsync

```lua
DataStore:ListVersionsAsync(key: string, sortDirection: any?, minDate: number?, maxDate: number?, pageSize: number?): DataStorePages<{ Version: string, CreatedTime: number, IsDeleted: boolean }>
```

Lists the stored versions of a key. Newest come first unless `sortDirection` is a value whose text contains `Ascending` (such as the string `"Ascending"`). `minDate` and `maxDate` are Unix times in milliseconds and keep only versions written in that range. `pageSize` defaults to 50. Each entry's `CreatedTime` is when that version was written, and `IsDeleted` marks a removal.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")

local pages = store:ListVersionsAsync("player_42", "Ascending")
for _, entry in pages:GetCurrentPage() do
	print(entry.Version, entry.CreatedTime, entry.IsDeleted)
end
```

### GetVersionAsync

```lua
DataStore:GetVersionAsync(key: string, version: string): (any, DataStoreKeyInfo?)
```

Returns the value of one version and its key info, or `nil, nil` if that version is not kept. The key info's times are the time that version was written.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")
local before = store:GetVersionAsync("player_42", "3")
```

### RemoveVersionAsync

```lua
DataStore:RemoveVersionAsync(key: string, version: string): ()
```

Deletes an old version. The current version cannot be removed this way; use `RemoveAsync`.

```lua
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("PlayerData")
store:RemoveVersionAsync("player_42", "1")
```

## OrderedDataStore

A DataStore whose values are whole numbers. It has every DataStore method, plus `GetSortedAsync`. Saving a value that is not a whole number raises an error.

### GetSortedAsync

```lua
OrderedDataStore:GetSortedAsync(ascending: boolean, pageSize: number, minValue: number?, maxValue: number?): DataStorePages<{ key: string, value: number }>
```

Lists keys sorted by value. `ascending` true puts the smallest first. `minValue` and `maxValue` keep only values in that range. Keys with equal values are ordered by key. Note that the entry fields are lowercase: `key` and `value`.

```lua
local DataStoreService = game:GetService("DataStoreService")
local highScores = DataStoreService:GetOrderedDataStore("HighScores")

highScores:SetAsync("Ana", 420)
highScores:SetAsync("Ben", 380)

local top = highScores:GetSortedAsync(false, 10)
for rank, entry in top:GetCurrentPage() do
	print(rank, entry.key, entry.value)
end
```

## DataStoreKeyInfo

Information about a saved value, returned next to it. It is read-only.

| Name | Type | Description |
| --- | --- | --- |
| Version | string | The version number, as a string. It goes up by one on every write and removal. |
| CreatedTime | number | When the key was first written, in Unix milliseconds. Writing after a removal starts a new created time. |
| UpdatedTime | number | When the key was last written, in Unix milliseconds. |

### GetUserIds

```lua
DataStoreKeyInfo:GetUserIds(): { number }
```

Returns a copy of the user ids saved with the value.

```lua
local store = game:GetService("DataStoreService"):GetDataStore("PlayerData")
local data, info = store:GetAsync("player_42")
if info then
	print(table.concat(info:GetUserIds(), ", "))
end
```

### GetMetadata

```lua
DataStoreKeyInfo:GetMetadata(): { [string]: any }
```

Returns a copy of the metadata saved with the value.

```lua
local store = game:GetService("DataStoreService"):GetDataStore("PlayerData")
local data, info = store:GetAsync("player_42")
if info then
	print(info:GetMetadata().Reason)
end
```

## DataStorePages

A paged list returned by the listing methods.

| Name | Type | Description |
| --- | --- | --- |
| IsFinished | boolean | True when the current page is the last one. |

### GetCurrentPage

```lua
DataStorePages:GetCurrentPage(): { T }
```

Returns the entries on the current page.

```lua
local store = game:GetService("DataStoreService"):GetDataStore("PlayerData")
local pages = store:ListKeysAsync()
print(#pages:GetCurrentPage(), "keys on the first page")
```

### AdvanceToNextPageAsync

```lua
DataStorePages:AdvanceToNextPageAsync(): ()
```

Loads the next page. It raises an error when there are no more pages, so check `IsFinished` first.

```lua
local store = game:GetService("DataStoreService"):GetDataStore("PlayerData")
local pages = store:ListKeysAsync()
while not pages.IsFinished do
	pages:AdvanceToNextPageAsync()
	print(#pages:GetCurrentPage())
end
```

## DataStoreSetOptions

The optional last argument of `SetAsync`.

| Name | Type | Description |
| --- | --- | --- |
| Metadata | { [string]: any }? | A table saved with the value and returned by `GetMetadata`. |

## DataSection

A DataSection is a saved collection of documents that you work with through queries, like a MongoDB collection. Unlike a [DataStore](#datastore), it has no keys: you find, change and delete documents by describing them ("players above level 10 who aren't banned"). It suits servers that keep a lot of records, such as every player who ever joined, matchmaking tickets, or a leaderboard.

```lua
local DataStoreService = game:GetService("DataStoreService")
local players = DataStoreService:GetDataSection("Players")

players:CreateIndexAsync("userId", { Unique = true })
players:InsertAsync({ userId = 42, name = "Ann", level = 1, inventory = {} })

players:UpdateOneAsync({ userId = 42 }, {
	level = DataQuery.Inc(1),
	inventory = DataQuery.Push("Sword"),
})

local veterans = players:FindAsync({ level = DataQuery.Gte(10), banned = DataQuery.NoValue }, { Sort = "-level", Limit = 10 })
```

### Getting a section

```lua
DataStoreService:GetDataSection(name: string, scope: string?): DataSection
```

Returns the section named `name` in `scope` (default `"global"`). Names and scopes are 1 to 50 characters. The call does not touch the disk; the section is loaded the first time one of its methods runs.

Sections live next to the DataStores: `<project>/.shade/datastore/sections/` in Studio, and `datastore/sections/` next to the player or server. Each process has its own data, so keep shared records on the server.

### Documents

A document is a table with string keys. Values can be booleans, finite numbers, strings, and tables of those (arrays or string-keyed tables), nested up to 64 levels. A document can be at most 4 MB once encoded as JSON.

Every document has an `_id`. `InsertAsync` makes one (a string that sorts by insertion time) unless you set `_id` yourself to a string or number. `_id` is unique and can't be changed.

Field names in filters, updates, `Sort` and `Fields` can be dotted paths into nested tables: `"stats.kills"` or `"inventory.1"` (array positions start at 0 in paths, like MongoDB).

### Filters

A filter is a table of fields. Every field must match (AND). An empty table or `nil` matches every document.

- A plain value matches by equality: `{ name = "Ann" }`. When the field holds an array, the filter also matches if any item equals the value: `{ inventory = "Sword" }`.
- A table value must equal the whole field: `{ position = { x = 1, y = 2 } }`.
- A [DataQuery](#dataquery) operator tests the field: `{ level = DataQuery.Gt(10) }`.
- `DataQuery.NoValue` matches documents that don't have the field.

Combine whole filters with `DataQuery.Or`, `DataQuery.And`, `DataQuery.Nor` and `DataQuery.Not`:

```lua
players:FindAsync(DataQuery.Or({ level = DataQuery.Lt(5) }, { banned = true }))
```

The same operators also combine conditions on one field:

```lua
players:FindAsync({ level = DataQuery.Or(DataQuery.Lt(5), DataQuery.Gt(50)) })
```

Comparisons only match values of the same kind: `DataQuery.Gt(10)` matches numbers above 10 and never strings.

### Updates

An update is a table of fields to change. A plain value sets the field (replacing a nested table entirely). Operators change it in place:

| In an update | Effect |
| --- | --- |
| a value | Sets the field. |
| `DataQuery.NoValue` | Removes the field. |
| `DataQuery.Inc(n)` | Adds `n` (default 1). A missing field counts as 0. |
| `DataQuery.Mul(n)` | Multiplies. A missing field becomes 0. |
| `DataQuery.Min(v)` / `DataQuery.Max(v)` | Sets the field to `v` if `v` is lower / higher, or if the field is missing. |
| `DataQuery.Push(...)` | Appends the values to an array, creating it if missing. |
| `DataQuery.AddToSet(...)` | Appends the values that aren't already in the array. |
| `DataQuery.Pull(condition)` | Removes array items that match a value or an operator, such as `DataQuery.Pull(DataQuery.Lt(0))`. |
| `DataQuery.PopFirst` / `DataQuery.PopLast` | Removes the first / last array item. |

Use dotted names to change something inside a nested table without replacing it: `{ ["stats.kills"] = DataQuery.Inc(1) }`.

Each method call is atomic: the documents it changes are updated together, and no other call sees them half done. `FindOneAndUpdateAsync` reads and changes a document in one step, so two servers' scripts can't claim the same document.

### Options

Find and update methods take an optional options table:

| Option | Used by | Description |
| --- | --- | --- |
| `Sort` | finds, FindOneAnd… | A field name, or an array of them. Prefix with `-` for descending: `{ "-level", "name" }`. Without it, documents come back in insertion order. |
| `Limit` | FindAsync | The most documents to return. |
| `Skip` | FindAsync | How many matching documents to skip first, for pages. |
| `Fields` | finds, FindOneAnd… | Fields to return, such as `{ "name", "level" }`. `_id` is included unless you add `"-_id"`. A list of only `-` fields returns everything except those. |
| `Upsert` | updates, ReplaceOneAsync, FindOneAndUpdateAsync | When nothing matches, insert a new document built from the filter's plain equality fields plus the update. |
| `ReturnNew` | FindOneAndUpdateAsync | Return the document after the change (default `true`) or before it. |

### Methods

All methods yield while the background thread works and raise Luau errors on bad input, disk errors or unique index conflicts.

| Method | Returns |
| --- | --- |
| `InsertAsync(document)` | The new `_id`. |
| `InsertManyAsync({ documents })` | The new `_id`s, in order. If any document fails (duplicate `_id` or unique field), none are inserted. |
| `FindAsync(filter?, options?)` | An array of matching documents. |
| `FindOneAsync(filter?, options?)` | The first matching document, or `nil`. |
| `CountAsync(filter?)` | How many documents match. |
| `DistinctAsync(field, filter?)` | The different values of a field among matching documents, sorted. Array fields contribute each item. |
| `UpdateOneAsync(filter, update, options?)` | `{ Matched, Modified, UpsertedId? }` for the first match. |
| `UpdateManyAsync(filter, update, options?)` | The same, for every match. |
| `ReplaceOneAsync(filter, document, options?)` | Replaces the first match's fields with `document` (keeping its `_id`). |
| `DeleteOneAsync(filter)` / `DeleteManyAsync(filter)` | How many documents were deleted. |
| `FindOneAndUpdateAsync(filter, update, options?)` | The changed document (or the old one with `ReturnNew = false`), or `nil`. |
| `FindOneAndDeleteAsync(filter, options?)` | The deleted document, or `nil`. |
| `CreateIndexAsync(field, { Unique = true? }?)` | Indexes a field. Equality filters on it become fast lookups; `Unique` rejects documents that share a value. Saved with the section. |
| `DropIndexAsync(field)` | Whether there was an index. |
| `GetIndexesAsync()` | `{ { Field, Unique } }`. |

`Name` and `Scope` are read-only fields.

### DataQuery

`DataQuery` is a global library of operators for filters and updates.

| Filter operator | Matches when the field… |
| --- | --- |
| `Eq(v)` / `Ne(v)` | equals / doesn't equal `v` |
| `Gt(v)`, `Gte(v)`, `Lt(v)`, `Lte(v)` | is greater / at least / less / at most `v` (same kind of value) |
| `In(...)` / `NotIn(...)` | equals one of / none of the values (pass several values or one array) |
| `Exists(flag?)` | exists (`Exists(false)` is the same as `NoValue`) |
| `NoValue` | is missing |
| `Contains(v)` | is an array that has `v` |
| `ContainsAll(...)` | is an array that has every value |
| `Size(n)` | is an array with `n` items |
| `ElemMatch(filter or operator)` | is an array with an item matching a filter table (for arrays of tables) or an operator |
| `StartsWith(text)`, `EndsWith(text)`, `Includes(text)` | is a string with that start, end or part |
| `Match(pattern, flags?)` | is a string matching a regular expression (Rust regex syntax; flags such as `"i"` for case-insensitive) |
| `Not(condition)` | doesn't match the condition |
| `And(...)`, `Or(...)`, `Nor(...)` | matches all / any / none of the conditions or filters |

The update operators are listed under [Updates](#updates).

### Examples

A matchmaking queue where each server claims one waiting ticket at a time:

```lua
local tickets = DataStoreService:GetDataSection("Tickets")

tickets:InsertAsync({ player = 42, mode = "Duel", status = "waiting", created = os.time() })

local ticket = tickets:FindOneAndUpdateAsync(
	{ mode = "Duel", status = "waiting" },
	{ status = "claimed", server = serverName },
	{ Sort = "created" }
)
```

A paged leaderboard:

```lua
local page = 2
local top = players:FindAsync({}, { Sort = "-score", Skip = (page - 1) * 25, Limit = 25, Fields = { "name", "score" } })
```

### How it is stored

A section is a folder holding one binary log (`documents.shds`) and a lock file. The log is compact: each field name is written once and then referenced by number, whole numbers are stored as variable-length integers, and every record carries a checksum. Typical player documents take about half the space of JSON. The section is read into memory once, so queries never touch the disk; every change is appended to the log before the call returns. When the log grows past about twice the live data it is rewritten without the old versions. If the game stops in the middle of a write, the damaged last record is dropped the next time the section opens. Only one process can have a section open: a second process gets the error "this DataSection is open in another process".
