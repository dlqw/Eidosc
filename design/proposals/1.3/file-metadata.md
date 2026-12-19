# 文件元数据

我们已经在 [1.3 标准库](../../../stdlib/file.eidos)中实现了这项提案。因为 C 预处理器可以用 `#line` 改写诊断中的文件名，所以展开 `__TIMESTAMP__` 时，预处理器仍然需要把正在读取的物理路径传给文件模块。

```eidos
seconds :: Text ->{IO} Result(System.Error, i64) {
    (path) => {
        stamp := File.modifiedTime(path)?;
        Ok(stamp.seconds)
    },
}
```

<a id="semantics"></a>

## 查询会读取哪个文件

| 调用 | 最后一段路径指向符号链接时，系统将查询哪个对象 | 链接目标被删除后，调用将返回什么 |
| --- | --- | --- |
| `File.metadata(path)` | 系统会读取目标的大小、修改时间和文件类型。 | 查询将返回 `Err(System.NotFound)`。 |
| `File.symlinkMetadata(path)` | 系统会读取链接本身的属性。 | 查询仍会返回链接的元数据。 |
| `File.modifiedTime(path)` | 系统会读取目标的修改时间。 | 查询将返回 `Err(System.NotFound)`。 |

每次查询都会使用一个句柄。因为调用者可能会在两次查询之间更换文件，所以需要同时读取大小和时间的程序应当使用同一次 `metadata` 查询。Windows 运行时会把文件时间换算成 Unix 时间，Linux 运行时会读取 `st_mtim`。例如，早于纪元四分之一秒的时间将被表示成 `File.Timestamp(-1, 750000000)`。标准库会保留文件系统实际提供的精度。调用者会自行决定时区和文本格式。

[回归测试](../../../scripts/bootstrap/test_metadata_float.py)会检查带空格的路径、负秒数、纳秒余数、目录和缺失的文件。[接口文档](../../../docs/api.md)已经列出了返回值和错误类型。
