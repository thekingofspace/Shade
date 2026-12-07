HttpService sends HTTP requests to web servers and converts between Luau tables and JSON.

It is hidden and exists on the client (in every scene) and on the server.

Games can call any `http://` or `https://` URL, including `localhost`. Requests from client scripts run on the player's computer, and anything in a client script ships with the game, so keep API keys on the server. Requests run off the main thread and yield only the calling script. Limits: 30 s timeout by default (up to 120 s with `Timeout`), 16 MB response and request bodies, 5 redirects, 32 requests in flight. See the [HttpService guide](../services/HttpService.md) for the request and response tables and JSON rules.

## Properties

### HttpEnabled

When false, `RequestAsync`, `GetAsync` and `PostAsync` error with `Http requests are not enabled`. JSON and URL helpers still work. It is a switch for your own code, not a sandbox: any script can set it back to true. Saved with the scene or server tree; set it from the command bar in edit mode to save it.

## Methods

### RequestAsync [yields]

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

### GetAsync [yields]

Sends a `GET` request and returns the body. Errors with `HTTP <code> (<message>)` for a status outside 2xx.

### PostAsync [yields]

Sends a `POST` request and returns the body. The content type is an `Enum.HttpContentType` item or a MIME string (default `application/json`); `compress = true` gzips the body.

### JSONEncode

Turns tables, strings, numbers, booleans and `nil` into JSON. Tables with keys `1..n` (and empty tables) become arrays, tables with string keys become objects. Datatypes, Instances, mixed or sparse tables, cycles, NaN and infinity raise an error naming the path, such as `value.spawn.position`.

### JSONDecode

Turns JSON text into Luau values; `null` becomes `nil`. Invalid JSON errors with its line and column.

### UrlEncode

Percent-encodes everything except letters, digits and `-_.~`.

### GenerateGUID

Returns a new uppercase random GUID, in curly braces unless you pass `false`.
