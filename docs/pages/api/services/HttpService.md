# HttpService

HttpService sends HTTP requests to web servers and converts between Luau tables and JSON. It is hidden and exists on the client (in every scene) and on the server.

```lua
local HttpService = game:GetService("HttpService")

local response = HttpService:RequestAsync({
	Url = "https://api.example.com/scores",
	Method = "POST",
	Headers = { ["Content-Type"] = "application/json" },
	Body = HttpService:JSONEncode({ player = "Ada", score = 120 }),
})
if response.Success then
	print(HttpService:JSONDecode(response.Body).rank)
else
	warn("scores failed", response.StatusCode, response.StatusMessage)
end
```

## Security

> **Games can call any URL.** Any script can send requests to any `http://` or `https://` address, including `localhost` and addresses on the player's network. Requests from client scripts run on the player's computer, and everything in a client script (URLs, API keys, tokens) ships with the game. Keep secrets on the server, for example in [EnvironmentService](EnvironmentService.md), and make requests that need them from server scripts.

`HttpEnabled` turns requests off for one tree (a scene, or the server tree). It is a switch for your own code, not a sandbox: any script can set it back to true. `JSONEncode`, `JSONDecode`, `UrlEncode` and `GenerateGUID` work while it is off.

## Limits

| Limit | Value |
| --- | --- |
| Schemes | `http://` and `https://` (TLS through rustls with the Mozilla root certificates) |
| Methods | `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, `OPTIONS` |
| Timeout | 30 seconds for the whole request by default; `Timeout` in `RequestAsync` sets it, up to 120 seconds |
| Response body | 16 MB; a larger body fails the request |
| Request body | 16 MB |
| Redirects | 5 are followed; more fail the request |
| Requests in flight | 32 per process; more wait for a free slot |

Responses compressed with gzip are decompressed for you. The `Host`, `Content-Length`, `Transfer-Encoding`, `Connection`, `Upgrade` and `TE` headers are set by the engine and can't be passed. The `ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY` and `NO_PROXY` environment variables are honored.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| HttpEnabled | boolean | `true` | When false, `RequestAsync`, `GetAsync` and `PostAsync` error with `Http requests are not enabled`. Saved with the scene or server tree. |

HttpService is hidden in the Explorer. To save `HttpEnabled = false` with a scene, run `game:GetService("HttpService").HttpEnabled = false` in the command bar in edit mode, or set it from a script when the game starts.

## Methods

### RequestAsync

```lua
HttpService:RequestAsync(options: HttpRequestOptions): HttpResponse
```

Sends a request and yields the calling thread until the response arrives. Other scripts keep running.

| Option | Type | Default | Description |
| --- | --- | --- | --- |
| Url | string | required | The address, starting with `http://` or `https://`. Encode query values with `UrlEncode`. |
| Method | string | `"GET"` | The HTTP method, in any case. |
| Headers | { [string]: string } | `{}` | Request headers. Numbers and booleans are turned into strings. |
| Body | string or buffer | none | The request body. `GET` and `HEAD` requests can't have one. |
| Timeout | number | `30` | Seconds for the whole request, up to 120. |

It returns an `HttpResponse` table:

| Field | Type | Description |
| --- | --- | --- |
| Success | boolean | True for status codes 200 to 299. |
| StatusCode | number | The HTTP status code, such as `200` or `404`. |
| StatusMessage | string | The standard reason phrase for the code, such as `"Not Found"`. |
| Headers | { [string]: string } | Response headers with lowercase names. Repeated headers are joined with `", "`. |
| Body | string | The response body. It can hold any bytes, not only text. |

A response with an error status (404, 500, ...) is still returned, with `Success = false`. `RequestAsync` raises an error when there is no response at all: the host can't be found or reached, the request times out, the body is over the limit, there are too many redirects, or the options are invalid. Wrap it in `pcall` to handle those.

```lua
local HttpService = game:GetService("HttpService")
local ok, response = pcall(HttpService.RequestAsync, HttpService, {
	Url = "https://example.com/health",
	Timeout = 5,
})
if not ok then
	warn("server unreachable:", response)
elseif not response.Success then
	warn("server answered", response.StatusCode)
end
```

