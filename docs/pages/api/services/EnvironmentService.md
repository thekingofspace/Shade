# EnvironmentService

EnvironmentService reads environment values: named strings, such as API keys, that are stored encrypted in `environment.shadeenv`. It exists on the client and on the server.

You add values in Studio under Settings, Environment. Each value has a scope:

- `Client`: only client scripts can read it.
- `Server`: only server scripts can read it.
- `Both`: both sides can read it.

A script never sees values outside its side's scope. They do not show in `GetNames` and `Has` returns false for them. Compiled client builds only contain `Client` and `Both` values, and server builds only contain `Server` and `Both` values.

Values are decrypted with the project key in `.shade/environment.key`, or with the `SHADE_ENVIRONMENT_KEY` environment variable, which takes priority. Client builds ship the key, so treat client values as public. Server builds ship it only when you turn that on in the compile settings; otherwise set `SHADE_ENVIRONMENT_KEY` on the server host.

## Methods

### GetAsync

```lua
EnvironmentService:GetAsync(name: string): string?
```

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
