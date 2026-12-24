# Store text values in a file

Import this package as `Store` using a path dependency as shown in the [notes manifest](../../examples/notes/Eidos.toml). `Store.read(path)` returns a dictionary. A missing file yields an empty dictionary.

```eidos
save :: Text -> Text -> Text ->{IO} Result(Text, ()) {
    (path, key, value) => Store.transact(path, rows => Ok((Dict.insert(rows, key, value), ()))),
}
```

The callback receives the current rows and returns the new rows and a result. Returning `Err` leaves the file unchanged. Writers use a sidecar lock and publish a complete replacement from the same directory. The directory must exist. The application needs permission to create files and replace the destination. A lock or filesystem error is returned to the caller.

The UTF-8 JSON document contains `format` equal to `1` and `rows` containing pairs of text strings. The reader rejects unsupported formats, malformed rows and duplicate keys. Use this package for small datasets. Each write serializes the whole dictionary. It provides no multi-file transactions or guarantee against power loss.
