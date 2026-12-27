# 程序怎样选择容器

[词频统计示例](../examples/hash_collections.eidos)会用哈希映射记录每个词的出现次数。我们接下来会先运行示例，再检查更新前后的两个版本。

```powershell
eidosc run examples/hash_collections.eidos
```

```console
Ok((Some(2), Some(3), 2))
```

示例已经把 `"tea"` 的计数从 2 改成了 3。因为这次操作只会更新一个已有的键，所以新映射仍然只有两个键。程序也可以继续读取旧版本。

| 程序的需求 | 标准库已经提供的接口 |
| --- | --- |
| 程序需要按键升序遍历。 | [有序映射和集合](../stdlib/containers.eidos)会保留键的顺序。`Dict.keys`、`Dict.values` 和 `Dict.entries` 会按相同的顺序返回结果。`Dict.mapValues` 和 `Dict.filter` 也会按键的升序执行回调。 |
| 程序需要根据键查找数据，并且不依赖遍历顺序。 | [哈希容器](../stdlib/hash.eidos)会使用哈希值定位候选位置，再比较键。`HashMap.equal` 和 `HashSet.equal` 会比较元素，因而可以比较采用不同哈希函数的容器。 |
| 程序需要合并两份数据。 | 两种映射的 `unite` 都会在键相同时采用右侧的值。`Dict.unionWith` 会依次把左值和右值交给合并函数。`intersection` 会保留左侧的值，`difference` 会排除右侧已有的键。 |
| 程序需要比较两个集合。 | `Set` 和 `HashSet` 都已经提供了 `unite`、`intersection`、`difference`、`symmetricDifference` 和 `isSubset`。 |
| 程序需要按到达顺序处理数据。 | `Queue.fromArray` 会保留输入顺序。`Queue.peek` 会查看队首，`Queue.dequeue` 会返回队首与剩余队列。队列的 `map` 和 `foldLeft` 会按出队顺序执行回调。 |

## 程序怎样把字典转换成记录数组

在 1.6.0 中，[库存报告](../examples/inventory/src/report.eidos)已经用 `Dict.mapEntries(Balance, stock)` 直接生成了记录数组。标准库会把键和值分别传给 `Balance`，所以调用者可以直接使用接收两个参数的构造器。`Dict.mapEntries` 会按键的升序调用函数。`HashMap.mapEntries` 会使用哈希映射自身的遍历顺序。两个函数都会保留回调的效应。

