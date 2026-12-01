# EnvironmentService

EnvironmentService reads environment values: named strings, such as API keys, that are stored encrypted in `environment.shadeenv`.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **EnvironmentService**
- **Service:** get it with `game:GetService("EnvironmentService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

It exists on the client and on the server.

You add values in Studio under Settings, Environment. Each value has a scope:

- `Client`: only client scripts can read it.
- `Server`: only server scripts can read it.
- `Both`: both sides can read it.

A script never sees values outside its side's scope. They do not show in `GetNames` and `Has` returns false for them. Compiled client builds only contain `Client` and `Both` values, and server builds only contain `Server` and `Both` values.

Values are decrypted with the project key in `.shade/environment.key`, or with the `SHADE_ENVIRONMENT_KEY` environment variable, which takes priority. Client builds ship the key, so treat client values as public. Server builds ship it only when you turn that on in the compile settings; otherwise set `SHADE_ENVIRONMENT_KEY` on the server host.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on EnvironmentService too. They are listed on those pages and not repeated here. EnvironmentService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [GetAsync](#getasync)`(name: string): string?` | *Yields.* Returns the decrypted value, or `nil` if there is no value with this name for this side. |
| [Has](#has)`(name: string): boolean` | Returns whether a value with this name exists for this side. |
| [GetNames](#getnames)`(): { string }` | Returns the names of the values this side can read. |

### GetAsync

```lua
EnvironmentService:GetAsync(name: string): string?
```

*Yields.*

Returns the decrypted value, or `nil` if there is no value with this name for this side. The calling script yields while the value is decrypted on a background thread. It raises an error when the value cannot be decrypted, for example when the key is missing.

```lua
local EnvironmentService = game:GetService("EnvironmentService")

local token = EnvironmentService:GetAsync("ApiToken")
if token then
	print("token has", #token, "characters")
end
```

### Has

```lua
EnvironmentService:Has(name: string): boolean
```

Returns whether a value with this name exists for this side. It does not decrypt anything.

```lua
local EnvironmentService = game:GetService("EnvironmentService")
if not EnvironmentService:Has("ApiToken") then
	warn("ApiToken is not set")
end
```

### GetNames

```lua
EnvironmentService:GetNames(): { string }
```

Returns the names of the values this side can read.

```lua
local EnvironmentService = game:GetService("EnvironmentService")
for _, name in EnvironmentService:GetNames() do
	print(name)
end
```

## Example

```lua
local environmentService = game:GetService("EnvironmentService")
```

## See also

- [EnvironmentService guide](../services/EnvironmentService.md)
