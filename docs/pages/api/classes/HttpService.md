# HttpService

HttpService sends HTTP requests to web servers and converts between Luau tables and JSON.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **HttpService**
- **Service:** get it with `game:GetService("HttpService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

It is hidden and exists on the client (in every scene) and on the server.

Games can call any `http://` or `https://` URL, including `localhost`. Requests from client scripts run on the player's computer, and anything in a client script ships with the game, so keep API keys on the server. Requests run off the main thread and yield only the calling script. Limits: 30 s timeout by default (up to 120 s with `Timeout`), 16 MB response and request bodies, 5 redirects, 32 requests in flight. See the [HttpService guide](../services/HttpService.md) for the request and response tables and JSON rules.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on HttpService too. They are listed on those pages and not repeated here. HttpService adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| HttpEnabled | `boolean` | `true` | When false, `RequestAsync`, `GetAsync` and `PostAsync` error with `Http requests are not enabled`. JSON and URL helpers still work. It is a switch for your own code, not a sandbox: any script can set it back to true. Saved with the scene or server tree; set it from the command bar in edit mode to save it. |

## Methods

| Method | Description |
| --- | --- |
| [RequestAsync](#requestasync)`(options: HttpRequestOptions): HttpResponse` | *Yields.* Sends a request described by a table (`Url`, `Method`, `Headers`, `Body`, `Timeout`) and returns `{ Success, StatusCode, StatusMessage, Headers, Body }`. |
| [GetAsync](#getasync)`(url: string, nocache: (boolean \| { [string]: string })?, headers: { [string]: string }?): string` | *Yields.* Sends a `GET` request and returns the body. |
| [PostAsync](#postasync)`(url: string, data: string \| buffer, contentType: (EnumHttpContentType \| string)?, compress: (boolean \| { [string]: string })?, headers: { [string]: string }?): string` | *Yields.* Sends a `POST` request and returns the body. |
| [JSONEncode](#jsonencode)`(value: any): string` | Turns tables, strings, numbers, booleans and `nil` into JSON. |
| [JSONDecode](#jsondecode)`(json: string): any` | Turns JSON text into Luau values; `null` becomes `nil`. |
| [UrlEncode](#urlencode)`(text: string): string` | Percent-encodes everything except letters, digits and `-_.~`. |
| [GenerateGUID](#generateguid)`(wrapInCurlyBraces: boolean?): string` | Returns a new uppercase random GUID, in curly braces unless you pass `false`. |

### RequestAsync

```lua
HttpService:RequestAsync(options: HttpRequestOptions): HttpResponse
```

*Yields.*

Sends a request described by a table (`Url`, `Method`, `Headers`, `Body`, `Timeout`) and returns `{ Success, StatusCode, StatusMessage, Headers, Body }`. Error statuses such as 404 are returned with `Success = false`; network failures, timeouts, bodies over the limit and invalid options raise an error.

```lua
local HttpService = game:GetService("HttpService")
local response = HttpService:RequestAsync({
	Url = "https://api.example.com/scores",
	Method = "POST",
	Headers = { ["Content-Type"] = "application/json" },
	Body = HttpService:JSONEncode({ player = "Ada", score = 120 }),
})
print(response.StatusCode, response.Body)
```

### GetAsync

```lua
HttpService:GetAsync(url: string, nocache: (boolean | { [string]: string })?, headers: { [string]: string }?): string
```

*Yields.*

Sends a `GET` request and returns the body. Errors with `HTTP <code> (<message>)` for a status outside 2xx.

### PostAsync

```lua
HttpService:PostAsync(url: string, data: string | buffer, contentType: (EnumHttpContentType | string)?, compress: (boolean | { [string]: string })?, headers: { [string]: string }?): string
```

*Yields.*

Sends a `POST` request and returns the body. The content type is an `Enum.HttpContentType` item or a MIME string (default `application/json`); `compress = true` gzips the body.

### JSONEncode

```lua
HttpService:JSONEncode(value: any): string
```

Turns tables, strings, numbers, booleans and `nil` into JSON. Tables with keys `1..n` (and empty tables) become arrays, tables with string keys become objects. Datatypes, Instances, mixed or sparse tables, cycles, NaN and infinity raise an error naming the path, such as `value.spawn.position`.

### JSONDecode

```lua
HttpService:JSONDecode(json: string): any
```

Turns JSON text into Luau values; `null` becomes `nil`. Invalid JSON errors with its line and column.

### UrlEncode

```lua
HttpService:UrlEncode(text: string): string
```

Percent-encodes everything except letters, digits and `-_.~`.

### GenerateGUID

```lua
HttpService:GenerateGUID(wrapInCurlyBraces: boolean?): string
```

Returns a new uppercase random GUID, in curly braces unless you pass `false`.

## Example

```lua
local httpService = game:GetService("HttpService")
```

## See also

- [HttpService guide](../services/HttpService.md)
