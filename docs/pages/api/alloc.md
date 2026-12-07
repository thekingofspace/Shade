# Alloc buffers

`Alloc` creates a buffer of plain data that lives outside the Luau heap. You index it like a table (`positions[i]`, `player.Health`, `player.Stats.Strength`), but every element has a fixed type and the whole buffer is one block of Rust memory. Luau only holds a small handle to it.

Use it for large amounts of numbers, vectors and colors that a script updates often: particle positions, grids, pathfinding costs, animation samples, per-player stat blocks. The data costs a fixed number of bytes per element (a `Vector3` is 12 bytes instead of a table slot plus a Vector3 object), the garbage collector never has to scan it, and `Dealloc` gives the memory back the moment you are done.

```lua
local positions = Alloc(Enum.Allocation.Vector3, 1000)
positions[1] = Vector3.new(0, 10, 0)
print(positions[1], #positions)
Dealloc(positions)
```

`Alloc` and `Dealloc` are globals in every script runtime: game scripts, server scripts, LoadingService scripts, plugins and the Studio command bar.

## Creating a buffer

| Call | Creates |
| --- | --- |
| `Alloc(kind, count)` | An array of `count` elements of one kind, indexed `1` to `count`. It can be resized. |
| `Alloc(schema)` | One record: a fixed set of named fields, each with its own kind. |
| `Alloc(schema, count)` | An array of `count` records. It can be resized. |
| `Alloc.FromTable(kind, values)` | An array filled from a Luau list (`values` may also be a list of tables when `kind` is a schema). |

