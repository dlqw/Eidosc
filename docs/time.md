# 程序怎样处理日期和时间

[日历示例](../examples/calendar.eidos)会把 Unix 时间戳零转换成东八区的当地时间，并且计算第二天的日期。我们接下来会用解释器和 LLVM 后端分别执行示例。

```powershell
.\target\release\eidosc.exe interpret examples/calendar.eidos
.\target\release\eidosc.exe run examples/calendar.eidos
```

两次运行都会得到相同的结果。第一个元组会给出年月日，第二个元组会给出时、分、秒、毫秒和相对于 UTC 的偏移秒数。数字 4 表示星期四。

```console
Ok(((1970, 1, 1), (8, 0, 0, 0, 28800), 4, (1970, 1, 2)))
```

## 程序应该怎样选择时钟

[时钟实现](../runtime/clock.rs)已经区分了系统时间和单调时间。两个函数都会产生 `IO` 效果，并且会在宿主无法提供读数时返回 `None`。程序不能在 `@eval` 中读取时钟。

| 函数 | 读数的含义和使用方法 |
| --- | --- |
| `Clock.unixMillis()` | 函数会返回有符号的 64 位毫秒数，起点为 UTC 的 1970 年 1 月 1 日零时。程序可以把这个读数用于日志或日期转换。系统校时可能会改变相邻两次读数的顺序。 |
| `Clock.monotonicNanos()` | 函数会返回无符号的 64 位纳秒数。程序可以用同一系统上的结束读数减去开始读数来计算耗时。读数的单位不会保证硬件具有纳秒精度。 |

## 程序怎样检查日期和时区

[日历模块](../stdlib/calendar.eidos)会按公历规则处理公元 1 年至 9999 年的日期。`Calendar.date` 会检查月份和每月的天数。`Calendar.dayOfYear` 会从 1 开始计数，`Calendar.weekday` 会用 1 至 7 依次表示星期一至星期日。`daysBetween(start, finish)` 会返回结束日期减去开始日期的天数。`addDays` 会在结果越界时返回 `Err(OutOfRange)`。

`Calendar.dateTime` 会依次接收日期、小时、分钟、秒、毫秒和时区偏移秒数。程序可以用 `toUnixMillis` 把当地时间转换成时间戳，也可以用 `fromUnixMillis` 执行逆向转换。每个自然日会按 86400 秒计算，程序不能输入闰秒。

`TimeZone.utc()` 会提供零偏移时区。`TimeZone.fixed(seconds)` 会验证偏移量的绝对值是否小于 86400 秒。至于有夏令时的地区，程序可以给 `TimeZone.fromTransitions` 传入初始偏移量和按时间递增的变更表。表中的每个元组都会记录生效时刻的 Unix 毫秒值和新的偏移秒数。`TimeZone.offsetAt` 会用二分查找选择当时已经生效的最后一项。重复或倒序的时刻会产生 `InvalidTransition`，错误中会带有从零开始的数组下标。调用者仍然可以用自定义变更表重现特定的历史规则。

## 程序怎样复现随机序列

[随机数模块](../stdlib/random.eidos)已经采用了 SplitMix64 算法。`Random.seed` 会把一个 `u64` 转换成初始状态。`nextU64` 和 `nextBool` 会同时返回本次结果和下一次调用所需的状态。程序如果再次传入原状态，就会得到相同结果。

`Random.below(limit, state)` 会通过拒绝采样生成小于上限的非负整数。上限为零时，函数会返回 `None`。`Random.choose` 会在空数组上返回 `None`。`Random.shuffle` 会使用 Fisher 与 Yates 的算法重新排列元素，并且会保留仍被调用者引用的原数组。

如果程序需要不同的初始状态，可以使用 `Random.fromSystem()`。读取宿主种子失败时，函数会返回 `None`。由种子生成的序列可以被复现，因此程序不能将它用于生成密钥或凭证。

[时间和随机数测试](../tests/time.rs)已经覆盖了负时间戳、世纪闰年、时区切换时刻、宿主时钟和固定种子序列。

## 程序怎样查询地区时区

[时区示例](../examples/time_zones.eidos)会调用 `TimeZone.named("America/New_York")` 来查询纽约的时区。函数会按名称区分大小写。数据库中没有相应的名称时，函数会返回 `None`。取得时区后，程序可以把 Unix 毫秒值传给 `TimeZone.offsetAt`，再用 `TimeZone.at` 得到当地的日期和时间。因为秋季回拨会让同一个当地时间出现两次，所以这两个函数都以确定的 UTC 时刻作为输入。

[内置数据库](../runtime/zones_data.rs)已经采用了 [IANA 时区数据库](https://www.iana.org/time-zones)的 2026f 版。`TimeZone.version()` 会返回这个版本号。程序可以在编译期和运行时查询同一组 598 个名称与别名。数据库没有使用宿主操作系统的本地设置。历史偏移会遵循 TZif 文件中的记录，最后一次变更之后的偏移会遵循该版本的未来规则。因为各地政府仍然可能调整规则，所以这些预测会随数据库的更新而变化。

[数据生成器](../runtime/generate_zones.py)会校验 [tzdata 2026.6](https://pypi.org/project/tzdata/2026.6/) 的 wheel 文件摘要，并且会把未来的切换时刻按星期分布和闰年情况编成表。生成器会对每个地区核对一个完整的 400 年公历周期。我们接下来先将 `tzdata-2026.6-py2.py3-none-any.whl` 放在 `.codex/tzdata.whl`，再使用 CPython 3.13 生成表并运行验证程序。日常构建会直接使用仓库中的表。仓库已经保留了[数据许可说明](../runtime/TZDATA-LICENSE.txt)。

```powershell
python -B runtime/generate_zones.py .codex/tzdata.whl
rustc --edition 2024 -O tests/zones/verify.rs -o .codex/zones-check.exe
python -B tests/zones/verify.py .codex/tzdata.whl .codex/zones-check.exe
```

[验证脚本](../tests/zones/verify.py)会使用 Python 的 `zoneinfo.ZoneInfo` 读取原始文件，再与 [Rust 查询程序](../tests/zones/verify.rs)对照。当前版本已经通过了 156816 次检查。检查范围包含每个历史变更时刻及其前后一毫秒，也包含从 1800 年到 9998 年的十个抽样年份中的每个月。