### GetAsync

```lua
HttpService:GetAsync(url: string, nocache: boolean?, headers: { [string]: string }?): string
```

Sends a `GET` request and returns the body. It errors with `HTTP <code> (<message>)` when the status is not 2xx, and for the same failures as `RequestAsync`. `nocache` is accepted for Roblox compatibility and ignored (nothing is cached); you can also pass the headers as the second argument.

```lua
local HttpService = game:GetService("HttpService")
local data = HttpService:JSONDecode(HttpService:GetAsync("https://api.example.com/motd"))
print(data.message)
```

### PostAsync

```lua
HttpService:PostAsync(url: string, data: string | buffer, contentType: (EnumHttpContentType | string)?, compress: boolean?, headers: { [string]: string }?): string
```

Sends a `POST` request with `data` as the body and returns the response body. Errors like `GetAsync`. `contentType` is an [Enum.HttpContentType](../enums.md#httpcontenttype) item or any MIME type string; the default is `ApplicationJson`. A `Content-Type` in `headers` wins over it. When `compress` is true the body is sent gzip-compressed with `Content-Encoding: gzip`. You can also pass the headers as the fourth argument.

```lua
local HttpService = game:GetService("HttpService")
local body = HttpService:JSONEncode({ event = "level_complete", level = 3 })
HttpService:PostAsync("https://api.example.com/events", body)
HttpService:PostAsync("https://api.example.com/form", "name=Ada", Enum.HttpContentType.ApplicationUrlEncoded)
```

### JSONEncode

```lua
HttpService:JSONEncode(value: any): string
```

Turns a value into JSON text, like Roblox:

- A table whose keys are exactly `1..n` becomes an array. An empty table becomes `[]`.
- A table with string keys becomes an object. Keys are written in sorted order.
- Numbers, booleans and strings become JSON numbers, booleans and strings. Whole numbers are written without a decimal point. `nil` becomes `null`.

Anything JSON can't hold raises an error that names where it is, for example `HttpService:JSONEncode: value.spawn.position: JSON can't hold a Vector3; convert it to a table, string, number or boolean first`. That covers datatypes (Vector3, CFrame, Color3, ...), Instances, EnumItems, functions and buffers (Roblox writes `null` for these; Shade reports them so data isn't lost silently), tables that mix array items and string keys, arrays with holes, other key types, tables that contain themselves, NaN and infinity, strings that aren't valid UTF-8, and nesting deeper than 128 tables. Convert datatypes yourself, for example `{ X = v.X, Y = v.Y, Z = v.Z }`.

```lua
local HttpService = game:GetService("HttpService")
print(HttpService:JSONEncode({ name = "Ada", scores = { 10, 20, 30 } }))
```

### JSONDecode

```lua
HttpService:JSONDecode(json: string): any
```

Turns JSON text into Luau values: objects and arrays become tables, `null` becomes `nil` (so a `null` in an array leaves a hole). Invalid JSON raises an error with the line and column, for example `HttpService:JSONDecode: key must be a string at line 1 column 2`.

```lua
local HttpService = game:GetService("HttpService")
local data = HttpService:JSONDecode('{"name":"Ada","scores":[10,20,30]}')
print(data.name, #data.scores)
```

### UrlEncode

```lua
HttpService:UrlEncode(text: string): string
```

Percent-encodes every byte except letters, digits and `-_.~`, so the text can go in a URL query. Spaces become `%20`.

```lua
local HttpService = game:GetService("HttpService")
local url = "https://api.example.com/search?q=" .. HttpService:UrlEncode("red & blue")
```

### GenerateGUID

```lua
HttpService:GenerateGUID(wrapInCurlyBraces: boolean?): string
```

Returns a new random (version 4) GUID in uppercase, wrapped in curly braces unless you pass `false`.

```lua
local HttpService = game:GetService("HttpService")
print(HttpService:GenerateGUID(false))
```