`kind` is an item of [Enum.Allocation](enums.md#allocation). Strings are not accepted: `Alloc("Vector3", 10)` errors with `"Vector3" is not an allocation kind; use Enum.Allocation.Vector3`.

New elements start at their kind's default: `0`, `false`, a zero vector, black, or the identity CFrame.

## Kinds

| Item | Stores | Bytes | Default | Value in Luau |
| --- | --- | --- | --- | --- |
| `Enum.Allocation.Number` | 64-bit float, the same as a Luau number | 8 | `0` | `number` |
| `Enum.Allocation.F64` | Same as `Number` | 8 | `0` | `number` |
| `Enum.Allocation.F32` | 32-bit float (about 7 significant digits) | 4 | `0` | `number` |
| `Enum.Allocation.I8` | Whole number from -128 to 127 | 1 | `0` | `number` |
| `Enum.Allocation.I16` | Whole number from -32768 to 32767 | 2 | `0` | `number` |
| `Enum.Allocation.I32` | Whole number from -2147483648 to 2147483647 | 4 | `0` | `number` |
| `Enum.Allocation.U8` | Whole number from 0 to 255 | 1 | `0` | `number` |
| `Enum.Allocation.U16` | Whole number from 0 to 65535 | 2 | `0` | `number` |
| `Enum.Allocation.U32` | Whole number from 0 to 4294967295 | 4 | `0` | `number` |
| `Enum.Allocation.Boolean` | `true` or `false` | 1 | `false` | `boolean` |
| `Enum.Allocation.Vector2` | [Vector2](datatypes.md) | 8 | `Vector2.new(0, 0)` | `Vector2` |
| `Enum.Allocation.Vector3` | [Vector3](datatypes.md) | 12 | `Vector3.new(0, 0, 0)` | `Vector3` |
| `Enum.Allocation.Color3` | [Color3](datatypes.md) | 12 | black | `Color3` |
| `Enum.Allocation.CFrame` | [CFrame](datatypes.md) (position and rotation matrix) | 48 | `CFrame.new()` | `CFrame` |
| `Enum.Allocation.UDim` | [UDim](datatypes.md) | 8 | `UDim.new(0, 0)` | `UDim` |
| `Enum.Allocation.UDim2` | [UDim2](datatypes.md) | 16 | `UDim2.new(0, 0, 0, 0)` | `UDim2` |
| `Enum.Allocation.Rect` | [Rect](datatypes.md) | 16 | `Rect.new(0, 0, 0, 0)` | `Rect` |
| `Enum.Allocation.Ray` | [Ray](datatypes.md) | 24 | origin and direction at zero | `Ray` |

The datatypes store their components as 32-bit floats, exactly as Shade keeps them everywhere else, so a value reads back equal to what you wrote.

Writing the wrong type or a value the kind can't hold is an error, never a silent conversion:

- Whole-number kinds reject fractions, NaN and values outside their range: `bytes[1] = 256` errors with `256 is out of range for Enum.Allocation.U8 (0 to 255)`.
- `F32` rejects finite numbers too large for a 32-bit float (above about 3.4e38). `inf` and NaN are stored as they are in both float kinds.
- `Boolean` takes only `true` and `false`, not truthy values.
- Strings, tables, functions, instances and other objects can't be stored. A buffer holds plain bytes only, with nothing the garbage collector would have to follow, which is what lets it be copied, cleared and freed in one step. Keep references in a normal table next to the buffer, keyed by index.

## Arrays

```lua
local heights = Alloc(Enum.Allocation.F32, 256 * 256)
for i = 1, #heights do
	heights[i] = math.noise(i / 50, 0) * 20
end
```

- Indexes are whole numbers from `1` to `#buffer`. Any other index is an error (`index 70000 is out of range for an Alloc array of 65536 elements`), so a typo can't grow the array the way it would grow a table.
- `#buffer` is the element count and costs the same as reading one element.
- `for index, value in buffer do` walks the elements in order without creating any garbage. `pairs` and `ipairs` only take tables, like for other userdata, so use this form.
- `buffer:Resize(count)` changes the length of an array created by `Alloc(kind, count)` or `Alloc(schema, count)`. Existing elements keep their values, new ones get the default, and shrinking frees the memory past the new end.

### Columns

An array of datatypes can be read one component at a time. `buffer.X` is a view of every element's `X`, so `positions.X[i]` reads or writes one float without creating a Vector3:

| Kind | Columns |
| --- | --- |
| `Vector2` | `X`, `Y` |
| `Vector3` | `X`, `Y`, `Z` |
| `Color3` | `R`, `G`, `B` |
| `UDim` | `Scale`, `Offset` |
| `UDim2` | `X`, `Y` (each a UDim column) |
| `Rect` | `Min`, `Max` (each a Vector2 column) |
| `Ray` | `Origin`, `Direction` (each a Vector3 column) |
| `CFrame` | `Position` (Vector3 column), `X`, `Y`, `Z`, and the rotation matrix `R00` to `R22` |

An array of records has a column for every field: `particles.Life[i]` is the `Life` field of element `i`. Columns nest (`particles.Position.Y[i]`, `frames.X.Offset[i]`), have the same length as the array, follow it through `Resize`, and work with `Fill`, `Clear`, `Assign`, `CopyFrom`, `ToTable` and `Clone`.

```lua
local particles = Alloc({ Position = Enum.Allocation.Vector3, Velocity = Enum.Allocation.Vector3, Life = Enum.Allocation.F32 }, 5000)
local px, py, pz = particles.Position.X, particles.Position.Y, particles.Position.Z
local vx, vy, vz = particles.Velocity.X, particles.Velocity.Y, particles.Velocity.Z
local life = particles.Life

game:GetService("RunService").Heartbeat:Connect(function(dt)
	for i = 1, #life do
		if life[i] > 0 then
			vy[i] -= 196.2 * dt
			px[i] += vx[i] * dt
			py[i] += vy[i] * dt
			pz[i] += vz[i] * dt
			life[i] -= dt
		end
	end
end)
```

## Records and schemas

A schema is a table that describes a record. Each key is a field name and each value is one of:

| Value | Field |
| --- | --- |
| An `Enum.Allocation` item | One value of that kind. |
| A table of fields `{ Name = ..., ... }` | A nested record (a sub-table). |
| `{ kind, count }` | A fixed array of `count` values. |
| `{ { Name = ..., ... }, count }` | A fixed array of `count` nested records. |

Nesting can go 16 levels deep.

```lua
local K = Enum.Allocation
local player = Alloc({
	Health = K.Number,
	Alive = K.Boolean,
	Tint = K.Color3,
	Stats = { Strength = K.U16, Agility = K.U16 },
	Slots = { K.U16, 32 },
	Bones = { { Position = K.Vector3, Weight = K.F32 }, 64 },
})

player.Health = 100
player.Stats.Strength = 10
player.Slots[3] = 7
player.Bones[5].Weight = 0.5
print(player.Stats.Strength, #player.Slots, player.Bones[5].Position)
```

- Reading a field that holds a record or an array (`player.Stats`, `player.Slots`, `player.Bones[5]`) returns a **view** onto the same memory, not a copy. Changing the view changes the buffer.
- Fields are laid out in name order, so `for name, value in player.Stats do` visits `Agility` then `Strength`.
- A field that isn't in the schema is an error (`Mana is not a field of this Alloc record`), as is a number index on a record.
- Arrays inside a record have a fixed length. Only the top-level array of `Alloc(kind, count)` or `Alloc(schema, count)` can be resized.

Limits: a record has at most 256 fields, a field name is 1 to 128 bytes, a fixed array holds 1 to 1,048,576 elements, one record or array element is at most 16 MiB, and a whole buffer is at most 4 GiB. Malformed schemas fail with a message that names the field, for example `Alloc.Stats: a fixed array is written { kind, count }` or `Alloc.Slots mixes named fields with array entries`.

### Assigning tables

Assigning a table to a record or array field copies the values in. Fields and elements the table leaves out are reset to their defaults:

```lua
player.Stats = { Strength = 1, Agility = 2 }
player.Stats = { Agility = 9 } -- Strength is back to 0
player.Slots = { 1, 2, 3 } -- slots 4 to 32 are 0
player.Bones[2] = { Position = Vector3.new(4, 5, 6), Weight = 1 }
```

A table longer than the array, or with a key that isn't a field, is an error and leaves the buffer unchanged. Assigning another Alloc record or array with the same layout copies it: `player.Stats = otherPlayer.Stats`.

### Views

Views are what make nested data cheap to reach:

- A view is created the first time you reach that spot and kept in a weak cache, so `player.Stats.Strength` in a loop allocates nothing and `player.Stats == player.Stats`. Hoist a view into a local (`local stats = player.Stats`) to skip the lookup altogether.
- A view keeps the buffer's memory alive. If you drop the buffer but keep a view, the data stays until the view is unreachable too.
- A view never keeps a deallocated buffer usable. After `Dealloc`, every view of the buffer errors too.
- A view into an element past the end of a shrunk array errors with `this Alloc view points past the end of its buffer (it was shrunk by Resize)` until the array grows again.

### Arrays of records

`Alloc(schema, count)` makes an array whose elements are records. There are two ways to reach a field:

```lua
local bones = Alloc({ Position = Enum.Allocation.Vector3, Weight = Enum.Allocation.F32 }, 1024)

bones[5].Weight = 0.5 -- convenient: an element view, then its field

local weights = bones.Weight -- fast: a column of every Weight
for i = 1, #weights do
	weights[i] = 1 / i
end
```

The column is one lookup per access; the element form is two plus a view lookup. See the numbers below.

## Methods

Every method can be called on a buffer or view (`buffer:Fill(0)`) or through the library with the buffer first (`Alloc.Fill(buffer, 0)`). Method names never clash with field names: `player.Clear` reads a field named `Clear`, `player:Clear()` calls the method.

| Method | Works on | Description |
| --- | --- | --- |
| `Resize(count: number)` | Arrays made by `Alloc` | Changes the length, keeping existing values. New elements get the default. |
| `Fill(value)` | Arrays and columns | Sets every element to `value`. For arrays of records, `value` is a table of fields. |
| `Clear()` | Anything | Resets every value to its default. |
| `Assign(values: table)` | Anything | Copies a table in, as described in [Assigning tables](#assigning-tables). |
| `CopyFrom(source, sourceStart: number?, targetStart: number?, count: number?)` | Arrays, records | Copies elements from another array of the same kind (or a record with the same fields). Starts default to `1`; `count` defaults to as many as fit. Overlapping copies within one buffer work. |
| `ToTable()` | Anything | Returns a deep, plain Luau copy: lists for arrays, dictionaries for records. |
| `Clone()` | Anything | Returns a new buffer with a copy of the data. Cloning a view or a column gives a buffer of just that part. |
| `SizeOf()` | Anything | Bytes the buffer (or view) covers. |
| `KindOf()` | Anything | The `Enum.Allocation` item of an array's elements, or `nil` for records. |
| `IsAlive()` | Anything | `false` once the buffer has been deallocated. `Alloc.IsAlive(value)` also returns `false` for values that aren't buffers. |

The library also has:

| Function | Description |
| --- | --- |
| `Alloc.FromTable(kind, values)` | Creates an array from a list. With a schema, `values` is a list of tables. |
| `Alloc.Stats()` | Returns `Live` and `Bytes` (buffers and bytes in this runtime), `ProcessLive` and `ProcessBytes` (all runtimes), `Records` (record buffers in this runtime) and `Kinds`, a table from `Enum.Allocation` item to the number of live arrays of that kind. |

`tostring(buffer)` gives `Alloc<Vector3>[1000]`, `Alloc<record {Health, Stats}>` or `Alloc (deallocated)`. `typeof(buffer)` is `"Alloc"`.

## Dealloc and garbage collection

### Dealloc

`Dealloc(buffer)` frees the buffer's memory immediately: the bytes go back to the allocator before `Dealloc` returns, and `heap:Info().AllocMemory` drops at once.

```lua
local scratch = Alloc(Enum.Allocation.F32, 1_000_000)
-- ... use it ...
Dealloc(scratch)
```

After that the handle and every view of it are dead. Reading, writing, `#`, iterating or calling a method raises the error `attempt to use a deallocated Alloc buffer`. Only `IsAlive`, `tostring` and `typeof` still work.

This is an ordinary Luau error: it stops the script (or the coroutine) that made the bad access, exactly like `error()`, and `pcall` can catch it. It never crashes the game or touches memory that was freed. Calling `Dealloc` twice raises the same error, so a double free shows up in Output instead of passing silently. `Dealloc` takes the buffer that `Alloc` returned, not a view (`Dealloc expects the buffer returned by Alloc, not a view into it`).

### Without Dealloc

You don't have to call `Dealloc`. A buffer is also freed when nothing can reach it any more: not the handle, not a view of it, not a variable, table, upvalue or connection. Setting the variable to `nil` is enough:

```lua
local temp = Alloc(Enum.Allocation.Number, 100_000)
temp = nil -- freed by the next garbage collection
```

Luau only sees the small handle, so on its own it wouldn't know the handle stands for megabytes. Shade tells it: every new buffer counts towards [ShadeGC](globals.md#shadegc)'s debt, and once new buffers add up to 16 MB (or the runtime's Luau heap size, if that is larger) Shade runs the Luau collector for that much memory right away. Large buffers you drop are therefore reclaimed within a few allocations, not whenever Luau happens to collect. `Dealloc` refunds that debt, so code that frees its buffers itself doesn't trigger extra collections.

Use `Dealloc` when you know a big buffer is finished, for example at the end of a level; rely on the garbage collector for small or short-lived ones.

### Watching memory

- `Alloc.Stats()` reports this runtime's buffers.
- [`heap:Info()`](globals.md#heapinfo) has `AllocBuffers` and `AllocMemory` (KB) for the whole process.

## Errors

| Error | Cause |
| --- | --- |
| `attempt to use a deallocated Alloc buffer` | Using a buffer, or a view of it, after `Dealloc`. |
| `index 11 is out of range for an Alloc array of 10 elements` | Index below 1 or above the length. |
| `Alloc arrays are indexed by whole numbers from 1, got 1.5` | Fractional or NaN index. |
| `256 is out of range for Enum.Allocation.U8 (0 to 255)` | Value outside a whole-number kind's range, or too large for `F32`. |
| `Enum.Allocation.I32 expects a whole number, got 1.5` | Fraction or NaN for a whole-number kind. |
| `Enum.Allocation.Vector3 expects a Vector3, got Color3` | Wrong type for the kind. |
| `Mana is not a field of this Alloc record` | Unknown field name. |
| `W is not a column of this Alloc array of Vector3` | Unknown column name on an array. |
| `Alloc records are indexed by field name, not by number` | `record[1]`. |
| `this field holds record {Agility, Strength}; assign a table to copy values into it, got number` | Assigning a plain value to a record or array field. |
| `this Alloc view points past the end of its buffer (it was shrunk by Resize)` | Using an element view after the array was shrunk below it. |
| `only arrays created by Alloc(kind, count) or Alloc(schema, count) can be resized` | `Resize` on a record, a nested array or a view. |
| `"Vector3" is not an allocation kind; use Enum.Allocation.Vector3` | A string where an `Enum.Allocation` item belongs. |
| `an Alloc buffer can't be larger than 4 GiB` / `not enough memory for this Alloc buffer` | The requested size can't be allocated. Nothing is allocated and the script can catch the error. |

## Performance

Every access goes from Luau into a small C function that reads or writes the bytes directly: no hashing for array indexes, no table lookups, and a pointer comparison against the schema's interned field names for record fields. Numbers and booleans are returned without allocating. Datatype elements (`positions[i]` on a Vector3 array) have to create a new Vector3 for every read, which is why columns exist.

Measured on a desktop CPU with 1,000,000 accesses per row, best of three, in a release build (`cargo test --release -p shade_core --test runtime alloc_benchmark -- --ignored --nocapture`):

| Access | Write | Read | Write, loop cost removed | Read, loop cost removed |
| --- | --- | --- | --- | --- |
| Luau table, `list[i]` | 52 ns | 53 ns | 11 ns | 13 ns |
| Luau `buffer.writef64` / `readf64` | 61 ns | 60 ns | 22 ns | 19 ns |
| `Alloc(Number)`, `numbers[i]` | 100 ns | 102 ns | 49 ns | 49 ns |
| `Alloc(F32)`, `floats[i]` | 105 ns | 101 ns | 50 ns | 49 ns |
| `Alloc(U8)`, `bytes[i]` | 111 ns | 98 ns | 58 ns | 49 ns |
| `for i, v in numbers` | | 93 ns | | 55 ns |
| Luau table field, `record.Health` | 50 ns | 51 ns | 11 ns | 13 ns |
| Alloc record field, `record.Health` | 89 ns | 85 ns | 43 ns | 39 ns |
| Nested, `record.Stats.Strength` | 160 ns | 138 ns | 117 ns | 87 ns |
| Hoisted view, `stats.Strength` | 92 ns | 85 ns | 50 ns | 39 ns |
| Element view, `bones[i].Weight` | 330 ns | 322 ns | 301 ns | 292 ns |
| Column, `weights[i]` | 100 ns | 97 ns | 51 ns | 50 ns |
| `Alloc(Vector3)`, `positions[i]` (read: `positions[i].X`) | 323 ns | 705 ns | 285 ns | 489 ns |
| Vector3 column, `xs[i]` | 98 ns | 96 ns | 52 ns | 50 ns |
| Luau table of Vector3, `vectors[i]` (read: `vectors[i].X`) | 52 ns | 252 ns | 14 ns | 142 ns |

Bulk operations on 1,000,000 `Number` elements: `Fill` takes 2 ms, `CopyFrom` 5 ms and `Clone` 4 ms, against 56 ms for a Luau loop that copies a table.

The first two columns are what a script sees. Every Shade runtime checks the script timeout on each loop iteration, which adds about 40 ns to every iteration whatever the loop body does; the last two columns are measured with that check removed, to show the access itself. A debug build of the engine is within about 10% of these numbers.

What this means in practice:

- Per access, a Luau table is still faster: an Alloc access is a call into C, about 40 ns more than a table slot, which in a running game is roughly twice the cost of the same table loop. Choose Alloc for what a table can't give you: fixed types that are checked on every write, a fixed and much smaller memory footprint, memory you free exactly when you want, data the garbage collector never scans, and fast bulk operations.
- Reach nested data through a local. `record.Stats.Strength` pays for the `Stats` view lookup on every access; `local stats = record.Stats` once, then `stats.Strength` costs the same as a top-level field.
- For arrays of records, use columns in hot loops (`local weights = bones.Weight; weights[i]`). `bones[i].Weight` creates one view per element the first time each element is reached, and those views are garbage once the loop moves on.
- For datatype arrays, use columns (`positions.X[i]`) when you touch components. `positions[i]` builds a new Vector3 for every read, which is about ten times slower than reading one float.
- Generalized iteration (`for i, v in buffer`) costs the same as indexing in a numeric `for` loop.
- `Fill`, `Clear`, `CopyFrom` and `Clone` work on whole blocks of memory in Rust, 10 to 25 times faster than a Luau loop over the same elements.

Scripts compile with optimization level 1 in Studio and level 2 in built games; Shade doesn't enable Luau's native code generation. Neither changes Alloc access: indexing a buffer always calls its C function, so the numbers above hold at every level.

## Limits

- A buffer belongs to the runtime that created it. MessagingService `PostAsync`/`ReceiveAsync`/`Subscribe`, `game:LaunchSpawnable` arguments and signals fired into another runtime (see [Server threads](../server-threads.md)) copy it: the receiver gets a new buffer with the same layout and contents (a view arrives as a buffer of its own). [ConnectionService](services/ConnectionService.md) channels and [packets](../connections.md#packets) carry buffers the same way. It can't be sent through `PostSerial`, `SubscribeAsync` workers, NetworkingService streams or [MemoryService](services/MemoryService.md), and it isn't saved with a scene; there, send `buffer:ToTable()` and rebuild it with `Alloc.FromTable` on the other side.
- Buffers can't store strings, instances, tables, functions or enum items.
- `pairs` and `ipairs` don't accept buffers; use `for i, v in buffer do`.

## Types

`Alloc(kind, count)` is typed by the kind:

| Kind | Type |
| --- | --- |
| `Number`, `F64`, `F32` and the whole-number kinds | `AllocArray<number>` |
| `Boolean` | `AllocArray<boolean>` |
| `Vector2`, `Vector3`, `Color3`, `CFrame` | `AllocVector2Array`, `AllocVector3Array`, `AllocColor3Array`, `AllocCFrameArray` (the array type plus its columns) |
| `UDim`, `UDim2`, `Rect`, `Ray` | `AllocDataArray` (elements and columns are `any`) |

Every item of `Enum.Allocation` has its own type (`EnumAllocation_Vector3`) so the overloads can tell them apart; all of them are also `EnumAllocation`. Luau's type checker rejects a function with more than nine overloads as too complex, so the less common datatypes share one overload. Annotate them for full types: `local frames = Alloc(Enum.Allocation.UDim2, 8) :: AllocUDim2Array`. `AllocUDimArray`, `AllocRectArray` and `AllocRayArray` exist for the same purpose.

Records are typed `AllocRecord` (any field name reads as `any`) and arrays of records `AllocRecords`. Luau can't turn a schema table into a record type, so annotate when you want field checking:

```lua
type Player = AllocRecord & {
	Health: number,
	Stats: AllocRecord & { Strength: number, Agility: number },
}

local player = Alloc(PlayerSchema) :: Player
```

Other exported names: `AllocBuffer` (any buffer or view), `AllocSchema`, `AllocStats`, `AllocNumberKind` and `AllocOtherKind`.
