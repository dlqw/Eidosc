# C 代码如何保存和调用 Eidos 回调

当 C 代码需要在当前函数返回后继续调用 Eidos 闭包时，程序会通过 `Callback.register` 登记闭包。C 代码只会保存一个 `uint64_t` 句柄。Eidos 程序需要导出带有具体签名的调用函数和注销函数。[完整的 Eidos 示例](../tests/fixtures/callbacks.eidos)和[对应的 C 程序](../tests/fixtures/callbacks.c)已经演示了这个过程。

## 如何确定登记期限

如果使用方只需要在一个操作期间调用回调，我们可以先使用[标准库的作用域函数](../stdlib/callback.eidos)。下面这个程序会先登记一个回调，再把句柄传给第二个函数。第二个函数执行完毕后，标准库会注销句柄。

```text
main :: () => Callback.withRegistered(x => x + 1, token => Callback.invoke(token, 41));
```

程序会得到 `Some(Some(42))`。外层的 `Option` 会表示登记是否成功，内层的 `Option` 会表示调用时句柄是否仍然有效。即使第二个函数通过 `?` 提前返回，包装函数也会执行注销。回调在进程终止前没有返回时，这项保证就不适用。

如果使用方需要在多个操作之间保留句柄，它就需要明确指定负责注销的代码。每次登记成功后，登记表都会持有一个独立的闭包引用。丢弃句柄本身不会注销回调。因为 C 代码可能仍然持有句柄，所以遗漏注销会导致闭包和它捕获的值继续占用内存。

| 操作 | 结果和效果 |
| --- | --- |
| `Callback.withScoped(f, token => body)` | 程序会在登记成功后执行一次回调，并且会在回调正常返回或通过 `?` 提前返回时注销句柄。登记失败时，程序会跳过回调并且返回 `None`。 |
| `Callback.invokeScoped(token, arg)` | 程序只能在定义句柄的回调或其嵌套作用域中直接调用这个函数。编译器会拒绝保存、返回或通过普通闭包捕获该句柄，并且会报告 `E402`。 |
| `Callback.register(f)` | 登记成功后会返回 `Some(token)`。原生登记表无法分配条目或者编号已经用尽时，操作会返回 `None`。这个操作会产生 `FFI` 效果。 |
| `Callback.invoke(token, arg)` | 如果句柄和签名有效，运行时就会调用闭包并且返回 `Some(value)`。否则，运行时会释放已经求值的参数并且返回 `None`。类型检查器会保留 `FFI` 和闭包自身的效果。 |
| `Callback.unregister(token)` | 成功注销会返回 `true`。重复注销、未知句柄或者签名不匹配都会返回 `false`。这个操作会产生 `FFI` 效果。 |

## 如何在 C 接口中传递句柄

[示例中的导出函数](../tests/fixtures/callbacks.eidos)已经将 `Callback(i32 ->{FFI} i32)` 作为参数类型。编译器会拒绝直接通过 C 接口传递普通闭包或含有未确定类型参数的回调。包装函数会把调用结果转换成有明确 C 布局的状态值。调用者需要先检查状态，再使用结果。

```c
typedef struct { bool ok; int32_t result; } Status;
extern Status ed_dispatch(uint64_t token, int32_t value);
extern bool ed_forget(uint64_t token);
```

句柄只在登记它的程序实例中有效。宿主需要保证使用同一个已加载的库，并且要等到所有已经开始的调用返回后再卸载库。句柄不具备身份验证功能。宿主应当自行限制有权调用导出函数的代码。

[原生登记表](../src/llvm/registry.ll)会在公开句柄之前发布闭包捕获的对象。查询会在释放锁之前保留一个独立引用。这样一来，即使另一个线程注销了句柄，已经取得引用的调用也可以执行完毕。注销操作不会等待它们返回。因为执行用户函数时登记表已经释放了锁，所以回调也可以注销自身。

## 如何复核生命周期

我们接下来会先执行 C 接口测试，再检查作用域的提前返回和失效句柄的参数释放。

```powershell
cargo test --locked --test direct_llvm registered_callbacks
cargo test --locked --test direct_llvm scoped_callbacks
cargo test --locked --test semantics callbacks_preserve_effects
```

[并发测试](../tests/fixtures/callbacks.c)会让四个线程各执行 2048 次调用，随后同时尝试注销同一个句柄。测试要求只有一次注销成功。它也会在回调执行期间从另一个线程发起注销，并且检查重复登记后旧句柄是否失效。主机测试还会注入一次分配失败，并且核对分配和释放的次数。

[作用域测试](../tests/fixtures/callbacks.eidos)还会让两个并行任务分别返回闭包。两个闭包会读取同一个嵌套数组。随后，宿主线程会通过已登记的回调间接调用其中一个闭包。原作用域在调用期间通过 `?` 提前返回时，程序会注销句柄。此时新的调用会失败，已经取得引用的宿主线程仍然可以完成读取。宿主程序会在等待线程结束后核对返回值和释放次数。
