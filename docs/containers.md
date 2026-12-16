# 程序怎样选择容器

[词频统计示例](../examples/hash_collections.eidos)会用哈希映射记录每个词的出现次数。我们接下来会先运行示例，再检查更新前后的两个版本。

```powershell
.\target\release\eidosc.exe run examples/hash_collections.eidos
```

```console
Ok((Some(2), Some(3), 2))
```

示例已经把 `"tea"` 的计数从 2 改成了 3。因为这次操作只会更新一个已有的键，所以新映射仍然只有两个键。程序也可以继续读取旧版本。

| 程序的需求 | 标准库已经提供的接口 |
| --- | --- |
| 程序需要按键升序遍历。 | [有序映射和集合](../stdlib/containers.eidos)会使用 AVL 树。`Dict.keys`、`Dict.values` 和 `Dict.entries` 会按相同的顺序返回结果。`Dict.mapValues` 和 `Dict.filter` 也会按键的升序执行回调。 |
| 程序需要根据键查找数据，并且不依赖遍历顺序。 | [哈希容器](../stdlib/hash.eidos)会按哈希值的不同位区分分支。`HashMap.equal` 和 `HashSet.equal` 会比较元素，因而可以比较采用不同哈希函数的容器。 |
| 程序需要合并两份数据。 | 两种映射的 `unite` 都会在键相同时采用右侧的值。`Dict.unionWith` 会依次把左值和右值交给合并函数。`intersection` 会保留左侧的值，`difference` 会排除右侧已有的键。 |
| 程序需要比较两个集合。 | `Set` 和 `HashSet` 都已经提供了 `unite`、`intersection`、`difference`、`symmetricDifference` 和 `isSubset`。 |
| 程序需要按到达顺序处理数据。 | `Queue.fromArray` 会保留输入顺序。`Queue.peek` 会查看队首，`Queue.dequeue` 会返回队首与剩余队列。队列的 `map` 和 `foldLeft` 会按出队顺序执行回调。 |

## 程序怎样处理非法键

`tryInsert`、`tryRemove` 和 `fromArray` 会返回 `Result`。`tryGet` 会用 `Ok(None)` 表示键不存在，并且会用 `Err(Dict.InvalidKey)` 表示键与自身不相等。集合的 `tryContains` 会遵守同一规则。因为浮点数的 `NaN` 与自身不相等，所以这些接口会拒绝这种键。正零和负零会被视为同一个键。重复插入同一个键时，最后一个值会覆盖先前的值。

旧的 `Dict.insert` 和 `Set.insert` 仍然会在键无效时返回原容器。[类型检查器](../src/check/mod.rs)会对使用浮点键或尚未确定具体键类型的旧插入操作报告 `W104`。迁移时，调用者可以先把 `fold` 改成 `Array.tryFold`，再让回调返回 `tryInsert` 的结果。这样，第一次插入失败就会终止整个折叠。

## 哈希函数会怎样影响结果

`HashMap.empty` 和 `HashSet.empty` 会通过 `Hashable` 协议选择默认哈希函数。协议已经覆盖了整数、浮点数、文本和布尔值。至于自定义键，调用者可以给 `withHasher` 传入类型为 `k -> u64` 的纯函数。相等的键必须产生相同的哈希值。哈希值和遍历顺序都不适合作为持久化格式。

[哈希树](../stdlib/hash.eidos)会从最低位开始区分哈希值，并且会跳过所有键都相同的前缀。每条路径最多会检查 64 个分支。哈希值完全相同时，程序会在同一个桶内逐个比较键，查找时间会随桶内元素数量线性增长。更新操作会保留不受影响的分支。[语义测试](../tests/semantics.rs)已经验证了固定哈希值、随机插入与删除、超过 128 位的整数键以及旧版本的读取。

## 队列和链表会怎样持有元素

[队列](../stdlib/containers.eidos)会分别用两条链表保存等待出队的元素和新入队的元素。当队首链表已经为空时，下一次出队会先反转另一条链表。程序可以保留出队之前的队列，并且继续读取其中的元素。

[LLVM 后端](../src/llvm/transfer.rs)现在会检查模式匹配在分支判断前访问的字段。如果程序只会连续读取字段，并且外层值会一直保留到条件判断结束，那么编译器就会借用字段。因为分支之后仍然可能有人使用原队列，所以编译器只会在独占节点上直接转移字段的所有权。[共享队列测试](../tests/fixtures/pattern_borrow.eidos)已经检查了提前返回之后的原队列和共享尾部。

对于 `f32` 和位宽为 17 至 32 的整数，LLVM 后端已经让链表节点的标签和元素相邻存放。当前受支持的 64 位目标会将标签、元素和尾指针分别放在距离节点起点 24、28 和 32 字节的位置。每个节点会占用 40 字节。这个数字没有包含内存分配器自身的开销。普通元组仍然采用原来的对齐规则。因为链表节点属于编译器内部的存储结构，所以外部程序应当通过公开接口传递数据。[混合位宽测试](../tests/fixtures/mixed_list.eidos)已经检查了共享输入、跨位宽映射、反转和相等性比较。