至于需要筛选或组合元素的情况，[`@collect`](macros.md#如何扩展局部语法) 已经可以通过 `Collections.foldLeft` 处理数组、链表、队列、有序集合和哈希集合。程序无需先把输入转换成数组。

## 程序怎样按键更新计数

我们可以在有序映射和哈希映射上直接使用 `counts.update(word, 0, n => n + 1)`。映射会在一次查找中取出旧值。只有键不存在时，回调才会收到初始值 `0`。下面的程序会返回 `(Some(1), Some(2))`，所以我们仍然可以从旧映射中读到更新前的计数。

```eidos
main :: () {
    before := Dict.insert(Dict.empty(), "tea", 1);
    after := before.update("tea", 0, n => n + 1);
    (Dict.get(before, "tea"), Dict.get(after, "tea"))
}
```

如果回调可能放弃修改，我们可以调用 `counts.tryUpdate(word, 0, n => Some(n + 1))`。回调返回 `None` 时，方法会返回 `Ok` 包含的原映射，原先不存在的键也会继续缺失。键无效时，`tryUpdate` 方法会返回 `Err(Dict.InvalidKey)`，`update` 方法会返回原映射，两者都会跳过回调。我们也可以使用 `Dict.updateWith`、`Dict.tryUpdateWith`、`HashMap.updateWith` 和 `HashMap.tryUpdateWith` 的函数形式。

至于不带初始值的三参数函数，`Dict.update`、`HashMap.update` 以及各自的 `tryUpdate` 都会把 `Option` 交给回调。在这些函数里，回调返回 `None` 会删除已有的键。如果我们只希望补入缺失的键，可以使用 `Dict.insertIfAbsent`、`Dict.tryInsertIfAbsent` 或 `HashMap.tryInsertIfAbsent`。

## 遍历怎样在遇到错误时停止

我们在统计库存时，如果发现了负数，就可以让步骤函数返回出错的商品名。`Dict.tryFold` 会按键的升序访问各项。下面的第二次遍历会先读到 `"milk"`，所以步骤函数不会再收到 `"tea"`。

```eidos
add :: i32 -> Text -> i32 -> Result(Text, i32) {
    (_, key, n) if (n < 0) => Err(key),
    (sum, _, n) => Ok(sum + n),
}

main :: () {
    stock := Dict.insert(Dict.empty(), "tea", 3);
    changed := Dict.insert(stock, "milk", -1);
    (Dict.tryFold(add, 0, stock), Dict.tryFold(add, 0, changed))
}
```

程序会返回 `(Ok(3), Err("milk"))`。空字典会直接返回包含初始值的 `Ok`。`Queue`、`Set`、`HashMap` 和 `HashSet` 也提供了 [`tryFold`](api.md#队列映射与集合)。每种容器都会沿用自身的 `foldLeft` 遍历顺序。

## 程序怎样处理非法键

`tryInsert`、`tryRemove` 和 `fromArray` 会返回 `Result`。`tryGet` 会用 `Ok(None)` 表示键不存在，并且会用 `Err(Dict.InvalidKey)` 表示键与自身不相等。集合的 `tryContains` 会遵守同一规则。因为浮点数的 `NaN` 与自身不相等，所以这些接口会拒绝这种键。正零和负零会被视为同一个键。重复插入同一个键时，最后一个值会覆盖先前的值。

`Dict.insert`、`Set.insert` 和 `Dict.update` 会在键无效时返回原容器。[类型检查器](../compiler/src/groups.eidos)会对使用浮点键或尚未确定具体键类型的这些操作报告 `W104`。迁移时，调用者可以先把 `fold` 改成 `Array.tryFold`，再让回调返回 `tryInsert` 的结果。这样，第一次插入失败就会终止整个折叠。

## 哈希函数会怎样影响结果

`HashMap.empty` 和 `HashSet.empty` 会通过 `Hashable` 协议选择默认哈希函数。协议已经覆盖了整数、浮点数、文本和布尔值。至于自定义键，调用者可以给 `withHasher` 传入类型为 `k -> u64` 的纯函数。相等的键必须产生相同的哈希值。哈希值和遍历顺序都不适合作为持久化格式。

在 1.6.0 中，[哈希表](../stdlib/hash.eidos)会在发生冲突时继续检查相邻位置。因为不同的键可以产生相同的哈希值，所以查找会逐一核对候选键。当许多键产生相同的哈希值时，查找时间可能会随键的数量线性增长。扩容和删除也可能改变遍历顺序。如果程序需要固定的输出顺序，就可以使用 `Dict.entries` 或先对结果排序。

程序更新哈希表后仍然可以读取旧版本。在 LLVM 后端，如果两个版本共享一张较大的表，并且程序只修改了少数键，新版本就可以只复制受影响的部分和相应的索引。因为两个版本仍然共享底层存储，所以被替换的值可能会继续占用内存。在 1.7.0 中，如果底层存储已经没有其他读者，下一次写入就会把先前的修改合并到底层存储中，并且释放不再使用的值。小表的更新、容量变化和大范围修改仍然可能复制整张表。

至于有序映射和集合，如果程序只需要下一步的结果，LLVM 后端就可以复用更新路径上没有被其他版本引用的节点。程序如果保留了旧版本，旧版本的键、值和遍历顺序就会保持不变。

对于从数组批量建立并且只用于按键查找的整数键字典，LLVM 后端可以直接为键值对建立索引。如果过多的键落在相邻的位置，程序就会改用稳定排序和二分查找。重复的键仍会返回最后一次写入的值。程序如果还要修改或返回这个字典，编译器就会保留有序树。

## 程序怎样读取队首和保留旧队列

[队列](../stdlib/containers.eidos)会按入队顺序返回元素。`Queue.peek` 会直接读取队首。出队后，程序仍然可以继续读取原队列。队列会定期整理已经出队的元素占用的空间，所以某些出队操作会复制剩余的元素。如果程序同时保留了旧队列，那么向新队列追加元素时也可能需要复制数组。

## 程序怎样查询图中的节点和边

在[图的示例](../examples/graph.eidos)中，`Graph.size(g)` 会直接返回有效节点数，程序无需生成完整的节点列表。删除同一个节点两次只会减少一个节点。即使后来插入的节点复用了同一个位置，原来的编号也不会指向新节点。

`Graph.hasEdge(g, a, b)` 会查询从 `a` 到 `b` 的边。重复调用 `Graph.connect` 不会增加重复的边。`Graph.neighbors` 会按连接顺序返回仍然有效的邻居。程序保留旧图时，后续的更新不会改变旧图的查询结果。

## 链表会怎样存储数值

对于 `f32` 和位宽为 17 至 32 的整数，LLVM 后端已经让链表节点的标签和元素相邻存放。当前受支持的 64 位目标会将标签、元素和尾指针分别放在距离节点起点 24、28 和 32 字节的位置。每个节点会占用 40 字节。这个数字没有包含内存分配器自身的开销。普通元组仍然采用原来的对齐规则。因为链表节点属于编译器内部的存储结构，所以外部程序应当通过公开接口传递数据。

## 链表判空和快照更新会产生哪些开销

在 1.7.0 中，当编译器已经确定接收者为标准库的链表时，`xs.isEmpty()`、`isEmpty(xs)` 和 `List.isEmpty(xs)` 都只会检查第一个节点。因为链表没有保存长度，所以 `size(xs)` 仍然会遍历整个链表。自定义的 `Sized` 实例将继续使用自己提供的计数方法。

`List.append(xs, x)` 会在末尾追加一项。因为旧的前缀必须指向新的后缀，所以一次追加所需的工作量仍然会随着链表长度增加。如果程序需要连续追加，开发者可以使用 `Queue.enqueue`。

[有序字典](../stdlib/containers.eidos)会按照键的顺序调用过滤函数。过滤后的字典可以与原字典共享未发生变化的子树。至于[哈希表](../stdlib/hash.eidos)，程序更新已有的键时不会因为当前容量已经达到阈值而触发扩容。当程序仍然持有旧快照时，两个版本都会保留各自可见的值。
