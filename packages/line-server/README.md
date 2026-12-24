# Serve one line over TCP

Use this package with a listener from `Net.withListenerService` and the token passed to `Async.withTask`. The [notes example](../../examples/notes/main.eidos) uses the following call inside its service loop.

```eidos
Lines.serveOne(server, token, 1000, 8192, reply(path))
```

Each accepted connection carries one UTF-8 line terminated by LF. The byte limit excludes LF. Bytes after the first LF are ignored. The callback receives the line and returns a response. The package appends LF and closes the connection. A client that disconnects before sending LF receives no response.

Accept, read and write each have a separate budget in milliseconds. Receiving another fragment keeps the original read deadline. The callback controls its own execution time. Invalid UTF-8 returns `Net.ReadFailed` and an oversized line returns `Net.InvalidSize`. Check `Net.Cancelled` before starting another request.
